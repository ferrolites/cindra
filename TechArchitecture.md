# Cindra — Technical Architecture & Crate Plan

**Companion to:** Technical Specification v3 (Design Draft)  
**Target MSRV:** Rust `1.89+` (Edition `2024`)  
**Scope:** Workspace topology, crate responsibilities, third-party library selection, data flows, and Phase 1 build order.

---

## 1. Workspace Topology & Dependency DAG

Cindra is split into **6 workspace crates** to enforce one non-negotiable invariant from v3: **release binaries never ship an HTML parser, CSS parser, SVG parser, file watcher, or debug bridge.**

```text
cindra/                         # Cargo workspace root
├── cindra/                     # [lib] Public facade re-exported to end users
├── cindra-ir/                  # [lib] Shared flat IR types, schema hash, serializer
├── cindra-runtime/             # [lib] Static IR evaluator, Taffy, Parley, AccessKit, vello_cpu
├── cindra-macros/              # [proc-macro] #[derive(UiState)], #[ui_actions], #[ui_computed]
├── cindra-compiler/            # [lib] HTML/CSS/SVG/expr compiler & subset.txt generator (dev/build only)
└── cindra-cli/                 # [bin] `cindra` CLI: dev watcher, diagnostics, ship packager
```

### Dependency Graph (Strict DAG)

```text
          ┌──────────────┐
          │  cindra-cli  │ (dev/build tool binary)
          └──────┬───────┘
                 │
                 ▼
       ┌───────────────────┐
       │  cindra-compiler  │ (HTML / CSS / SVG / Expr -> IR)
       └─────────┬─────────┘
                 │
                 ▼
         ┌───────────────┐
         │   cindra-ir   │ ◄──────────────────────┐
         └───────▲───────┘                        │
                 │                                │
     ┌───────────┴────────────┐         ┌─────────┴────────┐
     │     cindra-runtime     │         │  cindra-macros   │
     └───────────▲────────────┘         └─────────▲────────┘
                 │                                │
                 └──────────────┬─────────────────┘
                                │
                          ┌─────┴──────┐
                          │   cindra   │ (User-facing facade)
                          └────────────┘
```

### Hard Dependency Rules
1. **`cindra-ir` is the contract leaf:** Zero windowing, rendering, parsing, or async dependencies. Both the compiler and runtime depend on it; it depends on neither.
2. **`cindra-runtime` never parses markup:** It only loads precompiled `IrModule` bytes (from disk in dev, or `&'static [u8]` in release).
3. **`cindra-compiler` never enters release apps:** Only linked by `cindra-cli` and optionally invoked via `build.rs` when compiling release IR artifacts.
4. **Debug bridge is strictly gated:** All DevTools WebSocket code lives behind `#[cfg(debug_assertions)]` inside `cindra-runtime`.

---

## 2. Crate-by-Crate Specification

### 2.1 `cindra-ir` — Shared Intermediate Representation
**Job:** Defines the single flat binary/in-memory representation shared identically by dev hot-reload and release static builds.

* **Owns:**
  * **`IrModule`:** Flat, index-addressed tables (`nodes: Vec<IrNode>`, `exprs: Vec<Expr>`, `bindings: Vec<Binding>`, `events: Vec<EventBinding>`, `styles: Vec<CompiledStyle>`, `vectors: Vec<VectorIcon>`, `strings: Vec<String>`), plus a format version, `FieldTable` and `SchemaHash`. This is **v0**, not locked until `x-for` and text have run through it.
  * **`IrNode`:** Kind, `NodeKey`, parent index and style index, stored parents-first.
  * **`EventBinding`:** Node, event, action and argument expressions.
  * **`validate()`:** IR loaded from disk is untrusted. Checks the schema hash, rejects out-of-range indices and over-deep expressions, and returns errors instead of panicking.
  * **`NodeKey` & Structural Paths:** Stable node identity (structural path + optional `id` + `x-for` `:key`) used to preserve retained UI state across hot reloads and virtualized row recycling.
  * **`FieldTable` & `SchemaHash`:** Compact metadata describing root/nested struct fields, types, `#[ui_computed]` methods, and `#[ui_actions]` signatures. Includes deterministic 64-bit `SchemaHash` computation and mismatch diagnostics payloads (`file:line`).
  * **Expression Tree (`Expr`):** A flat `Vec<Expr>` whose entries refer to each other by index; each child comes before its parent, which rules out cycles. Covers the frozen v3 grammar (field and local reads, list indexing, computed calls, literals, `!`, `&&`, `||`, comparisons with `Option::None == val -> false`, `+`, ternary, `.length`). No bytecode, statements, loops or assignments. Implement field reads, `!`, `==` and calls first, then the rest as real screens need it.
  * **Dependency Index (`DepMap`):** Precomputed mapping from `FieldIdx -> &[BindingId]` so the runtime never scans or polls the tree.
  * **Compiled Styles & SVG Paths:** Pre-resolved layout/paint tokens (flexbox/grid properties, pseudo-class variants `:hover`/`:focus`/etc., `x-transition` modifiers) and pre-parsed static SVG vector paths (`currentColor` aware).
* **v0 Decisions:**
  * **Values:** `Value` is `None`, `Bool`, `Int` (`i128`, covering `u64` and `i64`), `Float`, `Str`, `Variant` or `List`. Strings and lists are borrowed from the state. Structs are never values: a path such as `users[i].name` returns only the final field. `None == anything` is false, and `!=` is its exact opposite, so `None != anything` is true.
  * **Field paths:** Each final field has its own index (`user.name` and `user.role` are separate). A `Tracked` list is one index; per-item tracking waits for measurements.
  * **Class bindings:** Static classes compile to one base style; each conditional class compiles to a patch holding only the properties it sets. Apply the base, then active `:class` patches in written order (later wins), then state variants such as `hover:`, with conditional variants beating static ones. A paint-only patch must not run layout. `UiTree` needs a way to change a node's style.
  * **Computed values:** `FieldTable` lists each computed method's dependencies and every field has a generation counter. The runtime owns the cache and recomputes only when a binding asks and a dependency's counter has moved. v0 caches only methods without arguments.
* **Dependencies:**
  * `serde` (with `derive`) — serialization traits.
  * `postcard` — compact, fast binary encoding for disk dev reloads and `include_bytes!` release embedding.
  * `bitflags` — compact dirty/pseudo-class/style bitmasks.
* **Forbidden:** Any parser, rendering, OS, or async crate.

---

### 2.2 `cindra-runtime` — Evaluator, Layout, Text & CPU Renderer
**Job:** Consumes an `IrModule` and a user `UiState`, manages the native window and OS integrations, patches only dirty nodes, and renders CPU-first within the $\le 25\text{ MB}$ 1080p private-footprint target.

**Source layout.** One crate, split by job; each module looks only at the ones before it in this list. The module names below follow the older split and are being regrouped to match.

| Module | Job |
| --- | --- |
| `ui` | Retained tree (`UiTree`): nodes, Taffy layout, hit-testing, damage |
| `render` | Painter: draws a tree into pixels |
| `state` | `UiState`, `Value`, `Tracked`, `Ctx` |
| `view` | Mounts a module into a tree, evaluates expressions, applies bindings, reloads |
| `platform` | The only code that uses `winit` and `softbuffer`: window, event loop, presenting |
| `testing` | Runs an app without a window |

The runtime's own API is documented in `cindra-runtime/src/lib.rs`; the app author's is sketched in `cindra/sketches/team-directory/`.

* **Owns (Internal Modules):**
  * **`state`:** Public runtime traits (`UiState`, `Tracked<T>`, `UiSet<Id>`, `AppCtx`) that `cindra-macros` implements. Runs post-action scalar/short-string shadow diffing and reads `Tracked<T>` generation counters.
  * **`eval`:** Expression evaluator: one recursive function from an expression and the current state to a value, short-circuiting `&&`, `||` and ternaries. It does not decide when to run or what to do with the result.
  * **`bindings`:** Reactive binding system. Mounts the initial node arena from a runtime-loaded `IrModule`, subscribes bindings via `DepMap`, applies evaluated values, keeps the old UI if a replacement module fails validation, and handles `x-show` (keep state, hide from layout + a11y), `x-if` (mount/unmount), `x-for` (keyed reconciliation + scroll-container virtualization targeting $\approx 20$ live rows for $10{,}000$ items), `x-model` (`.lazy`, `.debounce`, strict IME deferral), and built-in `toggle()` / `set()` actions.
  * **`tree`:** Flat generational node arena + `RetainedState` map keyed by `NodeKey` (focus, scroll offsets, `<details>` open state, Parley editor state).
  * **`layout`:** Taffy flexbox and grid layout over the node arena, producing absolute pixel rects.
  * **`text`:** Single shared Parley `FontContext` + `LayoutContext` per app, cached per-node shaped `Layout`s, Taffy inline-text measure callback, and `PlainEditor` wrapper for `<input>`/`<textarea>` (selection, caret, BiDi, IME preedit isolation).
  * **`a11y`:** Synchronized AccessKit tree builder (adapting Parley's editor text-run projection) pushing incremental `TreeUpdate` diffs and routing `ActionRequest`s back into focus/text inputs.
  * **`damage`:** Dirty-rect accumulator merging old + new bounds of mutated nodes (with $2\text{ px}$ AA bleed padding).
  * **`paint`:** Persistent `vello_cpu` `RenderContext` + `Pixmap` (reallocated only on resize, dropped on minimize/idle), clipped dirty-region rasterization, drawn controls + compiled SVG paths, and partial `RGBA8 -> 0RGB` scanline blit into `softbuffer`.
  * **`platform`:** `winit` `ApplicationHandler` locked to `ControlFlow::Wait` ($0\%$ idle CPU), hit-testing, CSS pseudo-class state machine (`:hover`, `:focus-within`, `:active`, etc.), popup windows (`<select>`, tooltips, context menus), multi-window routing, and OS built-ins.
  * **`async_rt`:** Lightweight built-in executor for `ctx.spawn` (auto-cancels on unmount, wakes `winit` via `EventLoopProxy`, defers writes during active IME composition) and `ctx.spawn_blocking`, plus optional `tokio` feature bridge.
  * **`media`:** Off-thread scaled/streaming raster image decoding (`PNG`, `WebP`, `JPEG`) cached at display dimensions to prevent transient full-resolution spikes.
  * **`debug_bridge` (`#[cfg(debug_assertions)]` only):** Localhost (`127.0.0.1:0`) WebSocket server checking `Origin`, `Host`, and URL-fragment session token; exposes element tree, live class patches, `App` inspection, RAM/repaint stats, and hover-box overlay hook.
* **Dependencies:**
  * **Phase 1 Core:**
    * `cindra-ir` (path)
    * `winit = "0.30.13"` — windowing, input, IME, `EventLoopProxy`
    * `softbuffer = "0.4.8"` — zero-GPU CPU framebuffer presentation + `present_with_damage`
    * `vello_cpu = { version = "0.4.0", default-features = false, features = ["std", "u8_pipeline"] }` *(add `"text"` when wiring Parley)*
    * `taffy = { version = "0.15", default-features = false, features = ["flexbox", "grid", "block_layout", "content_size"] }` — flexbox/grid box layout (no floats)
    * `parley = "0.13"` — Unicode shaping, BiDi, line breaking, `PlainEditor`
    * `accesskit = "0.21"` / `accesskit_winit = "0.33"` *(match exact minor compatible with `winit 0.30`)* — native UIA / NSAccessibility
  * **Phase 1B / 2 Additions:**
    * `async-task` + `futures-lite` + `blocking` — minimal built-in async/blocking executor
    * `tokio` *(optional feature)* — opt-in compatibility bridge for ecosystem crates
    * `arboard` — native clipboard
    * `rfd` — native file dialogs
    * `zune-jpeg` / `png` / `image-webp` *(or `image` with default features disabled + streaming/downscale pipeline)* — memory-hygienic raster decoding
    * `tungstenite` *(behind `#[cfg(debug_assertions)]` / `dev-bridge` feature)* — localhost DevTools bridge
  * **Dev-Dependencies (Benchmarks Only):**
    * `windows-sys` (`Win32_System_ProcessStatus`, `Win32_System_Threading`) — Private Working Set probe on Windows

---

### 2.3 `cindra-macros` — State & Action Proc Macros
**Job:** Eliminates boilerplate by turning plain Rust structs and `impl` blocks into indexed `UiState` implementations.

* **Owns:**
  * **`#[derive(UiState)]`:**
    * Generates field-index constants, `FieldTable` metadata, and compile-time `SchemaHash`.
    * Handles `#[ui(skip)]` (excluded from bindings/snapshots) and `#[ui(view)]` (bindable, excluded from undo/snapshots/restart-restore).
    * Emits shadow-copy diffing for scalars/short strings and generation checks for `Tracked<T>` fields.
    * Supports nested structs and `enum` variants (string-literal mapping for `set(tab, 'settings')`).
    * Emits opt-in `Snapshot` serialization hooks for undo / restart-restore.
  * **`#[ui_actions]` & `#[ui_computed]`:**
    * Registers `&mut self` methods as typed actions callable from `@event` directives.
    * Analyzes `&self` `#[ui_computed]` bodies to infer direct `self.<field>` dependencies; rejects calls to non-computed `&self` methods unless `#[ui_computed(deps = [...])]` is explicitly declared.
    * Records each computed method's dependencies in the `FieldTable`; the runtime does the caching.
* **Dependencies:**
  * `syn = { version = "2", features = ["full", "visit"] }`
  * `quote = "1"`
  * `proc-macro2 = "1"`

---

### 2.4 `cindra-compiler` — Markup, Style & SVG Compiler (Dev / Build Only)
**Job:** Compiles `ui/` HTML, CSS, components, expressions, and inline `<svg>` assets into a verified `IrModule` binary, and generates `subset.txt`.

* **Owns:**
  * **Component Preprocessor:** Discovers `ui/components/*.html` (kebab-case), validates `<ui-props>` defaults and strict scope isolation, enforces closing tags on custom elements, performs **AST-level expression substitution** (preserving operator precedence), resolves default/named `<slot>`s in caller scope, merges attribute fallthrough, and applies deterministic class precedence (`:class` > rightmost static class).
  * **HTML & Directive Parser:** Parses the strict HTML subset and Alpine-style directives (`x-text`, `x-show`, `x-if`, `x-for` with mandatory `:key`, `x-model`, `:attr`, `@event`, `x-transition`). Rejects unsupported directives (`x-data`, `x-effect`, `$refs`, etc.) with Rust-side suggestions.
  * **Expression Compiler:** Recursive-descent parser targeting `cindra-ir::Expr`. Validates every field path, computed call, and action argument type against the binary's `FieldTable`, emitting `file:line` diagnostics on mismatch, and extracts exact `FieldIdx` dependency lists.
  * **CSS & Utility Compiler:** Translates Tailwind-style utility classes + subset CSS custom properties into `CompiledStyle` records; rejects unsupported CSS properties (e.g., floats, deep cascades) with `file:line` pointers and supported alternatives.
  * **Static SVG Compiler:** Parses inline `<svg>` subset (paths, basic shapes, solid fills/strokes, `currentColor`) into IR `VectorIcon` paths; rejects filters, complex gradients, and runtime `.svg` URLs at compile time.
  * **`subset.txt` Emitter:** Generates the concise machine-readable specification directly from the compiler's own tables so LLM prompts never drift from what the compiler accepts.
* **Dependencies:**
  * `html5gum` — lightweight WHATWG HTML5 tokenizer preserving exact byte spans for `file:line` diagnostics (paired with a small strict tree builder).
  * `cssparser` — Servo CSS tokenizer/parser with exact `SourceLocation { line, column }` without full browser CSS bloat.
  * `roxmltree` + `svgtypes` — minimal XML/SVG path parsing allowing strict rejection of unsupported SVG features with line numbers.
  * `cindra-ir` (path)
  * `postcard` — emits serialized `.cir` IR blobs.
  * `ariadne` *(or lightweight custom span formatter)* — crisp `file:line` compiler diagnostics.

---

### 2.5 `cindra-cli` — Developer Tooling & Packaging Binary
**Job:** Drives the $< 100\text{ ms}$ hot-reload loop, schema-mismatch restarts, diagnostics, and single-artifact release packaging.

* **Owns:**
  * **`cindra dev`:** Watches `ui/`, compiles changed HTML/CSS into an `.cir` IR file on disk, signals the running app to hot-reload, and on `SchemaHash` mismatch automatically triggers `cargo build` (Cranelift / fast linker friendly) + restart with opt-in state snapshot restore.
  * **`cindra check`:** Validates `ui/` against the project's `FieldTable` and reports `file:line` errors for editors/CI.
  * **`cindra subset`:** Writes/updates `subset.txt`.
  * **`cindra ship`:** Compiles final release IR, builds `--release`, and bundles platform artifacts (`.exe`, `.dmg`, `.AppImage`) with icons/metadata from a single config file.
* **Dependencies:**
  * `cindra-compiler` (path)
  * `cindra-ir` (path)
  * `clap` (`derive`) — CLI subcommands
  * `notify` + `notify-debouncer-mini` — cross-platform filesystem watching

---

### 2.6 `cindra` — Public User Facade Crate
**Job:** The single dependency end users add to their `Cargo.toml`.

* **Owns:**
  * Clean re-exports of `cindra-runtime` public types (`Tracked`, `UiSet`, `AppCtx`, `UiState`, `run`) and `cindra-macros` attributes (`#[derive(UiState)]`, `#[ui_actions]`, `#[ui_computed]`).
  * Feature pass-throughs (`tokio`, `snapshots`, `tray`, `notifications`).
  * Optional `cindra-build` helper (or `build` feature invoking `cindra-compiler`) so release `build.rs` scripts compile `ui/index.html` into `$OUT_DIR/app.cir` for `include_bytes!`.

---

## 3. End-to-End Runtime & Build Flows

### 3.1 Dev Mode vs. Release Mode (One Shared IR)

| Stage | Dev Mode (`cindra dev`) | Release Mode (`cargo build --release` / `cindra ship`) |
| --- | --- | --- |
| **HTML / CSS / SVG** | Compiled on save by `cindra-cli` -> `.cir` on disk | Compiled once in `build.rs` -> embedded `&'static [u8]` |
| **IR Loading** | `IrSource::Disk(path)` reloaded live on file change | `IrSource::Embedded(BYTES)` decoded once at startup |
| **Schema Check** | Verified on every reload; mismatch triggers auto-rebuild + snapshot restore | Verified at compile time; zero runtime mismatch possible |
| **Parsers in Binary** | None (compiler runs in `cindra-cli` process) | None |
| **Debug Bridge** | Active on `127.0.0.1:0` (Origin/Host/token checked) | Compiled out (`#[cfg(debug_assertions)]`) |

### 3.2 Per-Event Frame Pipeline (Zero-Idle Loop)

`winit` sleeps indefinitely in `ControlFlow::Wait` ($0\%$ CPU when idle). When an OS event or `ctx.spawn` callback arrives:

1. **Dispatch:** Hit-test pointer / route keyboard & IME / fire action (`&mut self`) or `x-model` write (deferred if mid-IME).
2. **State Diff:** Compare shadow copies of bound scalars/short strings + read `Tracked<T>` generation counters -> collect changed `FieldIdx` set.
3. **Dependency Patch:** Look up `DepMap[field_idx]` -> re-evaluate only subscribed bindings and memoized `#[ui_computed]` methods -> mutate arena nodes and set granular `LAYOUT`, `TEXT`, `PAINT`, `A11Y` flags.
4. **Layout & Text (Conditional):** Run Taffy `compute_layout_with_measure` only if `LAYOUT` or `TEXT` is dirty; unchanged Parley `Layout`s remain cached.
5. **Accessibility (Conditional):** Emit incremental AccessKit `TreeUpdate` only for dirty nodes.
6. **Partial Raster & Present:** Union old + new rects of `PAINT`-dirty nodes ($+2\text{ px}$ padding) -> rasterize intersecting nodes in `vello_cpu` -> blit only dirty scanlines to `softbuffer` -> `present_with_damage`.

---

## 4. Consolidated Third-Party Crate Matrix

| Crate | Used By | Purpose | Phase |
| --- | --- | --- | --- |
| `winit` (`0.30.13`) | `cindra-runtime` | Windowing, events, IME, `ControlFlow::Wait` | Phase 1A |
| `softbuffer` (`0.4.8`) | `cindra-runtime` | CPU framebuffer presentation & damage rects | Phase 1A |
| `vello_cpu` (`0.4.0`) | `cindra-runtime` | SIMD CPU 2D & glyph rasterizer (`u8_pipeline`) | Phase 1A |
| `taffy` (`0.15.x`) | `cindra-runtime` | Flexbox & Grid layout | Phase 1A |
| `parley` (`0.13.x`) | `cindra-runtime` | Text shaping, BiDi, `PlainEditor`, caret/selection | Phase 1A |
| `accesskit` / `accesskit_winit` | `cindra-runtime` | Native UIA / NSAccessibility tree | Phase 1A |
| `serde` + `postcard` | `cindra-ir`, `runtime`, `compiler` | Flat IR binary encoding/decoding | Phase 1B |
| `bitflags` | `cindra-ir`, `cindra-runtime` | Dirty flags, pseudo-classes, style masks | Phase 1A |
| `syn` + `quote` + `proc-macro2` | `cindra-macros` | `#[derive(UiState)]`, `#[ui_actions]`, `#[ui_computed]` | Phase 1B |
| `html5gum` | `cindra-compiler` | Span-preserving HTML5 tokenizer | Phase 1B |
| `cssparser` | `cindra-compiler` | Span-preserving CSS subset parser | Phase 1B |
| `roxmltree` + `svgtypes` | `cindra-compiler` | Build-time static SVG subset -> IR vector paths | Phase 2 |
| `clap` + `notify` | `cindra-cli` | CLI commands & dev hot-reload watcher | Phase 1B |
| `async-task` + `futures-lite` + `blocking` | `cindra-runtime` | Built-in `ctx.spawn` & `spawn_blocking` | Phase 2 |
| `arboard` + `rfd` | `cindra-runtime` | Clipboard & native file pickers | Phase 2 |
| `tungstenite` | `cindra-runtime` *(debug only)* | Localhost DevTools WebSocket bridge | Phase 2 |

---

## 5. Practical Build Sequence (When to Start Each Crate)

Do **not** create all 6 crates on day one. Follow the Phase 1 validation gate strictly so bad assumptions surface early:

1. **Step 1 — Bare Floor (`cindra-runtime` only, right now):**  
   Finish the `winit` + `softbuffer` + `vello_cpu` window with persistent buffers and measure Windows Private Working Set at $1920 \times 1080$ and $3840 \times 2160$ plus $0\%$ idle CPU.
2. **Step 2 — Minimal `cindra-ir` (v0 structs only, no parser):**  
   Define the contract and run it from a hand-built `IrModule`, with no HTML parser. In order:
   * Baseline commit.
   * Generational `NodeId`.
   * IR types (`IrModule`, `IrNode`, `CompiledStyle`, `NodeKey`, `Expr`, `Binding`, `EventBinding`, `FieldTable`, `SchemaHash`) with a `postcard` round-trip, `validate()` and a stable hand-written schema hash. `CompiledStyle` uses its own types, not Taffy's. `NodeKey` moves here from the runtime; an `id` attribute takes priority over position, and row keys are mixed in at runtime.
   * Hand-written `UiState` implementation (read a field, call an action, report changes); the macros generate this later.
   * `eval`, tested without a window.
   * `bindings`: mount, apply, route clicks, re-run only what depends on changed fields.
   * Example `cindra-runtime/examples/ir_counter.rs`: a button, an `x-show` panel and a class toggle.

   **Done when** the example works, an unrelated field change re-evaluates nothing, swapping in a slightly different module keeps app state and unchanged node keys, and idle behaviour and memory are no worse than `examples/demo.rs`. `x-if` and `x-for` are expressible in the IR but return a "not supported" error for now. `x-text` values and static text are shaped and drawn (system fonts, default family list `Arial, Helvetica, sans-serif`); text nodes must be leaves. A hand-built module containing both `x-if` and `x-for` must still validate and survive the `postcard` round-trip.

   **Then, in order:**
   * Run `x-if`: mount and unmount one subtree, testing generational IDs, hover/focus cleanup and dependency subscriptions.
   * Run `x-for`: keyed matching, per-row dependencies and row reuse. The IR stays v0 until this works and text has run through it.
   * Virtualize `x-for` as a separate step, once scroll containers exist.
3. **Step 3 — Runtime Core (`cindra-runtime`):**  
   Implement in order:
   * Flat arena + Taffy layout + dirty-rect partial repaint (button hover/active).
   * Parley text layout + `<input>` editing + IME preedit/commit isolation ($\le 16\text{ ms}$ p95 keystroke latency).
   * Virtualized $10{,}000$-row `x-for` list ($\approx 20$ live rows, $\le 16\text{ ms}$ p95 scroll).
   * AccessKit tree + Narrator/NVDA sanity pass.
4. **Step 4 — Macros, Compiler & Hot Reload (`cindra-macros` -> `cindra-compiler` -> `cindra-cli`):**  
   Wire `#[derive(UiState)]` + `SchemaHash`, build the HTML/CSS subset compiler + `subset.txt`, verify $< 100\text{ ms}$ disk hot-reload preserving focus/input text, and run the 16/20 LLM first-pass test.

---

## 6. Measurements & Decisions

### 6.1 Cost of text (2026-12-02)

**Question:** how much private memory does the text stack add, and does asking for one named system font avoid loading all of them?

**Method:** `cindra-runtime/examples/text_spike.rs`, a windowless release build on Windows 11 (716 files in the system fonts folder). It prints private working set after each step. Three runs of each variant agreed to within 0.1 MB.

| Step | A. System fonts on, ask for Arial | B. System fonts off, font from a path |
| --- | --- | --- |
| Process start | 0.6 MB | 0.6 MB |
| Font context created | 0.9 | 0.7 |
| Shaped "Hello, Cindra" and ~1,000 Latin characters | 1.1 | 0.8 |
| Shaped CJK text | 1.1 | 0.8 |
| 800×400 render context and pixmap | 2.3 | 2.1 |
| Drew all three | 3.0 | 2.6 |
| Dropped layouts and render state | 1.3 | 1.0 |

The pixmap alone accounts for about 1.3 MB (800 × 400 × 4 bytes). Without it, text costs about **1.0 MB with system fonts and 0.7 MB from a path**.

**Caveats**
- One font, one size, about 100 distinct glyphs. The glyph cache grows with each size and style and with large scripts; its growth is not yet measured.
- In B the CJK characters have no font and draw as missing glyphs, so B did less work there. A did the real fallback.
- System fonts add about 2.5 MB of shared, file-backed memory. Private working set excludes it; plain working set shows it.
- The first run after a build took about 40 ms to shape the first line with system fonts (later runs about 3 ms); cold start was not measured properly.
- No window, so these are increments, not an app's total. The retained-UI demo reads about 10.4 MB private working set.
- Parley's `complex-scripts` feature was not enabled and not measured.

**In a real window (2026-12-02):** `examples/ir_counter.rs -- 1080p`, an IR-driven app with two button labels and a live count, reads **10.7 MB** private working set about a second after opening, against 10.4 MB for the text-free retained-UI demo at the same size. Text added about 0.3 MB there. At 480×360 the same app reads 3.1 MB: the window's frame buffer (width × height × 4 bytes) is the largest single cost.

### 6.2 Font policy (decided)

- System fonts are never loaded wholesale. `fontique` lists family names once and reads a family's font data only when it is asked for; a character the font lacks asks DirectWrite for one fallback family.
- The default `font-family` is `Arial, Helvetica, sans-serif`, resolved through the system. A declared `@font-face` with a path comes first in the list. In dev the file is read from disk; in release the compiler embeds it.
- Open: how a character no listed font has is handled, and whether the IR's font entry needs room for subsetting.

### 6.3 Memory budget (open)

`TechSpecs.md` section 10 puts 25 MB on the whole Phase 1 slice, which includes text input and a 10,000-row list. The intent is a bare hello-world app at or below 25 MB, with memory beyond that following what is on screen and every cache bounded. The spec's wording has not been changed yet.

### 6.4 Cost of long lists (2026-12-02)

`examples/stress.rs`, release build, no window. The roster app has four tree nodes
per row, plus one while a row is selected. Every row is mounted, since there is no
scrolling or clipping yet. Times include painting what changed.

| Rows | Mount + layout + paint | Add one | Select one | Reverse | Private working set |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 36 ms | 4 ms | 3.6 ms | 31 ms | 26 MB |
| 10,000 | 306 ms | 43 ms | 39 ms | 343 ms | 166 MB |
| 50,000 | 1.65 s | 251 ms | 204 ms | 3.8 s | 787 MB |

What this says:

- Everything is linear in the number of rows, which is the expected shape, but
  the slope is too steep to mount every row of a long list. About 3.5 KB and
  7 us of layout per tree node.
- A change to the list re-runs every binding that reads it, on every row. That is
  the top-level field granularity of `take_changed`, not the engine. Adding one
  row costs as much as redoing the list.
- Reversing remounts every row, because the tree cannot move a node.
- Taking the 10,000-row goal as "about 20 live rows" (spec section 10), none of
  this matters once rows are only mounted while visible. See 6.5.

### 6.5 Virtualized lists (2026-12-02)

The same app with the rows in a 600 pixel scroll container. Only the rows near the
viewport are mounted (22 at 1080p, three extra either side), and spacers keep the
scroll length right.

| Rows | Mount | Add one | Scroll one notch | Jump to the end | Private working set |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 5.5 ms | 0.2 ms | 0.7 ms | 1.2 ms | 10.0 MB |
| 10,000 | 5.1 ms | 1.4 ms | 0.8 ms | 1.3 ms | 10.7 MB |
| 50,000 | 11.6 ms | 6.1 ms | 0.8 ms | 1.2 ms | 13.2 MB |

Scrolling costs the same at any length. What still grows with the list is working
out every key when the list changes (to match rows and catch duplicates): about
6 ms at 50,000 rows. Rows are assumed to be one height, measured from the ones
that are mounted.

