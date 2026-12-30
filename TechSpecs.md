# Technical Specification v3 (Design Draft): Native HTML-Driven Rust GUI Toolkit

Nov 23, 2026 · @Eray

## 1. Thesis and provisional targets

This toolkit bets on four choices made together: a strict HTML/CSS subset with Alpine-style attributes that humans and LLMs already write well, a plain-struct Rust state model, one shared IR for dev and release, and CPU-first rendering. This v3 is a design draft: the markup surface and state model are frozen so prototyping can start, while rendering and memory numbers stay provisional until Phase 1 produces benchmarks.

| Area | Status in v3 | Why |
| --- | --- | --- |
| Markup directives, expression grammar, components | Frozen | Prototype needs a stable surface to parse and bind |
| State model (`UiState`, `Tracked`, `ui_computed`, built-in actions) | Frozen | Defines the Rust API users will write against |
| IR format and schema hash | Frozen in shape, details open | Layout of the field table may change after the first slice |
| Memory, repaint and latency targets | Provisional | Unproven until Phase 1 benchmarks |
| Tiling, compositor offload, popup surfaces | Provisional | Platform behavior must be measured |
| Extensions (section 12) | Proposed | Components, events, library crates, `RichText` and markdown are built; native elements are not |

### Targets

- **Memory:** 15–25 MB private footprint at idle for a 1080p window, with 0% CPU when static. At 4K, one double-buffered RGBA surface is about 66 MB (3840 × 2160 × 4 bytes × 2), so 4K needs tiled or lazily allocated surfaces, compositor layers, or an accepted higher footprint. Metrics are defined per OS in section 6.
- **Iteration:** under 100 ms from saving a `.html` or `.css` file to the running window updating, measured end to end, without losing app state or retained UI state (focus, scroll, open `<details>`).
- **Correctness first:** text editing, IME composition and accessibility are Phase 1 work, not late add-ons.
- **LLM first-pass quality:** a published `subset.txt` plus the compiler's errors should let an LLM produce valid markup on the first try; Phase 1 measures this.

## 2. Single shared IR

`.html` and `.css` compile into one flat IR that dev and release both consume, so there are no two implementations to drift apart. Dev loads the IR from disk and reloads it on change. Release embeds the same IR as static data.

- **Field table:** `#[derive(UiState)]` emits a compact table of fields, nested fields, computed methods and actions. Bindings compile to indexed paths into this table, so a newly added binding like `user.email` works in dev without a rebuild, and release uses the identical lookup.
- **Schema hash:** the hash covers field names and types, computed method names, and action names with parameter types. If the IR was compiled against a different schema than the running binary, the reloader reports the mismatch with a `file:line` pointer into the HTML, for example "`select_user` expects `u32`, got `String`". `dev` can then rebuild and restart automatically, restoring state through the opt-in snapshot.
- **Dependency-indexed bindings:** every compiled expression records the field indices it reads. When a field's generation changes, only bindings subscribed to that index re-evaluate. There is no per-frame polling. Inside an `x-for`, a binding on an item field depends on the list's generation, so a list change re-evaluates the visible rows' bindings.
- **Stable node identity:** each node's key is its structural path plus an optional `id` attribute. Rows inside `x-for` use the required `:key`. Identity lets hot reload keep retained UI state (focus, scroll offsets, open `<details>`) on untouched nodes, and lets virtualization recycle rows without moving state between them.
- **Release footprint:** release ships the IR plus a small static evaluator. It has no HTML or CSS parser, no file watcher and no debug hooks. The evaluator builds the node tree once and patches it; it does not re-evaluate the whole tree per frame.
- **Conformance suite:** one set of IR conformance and golden-image tests covers layout, bindings and rendering for both modes.

## 3. Markup surface

UI files are valid HTML with Alpine-style attributes and Tailwind-style utility classes. The syntax is "Alpine-style", not Alpine-compatible: no Alpine code ships and Alpine's documentation does not apply beyond the table below. There is no JavaScript, no live browser DOM, and no `x-data`. All state lives in the Rust `App` struct. `x-model` is the only write that originates in markup; everything else goes through actions.

### Directives

| Directive | Supported form | Notes |
| --- | --- | --- |
| `x-text` | `x-text="user.name"` | Text content from an expression |
| `x-show` | `x-show="open"` | Node and its state are kept; it is excluded from layout and the accessibility tree while hidden |
| `x-if` | `<template x-if="cond">` | Node is unmounted when false |
| `x-for` | `<template x-for="user in users" :key="user.id">` and `(user, i) in users` | `:key` is required (compile error without it); virtualizes inside scroll containers |
| `x-model` | `x-model="search"` with `.lazy` and `.debounce` | Writes back to the field; never writes mid-IME-composition |
| `x-stick` | `x-stick="bottom"` | On a scroll container: stays at the end as contents grow, until the user scrolls away. Not virtualized, so rows may differ in height |
| `:attr` | `:class`, `:disabled`, `:src`, and other attributes | `:class` accepts an object form: `:class="{ 'border-blue-500': active }"` |
| `@event` | `@click="select_user(user.id)"` | Calls a Rust action; modifiers `.prevent`, `.stop`, `.outside`, and key names like `@keydown.enter` |
| `x-transition` | `.opacity`, `.scale.80`, `.duration.200ms` | Modifier form only, run on a compositor layer where available |
| `x-ref`, `x-init`, `x-effect`, `x-data`, `$watch`, `$refs`, `$dispatch`, `.window` | Not supported | Rejected with an error that suggests the Rust-side alternative |

### Expression grammar

Expressions allow field paths (`user.name`), literals (number, string, bool), `!`, `&&`, `||`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `+` on strings and numbers, the ternary `a ? b : c`, `.length`, list indexing such as users\[i\] (needed to read items from a computed index list), calls to Rust computed methods, and the built-in actions in section 5. `Option<T>` values compare so that `None == value` is always false. Anything beyond this, including `.filter()`, `.map()`, template literals and assignment, is a compile error. The fix is a Rust method on the struct.

### Styling

- Flexbox and Grid through Taffy, CSS custom properties, and Tailwind-style utilities. No floats and no deep selector cascades.
- State pseudo-classes in the subset: `:hover`, `:focus`, `:focus-within`, `:focus-visible`, `:active`, `:disabled`, `:checked`, and `details[open]`. Matching Tailwind variants: `hover:`, `focus:`, `active:`, `disabled:`, `group-hover:`, `dark:`.
- Native elements cover pure visual state: `<details>` and `<summary>` for accordions, `:hover` and `:focus-within` for hover and focus styling.
- Unsupported CSS properties produce an error with a suggested supported alternative, pointing at the HTML or CSS `file:line`. The CLI also generates `subset.txt`, a short machine-readable list of supported directives, classes and properties, meant to be pasted into LLM prompts.

## 4. Components

Any file in `ui/components/`, the folder `components` next to the screen, registers by filename as a kebab-case custom element, so `user-card.html` becomes `<user-card></user-card>`. Closing tags are required: HTML parsers ignore `/>` on non-void tags and lowercase tag names, so `<UserCard />` would swallow the siblings after it. Components flatten into the parent tree during preprocessing, so no component instance exists at runtime.

- **Explicit props:** a `<props>` element at the top of the file declares each prop and its default. It is stripped when flattening. Using an undeclared name, or omitting a required prop, is a compile error with a typo suggestion.
- **Giving a prop:** `:name="user.name"` is an expression and `name="Ada"` is text, as on any element. A default in `<props>` is an expression of literals, so text needs quotes: `role="'Guest'"`. A prop with no default must be given.
- **Scope isolation:** inside a component, only declared props are visible. `App` fields are not, so a prop called `name` can never silently read an `App` field called `name`.
- **AST-level substitution:** the preprocessor substitutes a prop's expression as an AST node, never as text, so `!active` with `active="selected_id == user.id"` keeps correct precedence.
- **Slots:** `<slot></slot>` is the default slot, named slots use the standard HTML `slot="actions"` attribute, and content inside `<slot>` is the fallback. Slot content is evaluated in the caller's scope.
- **Attribute fallthrough:** `class`, `:class`, `id` and `@event` attributes on the component tag merge onto its root element. The tag's classes come last, so they win, and its `id` replaces the root's. The same event on both is an error.
- **Actions:** a component cannot call one, since it does not see `App`. Put the event on the tag or the button in a slot. A component can also declare events; see section 12.
- **Style sheets:** a screen and its components share one set of class names, as on a web page. A component may link sheets of its own.
- **No recursion:** a component that contains itself, directly or through another, is a compile error.
- **Class conflicts:** `:class` wins over static classes, and among static classes the rightmost wins. This is deterministic and deliberately simpler than real Tailwind, where stylesheet order decides.

### Canonical example

`ui/components/user-card.html`:

```html
<props name role active="false"></props>
<div
  class="p-4 rounded-xl bg-zinc-900 border border-zinc-800 flex items-center justify-between"
  :class="{ 'border-blue-500': active }">
  <div>
    <h3 class="font-bold text-white" x-text="name"></h3>
    <p class="text-sm text-zinc-400" x-text="role"></p>
  </div>
  <div class="flex gap-2">
    <slot></slot>
  </div>
</div>
```

`ui/index.html`:

```html
<main class="p-6 flex flex-col gap-4">
  <input
    x-model.debounce="search"
    placeholder="Search team..."
    class="px-3 py-2 rounded bg-zinc-800 text-white" />

  <template x-for="i in visible_users" :key="users[i].id">
    <user-card
      :name="users[i].name"
      :role="users[i].role"
      :active="selected_id == users[i].id">
      <button
        @click="select_user(users[i].id)"
        class="px-3 py-1 rounded bg-blue-600 hover:bg-blue-500">
        Select
      </button>
    </user-card>
  </template>
</main>
```

The matching Rust state is in section 5.

## 5. State model

Application state is one plain Rust struct mutated through `&mut self` methods. There is no Virtual DOM, no hook primitives and no `Rc<RefCell>` graph. The one deliberate exception to "plain struct" is the `Tracked<T>` wrapper below.

- **One derive:** `#[derive(UiState)]` goes on the root `App`, on nested structs like `User`, and on enums. On a nested type or enum it emits only the field table. The root additionally gets `run()`, dirty tracking and snapshot support.
- **Dirty tracking:** after each action (and each `ctx.spawn` callback), bound scalars and short strings are compared by value against a shadow copy. Collections and large strings use `Tracked<T>`, a thin wrapper whose `DerefMut` bumps a generation counter, so `.push()` marks a list dirty without cloning. Spurious bumps only cause an extra, harmless re-evaluation.
- **Field attributes:** `#[ui(skip)]` removes a field from bindings and snapshots (DB pools, channels, large buffers). `#[ui(view)]` keeps a field bindable but excludes it from undo, time travel, snapshots and restart-restore, for state like an open menu or the active tab.
- **Computed values:** `#[ui_computed]` marks a `&self` method callable from markup. The macro infers its dependencies from direct `self.<field>` accesses, and `deps = [...]` overrides the inference. A call to any non-computed method on `self` is an error unless `deps` is given, because that read cannot be seen. Results are memoized against the dependencies' generation counters. A computed list returns `Vec<usize>` indices into a collection, never references, so filtering 10,000 users clones nothing and virtualization still renders only visible rows. Recomputing is O(n) per dependency change, which is why `x-model.debounce` matters on search boxes.
- **Built-in actions:** `toggle(field)` flips a `bool` field and `set(field, 'variant')` assigns an enum variant or literal, for example `@click="toggle(menu_open)"` and `@click="set(tab, 'settings')"`. State stays in Rust without a hand-written action for every toggle.
- **Per-row UI state:** domain structs should not carry flags like `expanded`. A keyed `UiSet<Id>` helper, view-tagged and safe under virtualization, covers per-row state.
- **Options and enums:** `Option<T>` fields work in expressions, and `None == value` is always false. Enums that derive `UiState` map string literals in markup to variants.
- **Async:** `ctx.spawn(future, callback)` runs on a built-in executor and delivers the result to a `&mut self` callback on the UI thread. It cancels automatically when the owning view unmounts. `ctx.spawn_blocking` handles synchronous or CPU-heavy work, and an opt-in `tokio` feature flag bridges crates like `reqwest`. If a callback writes a field while an `x-model` input is mid-IME-composition, the write is deferred until the composition commits.
- **Snapshots and time travel:** undo, history and restart-restore are opt-in, and exclude `skip` and `view` fields.

### Canonical example

The Rust state behind the components in section 4:

```rust
#[derive(UiState)]
struct User {
    id: u32,
    name: String,
    role: String,
}

#[derive(UiState, Default)]
struct App {
    search: String,
    selected_id: Option<u32>,
    users: Tracked<Vec<User>>,
    #[ui(view)]
    menu_open: bool,
    #[ui(skip)]
    db: Option<DbPool>,
}

#[ui_actions]
impl App {
    fn select_user(&mut self, id: u32) {
        self.selected_id = Some(id);
    }

    // deps inferred: search, users
    #[ui_computed]
    fn visible_users(&self) -> Vec<usize> {
        let q = self.search.to_lowercase();
        self.users
            .iter()
            .enumerate()
            .filter(|(_, u)| u.name.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }
}

fn main() {
    App::default().run("ui/index.html");
}
```

Changing `selected_id` re-evaluates only the `:active` and `:class` bindings that read it. Typing in the search box, after the debounce, recomputes `visible_users` and patches the visible rows.

## 6. Rendering, memory and text

Standard 2D UI draws on the CPU with dirty-region repainting, and a GPU context exists only when a `<canvas gpu>` element is mounted. All numbers here are provisional until the Phase 1 benchmarks.

- **CPU-first with honest limits:** dirty-region repainting keeps idle CPU near 0%, but it saves CPU time, not framebuffer memory. Most presentation APIs (softbuffer-style, `wl_shm`, DXGI) want a full-window buffer, so tiling your own surfaces does not shrink what you hand the OS. Real 4K savings come from compositor layers or an accepted higher footprint. Tiling is a goal to be measured, not an assumption.
- **Compositor before GPU:** when scrolling, opacity layers or backdrop blur outpace CPU rasterization, layers move to native compositors (CoreAnimation, DirectComposition, Wayland subsurfaces) before any GPU context is created. Heavy animation and shaders opt in through `<canvas gpu>`; a plain `<canvas>` is for charts and pictures, and is drawn on the CPU like the rest of the UI.
- **Memory hygiene:** nodes live in flat arenas, images and icons are downscaled to display size before caching, and cold font and surface caches are released to the OS when the window is minimized or idle.
- **Defined RAM metric:** "RAM" means private footprint, measured as private working set on Windows, physical footprint on macOS, and PSS on Linux. Plain RSS misreports shared buffers, so benchmark results always name the metric and platform.
- **Text, IME and accessibility come first:** Taffy handles box layout, not inline text. Shaping, caret positioning, selection, BiDi editing, native IME composition and a synchronized AccessKit tree (on Parley-class text layout) are core engineering risks, built and tested before anything else in the stack. Linux IME (ibus, fcitx, Wayland text-input) is a later milestone behind one fully working platform.
- **OS built-ins on `ctx`:** multi-window support sharing one `App` state, native file pickers, clipboard, system tray and notifications.

## 7. Controls, popups and media

- **Drawn controls:** `<button>`, `<input>`, `<textarea>`, checkboxes, radio buttons, scrollbars and tooltips are drawn by the toolkit for consistent styling, each exposing a native-semantics AccessKit node.
- **Popups:** `<select>` dropdowns, context menus and tooltips need to overflow the window edge, so they render as borderless popup surfaces (xdg\_popup on Wayland, override-redirect or popup windows elsewhere) drawn by the toolkit. Native menus are used only on macOS and Windows where they are cheap and measured. On Linux the common menu crates pull in GTK, which costs memory and defeats the RAM target. IME is irrelevant to `<select>` popups.
- **Raster images:** PNG, WebP and JPEG are decoded off the UI thread via `spawn_blocking`, with a placeholder shown meanwhile. Decoders must support scaled or streaming decode, because decoding a 24 MP photo at full size is a transient \~96 MB spike that contradicts the memory-hygiene goal. Images are cached at display size. Animated formats are out of scope.
- **SVG:** static `<svg>` icons are compiled at build time into IR vector paths, so no runtime SVG parser ships. The build-time parser lives only in the CLI. Paths keep `currentColor` recoloring and scale cleanly on HiDPI, which pre-rasterized bitmaps would not. Supported SVG is a documented subset (paths and basic shapes, solid fills and strokes); filters and complex gradients are rejected at build time. `.svg` files loaded at runtime are unsupported.

## 8. DevTools and CLI

DevTools run in a local browser tab or an embedded IDE webview, not in an in-app overlay, so the inspector never skews the RAM and repaint numbers being measured.

- **Debug bridge:** compiled only under `#[cfg(debug_assertions)]`. The app opens a local WebSocket for element inspection, live class edits, `App` struct viewing, opt-in time-travel scrubbing, and a RAM and repaint monitor. The native window carries only a minimal hook to draw hover bounding boxes. Release builds contain none of this code.
- **Localhost security:** the server binds to `127.0.0.1` on a random port, checks both the `Origin` and `Host` headers (blocking cross-origin pages and DNS rebinding), and requires a per-session random token passed in the URL fragment, which is never sent to servers or logged in `Referer` headers.
- **`dev`:** runs the hot-reloading IR alongside fast Rust dev builds (Cranelift and a fast linker). On a schema-hash mismatch it rebuilds and restarts automatically, restoring state through the opt-in snapshot instead of only showing a message.
- **Editor support:** because the field table is known, the CLI can report bad field paths, unknown actions and wrong argument types as diagnostics with `file:line` in the HTML.
- **`ship`:** packages one native `.exe`, `.dmg` or `.AppImage` with icons and metadata from a single config file.

## 9. Positioning and non-goals

The wedge is the combination of a strict HTML/CSS subset with Alpine-style attributes, plain-struct state with no VDOM or hooks, one shared IR for dev and release, and memory-first CPU rendering. No single feature is unique. The competitor claims below come from design discussion and were not re-verified against current project docs; check each one before this table is published.

| Toolkit | Reported strengths | Where this toolkit differs |
| --- | --- | --- |
| Slint | Mature retained engine, live preview, small software renderer | Custom `.slint` DSL and a GPL/commercial licensing model; software renderer reportedly lacks some features such as rotation, scaling and non-Western scripts |
| Blitz | Standalone HTML/CSS renderer (Stylo, Taffy, Parley) with GPU and CPU backends | Aims at broad web CSS compatibility; interactive state is left to `dioxus-native` and its VirtualDom |
| Dioxus | Hot reload for markup and, reportedly, Rust hot-patching | Also worth checking against the "recompiles are slow" motivation in section 1 |
| egui, iced, Xilem | Large Rust-native communities and approaches | No HTML/CSS surface; not direct competitors on the markup wedge |

### Hard non-goals

- No JavaScript and no embedded WebView.
- No full browser CSS engine: no floats, no deep selector cascades, no legacy quirks.
- No GPU context at startup for standard 2D interfaces.
- No Virtual DOM and no hook lifecycle.
- No `x-data` or other markup-owned state.

## 10. Phase 1 validation gate

Before building the packaging CLI or advanced styling, one vertical slice must clear the criteria below. The thresholds are proposed starting values and should be adjusted once, before measuring, not after.

**Slice contents:** one native window on a single platform (Windows or macOS first), Taffy flexbox layout, a button, a Parley-backed editable text input (caret, selection, BiDi, native IME, AccessKit node), a 10,000-row `x-for` list with `:key`, and the shared-IR pipeline with live disk reload, schema-hash check and preserved retained state.

| Criterion | Proposed pass threshold |
| --- | --- |
| Idle private footprint at 1080p | 25 MB or less, with the metric and platform named |
| Idle CPU when static | 0% |
| Keystroke to pixel, p95, rapid typing | 16 ms or less |
| Scrolling the 10,000-row list at 1080p | Frame time p95 of 16 ms or less, with about 20 rows allocated |
| Hot reload, save to updated window | 100 ms or less p95, focus and input text preserved |
| 4K footprint | Measured and reported, with no threshold; it decides whether tiling or compositor layers are needed |
| IME | Japanese or Chinese composition commits correct text and never corrupts the bound field |
| Screen reader | NVDA or VoiceOver can focus the input, read its text and announce changes |
| LLM first-pass test | At least 16 of 20 prompt-generated small UIs, written with `subset.txt`, compile with no manual edits |

If memory lands near target and text editing feels native, the rest of the toolkit is engineering. If not, this gate shows which assumption fails first, before more is built on it.

## 11. Open questions and v3.1 triggers

These are not blockers for starting Phase 1. Each should be answered by the slice or by a short follow-up, and then folded into v3.1.

- **Competitor claims:** verify every row of the section 9 table against current project docs.
- **Memory strategy at 4K:** do tiling, compositor layers, or an accepted larger footprint win? Decided by the 4K measurement in Phase 1.
- **Native menus:** are native menus on macOS and Windows worth the second code path compared with drawn popups everywhere?
- **`UiSet<Id>` design:** exact API, eviction when keys disappear, and how it interacts with virtualization recycling.
- **Transitions on the CPU:** which `x-transition` modifiers are cheap enough without a compositor layer, and what happens on platforms without one.
- **Not yet specified:** theming and dark mode, i18n and locale-aware formatting, system font fallback policy, keyboard focus order and global shortcuts, and drag and drop.
- **Text interpolation ergonomics:** `x-text` spans are more verbose than `{field}` interpolation. Keep the valid-HTML rule unless Phase 1 usability testing shows the cost is too high.
- **v3.1 triggers:** any failed Phase 1 criterion, any directive that LLMs consistently get wrong in the first-pass test, or any grammar gap found while writing real screens.

## 12. Extensions

**Status: proposed.** Steps 1 to 4 of the build order are built: components inside a project, components, events and state types from crates, `RichText`, and `cindra-markdown`. Syntax and names can still change.

A small core and extensions in ordinary crates. A feature that serves one purpose, such as markdown, a code editor or a map, belongs in a crate and not in a new directive. The core only gains general building blocks that many crates can use.

| Level | A crate brings | Examples | Needs |
| --- | --- | --- | --- |
| 1. UI library | HTML and CSS | Buttons, cards, a theme | Components, and loading them from a crate |
| 2. UI and Rust | Level 1, plus state types and functions | `cindra-markdown` for markdown | Level 1, library types in the field table, `RichText` |
| 3. Native element | Rust that draws and takes input | Code editor, map, chart | Level 1, and the `NativeElement` trait |

### Rules for every level

- **Plain Cargo:** an extension is a normal dependency, linked statically. There is no plugin loading at runtime and no sandbox, so an extension is trusted as much as any other crate.
- **Same IR:** library markup is compiled into the app's IR at build time. Release still ships no HTML or CSS parser.
- **No cost when unused:** components that no screen uses add nothing to the IR.
- **State stays in `App`:** an extension has no hidden application state. Only state that belongs to the view, such as a scroll position, may live in a native element.
- **Errors name the file:** an error in library markup points at the library's file and line, and at the tag in the app that used it.

### Loading a library

The library says where its components are in its own `Cargo.toml`:

```toml
[package.metadata.cindra]
prefix = "md"
components = "ui/components"   # the default
```

The prefix is lowercase letters and digits. A crate with only state types writes a prefix as well.

The app adds the crate as a dependency, and each screen that uses it links it:

```html
<link rel="components" href="cindra-markdown">
```

- **Link:** only a screen links crates. The app's own components can then use them too. A library uses only its own components for now, not those of a further crate.
- **Prefix:** every component of a library is used with its prefix, so `view.html` becomes `<md-view></md-view>`. The library's own files use the prefix as well. Two linked libraries with the same prefix are a compile error.
- **Styles:** a library component links its own sheets. Their class names apply only inside that library, and the app's class names do not reach into it.
- **Theming:** CSS variables are the exception and are shared. A library declares defaults that start with its prefix, such as `--md-code-background`, and the app can override them in its own `:root`. A library variable without the prefix is a compile error.
- **Finding the crate:** `ui!` and `cindra check` run `cargo metadata`, and `ui!` hands the result to dev mode. It takes about 0.4 s on Windows (2026-12-30), so Cargo is asked only when a screen links a crate or a field has a type that is not the app's, and once for all the screens of a crate. A crate linked while the app runs needs a rebuild.
- **Examples:** a library with components can link itself, so its own examples work.
- **Hot reload:** dev mode watches library files too, which matters when a library is a path dependency being worked on.

### Additions to components

Section 4 describes components inside one project. Libraries need two more rules:

- **Events:** a component cannot see `App`, so it cannot call an action by name. It declares the events it sends as `<props blocks @copy>` and sends one with `@click="copy(block.source)"`. The app connects it with `@copy="copy_code($event)"`, where `$event` is the value sent. `$event` is an addition to the expression grammar, allowed only there. An event carries at most one value. A tag that does not handle an event ignores it, and `@click` and `@keydown` cannot be declared, since on a tag they go to the root element.
- **Nested data:** a component cannot contain itself, so a list inside a list is passed as a flat list with a depth.

Props are checked after substitution. A component that reads `block.text` works with any struct that has a `text` field of the right type, and the error otherwise names the missing field.

### State types from a library

`ui!` reads the field table from Rust source. A type that the app does not have is looked for in the source of the crates with `[package.metadata.cindra]` that it depends on, linked by the screen or not. `cindra_markdown::Block` and an imported `Block` both work, next to a `Block` of the app's own if the path is written out. A renamed import does not work, nor does a type that the library itself takes from a further crate.

The `#[ui_actions]` block is always the app's. A library offers plain functions and methods for the app to call.

### `RichText`

Text with more than one style in one paragraph is a core feature, because it changes shaping and painting. It is a field type, and `x-text` shows it with no new directive:

```rust
let text = RichText::new()
    .push("this is ")
    .bold("bold")
    .push(" and ")
    .code("code");
```

- **Styles in the first version:** bold, italic, strikethrough, code (monospace with a background), monospace alone, and a color. `SpanStyle` combines them, as in `text.styled("both", SpanStyle::new().bold().italic())`, and `text.add(piece, style)` adds to a text in place.
- **Code background:** it is the text color at low opacity, so it suits a light and a dark element.
- **The element decides the rest:** size, base color and base weight come from classes, as for any text. A heading is an element with a larger size, not a style inside the text.
- **In markup:** `x-text` shows it, and nothing else works on it. `+` and `==` on it are compile errors, as is `x-model`.
- **IR:** the field table has a new type, so the IR version is 4.
- **Cost:** plain text is as fast as before. Each change shapes and paints the whole paragraph again: for 500 words, about 11 ms as plain text and 15 ms with a style on every fourth word (release build, Windows, 2026-12-30). Long texts should be split into paragraphs, as markdown is.
- **Not in the first version:** links, images inside text, and selecting text outside inputs. Links need hit testing inside a paragraph.

It also serves highlighted code, search results and colored logs, with no markdown involved.

### `cindra-markdown`

The first library, and the test of levels 1 and 2. A `Markdown` in the state holds the source and a flat list of blocks made from it:

```rust
#[derive(UiState)]
struct Message {
    id: u32,
    text: Markdown,
}

message.text.push_str(&piece); // as a reply streams in
```

```html
<link rel="components" href="cindra-markdown">

<md-view :text="message.text" :copyable="true" @copy="copy_code($event)"></md-view>
```

- **Blocks:** each has a position as its id, a `RichText`, and what it is: a heading, code, an item with its marker and depth, a quote, a rule. A list in a list is a block with a depth, since a component cannot contain itself.
- **Components:** `<md-view>` shows a whole text and `<md-block>` one block, for an app that wants to arrange them itself.
- **Streaming:** the text is parsed again on every change, but a finished block keeps its id and its content, so only the end is shaped and painted. In a release build on Windows (2026-12-30), adding a word to a reply of 1,600 words took about 1 ms, and about 11 ms with 100 earlier replies of 160 words in the same list. Parsing is a small part of it.
- **Shown:** headings, paragraphs, lists, tasks, quotes, code blocks, rules, and tables lined up in letters of one width.
- **Not yet:** links to click (the address is shown), images, and colored code. While `**bold` is still open, its stars show.
- **Copying:** the button is off unless `copyable` is set, because Cindra has no clipboard for apps yet and the app has to do it.

### Native elements

A library declares a native element with a component file that holds `<ui-native>`, so props, events and prefixes work as for any other component:

```html
<props lat lng zoom="3" @pick></props>
<ui-native></ui-native>
```

The Rust side implements one trait. This is a sketch, not a final signature:

```rust
pub trait NativeElement: 'static {
    /// Called when a prop changes.
    fn set(&mut self, prop: &str, value: Value<'_>);
    /// How big it wants to be, within the space there is.
    fn measure(&mut self, available: Space) -> Size;
    fn draw(&self, canvas: &mut Canvas);
    /// Mouse, keys and focus. `cx` sends events and asks for a redraw.
    fn input(&mut self, input: &NativeInput, cx: &mut NativeContext);
}
```

The app registers it on the window, because Rust has no reliable way for a crate to register itself:

```rust
cindra::window("Map")
    .extension(cindra_map::extension())
    .run(App::default(), ui!("ui/index.html"))
```

An element that is used but not registered stops the app at startup with an error naming the line to add.

`<canvas>` is the starting point, since it already draws from Rust inside the layout. A native element adds what a canvas lacks today: its own size, input, props, and use inside `x-for`. Each mounted element has its own instance, which is dropped when its node is unmounted. Accessibility must be part of the trait before it is stable.

The trait stays behind an `unstable-native` feature until three different elements have been built on it: one that only draws, one that takes mouse input, and one that edits text.

### Compatibility

- A library depends on the `cindra` version it was written for. Until 1.0, a library needs a release for each minor version of Cindra, because the two must share the same types.
- A library whose markup needs a newer compiler fails with an ordinary compile error in its file.
- Names starting with `cindra-` are meant for first-party crates. Community crates are asked to use another name, such as `mylib-cindra`; crates.io does not enforce this.

### Build order

Each step is useful by itself and can be released alone.

| Step | Done when |
| --- | --- |
| 1. Components in a project (built) | The example in section 4 compiles, apart from its computed list, `placeholder` and `.debounce`, errors point at the component's file, and editing a component reloads it |
| 2. Components from a crate (built) | A path dependency and a crates.io dependency both work in dev, release and `cindra check`; events and prefixes work |
| 3. `RichText` (built) | A wrapped paragraph with every style draws correctly, and plain `String` text is no slower than before |
| 4. `cindra-markdown` (built) | An example streams a long markdown reply, with the cost of each update measured |
| 5. Native elements | The three elements above exist, and the trait has survived all of them |

### Open questions

- **Events with one value:** is one enough, or will a library need more?
- **Colors in `RichText`:** a color chosen in Rust ignores the app's theme. Should a style be able to name a CSS variable instead?
- **Loops inside loops:** blocks inside messages need an `x-for` inside an `x-for`. The compiler accepts it, but no test covers it yet, and its cost while streaming is unmeasured.
- **Variable heights:** a list that is virtualized assumes rows of equal height, which markdown does not have. Long chats are not virtualized until that changes.
- **Prefix clashes:** is an error enough, or does the app need a way to rename a prefix?
- **License:** the first-party libraries would be MPL-2.0 like the rest of the toolkit, unless there is a reason to differ.
