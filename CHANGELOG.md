# Changelog

Notable changes to Cindra. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Until 1.0,
any release may break the API.

## [Unreleased]

### Added

- Components: `components/user-card.html` next to a screen is `<user-card></user-card>`
  in it. `<props>` declares what it takes, with defaults, and `<slot>` is where the
  contents of the tag go. `class`, `:class`, `id` and events on the tag go to its root.
  They are compiled into the screen, so nothing of them is left while the app runs.
- Components can send events: `<props @copy>` declares one, `@click="copy(text)"`
  inside sends it, and `@copy="save($event)"` on the tag handles it.
- Components from other crates. A crate names its prefix in `[package.metadata.cindra]`,
  a screen links it with `<link rel="components" href="crate-name">`, and its
  `note-list.html` is then `<prefix-note-list>`. Its class names stay its own, and its
  variables can be set by the app.
- Fields can hold types that such a crate derives `UiState` for.
- `cindra-markdown`, a crate of its own: `<md-view :text="reply">` shows a `Markdown`,
  which can grow while it streams in.
- `RichText`: one text with bold, italic, struck through, coloured and code parts. Keep
  it in a field and show it with `x-text`. See the `rich` example.
- Dev mode reloads components, and one that was missing once it is made.
- `cindra_compiler`: `components_folder`, `Crates`, `UiCrate` and `compile_file_with`.
- The `team` example.

### Changed

- IR version 4.
- `cindra_compiler::table_from_project` takes the project's `Crates`.
- `Compiled::files` lists components between the screen and the style sheets.

## [0.3.0] - 2026-12-29

Live apps: draw your own graphics, update the screen from other threads, and build
chats that follow the conversation. An app written for 0.2 should build unchanged,
unless it names the `Window` type.

### Added

- `<canvas id="...">`: an area the app draws, on the CPU. `Window::canvas` names
  the function that draws it, and `cindra::canvas` has the shapes, lines, text and
  colours. Only a drawing that came out different is painted. See the `chart`
  example.
- `Handle` changes the app from any thread and updates the screen. `Window::run_with`
  gives it to the app as it is made. A burst of changes is laid out once.
- `@keydown.enter="action()"` on a text input runs an action when Enter is pressed.
- `x-stick="bottom"` on a scrolling element keeps it at its end as items arrive, unless
  the user has scrolled up. Its items may differ in height.
- The `chat` example: replies that stream in from another thread.
- `Headless::canvas`, `Headless::reload` and `Headless::run_jobs`, for tests.
- `<canvas gpu id="...">` in markup, for drawing on the GPU later. For now it stays
  empty and logs an error.
- `Painter::set_layered`, which leaves a see-through hole for a GPU canvas.

### Fixed

- Text that wraps inside padding could lose its last line at some widths.

### Changed

- `cindra::Window` has the app's type as a parameter, which `run` works out.
- `platform::run_reloadable` takes the `Jobs` that handles queue.
- `Work` counts `canvases`.
- IR version 3. `NodeKind` has `Canvas`, `GpuCanvas` and `StickyScroll`, and `Event`
  has `Enter`.

## [0.2.0] - 2026-12-21

### Added

- Style sheets: `<link rel="stylesheet">` loads a `.css` file whose rules name a
  look, from properties and from `@apply` of utility classes. Dev mode reloads the
  sheets as well. Rules are a single class with optional `:hover` or `:active`.
- `compile_file` in the compiler, which compiles a screen with the sheets it links.
- CSS variables: declared in `:root` and read with `var(--name)` or
  `var(--name, fallback)`.
- Borders, the same on every side: `border`, `border-2`, `border-COLOR` and the
  CSS `border`, `border-width` and `border-color`.
- Font weights: `font-light` to `font-bold` and `font-weight`.
- `text-4xl` and `text-5xl`.
- Checkboxes: `<input type="checkbox" x-model="field">` shows a `bool` field and
  a click flips it, before any `@click` action runs. Classes can restyle the box.
- Display scaling, with `View::set_scale` and `Headless::set_scale`.
- The agent skill covers starting a project and has a starter theme.

### Fixed

- `flex-1` gives equal shares, as in Tailwind, whatever each item holds.
- Symbols such as `⌫` use the system's symbol font.

### Changed

- Window and layout sizes are logical pixels, so a screen looks the same size on a
  150% display as on a 100% one.
- IR version 2. `NodeKind` has `Checkbox`. `Decl` has `BorderWidth`, `BorderColor` and `FontWeight`.
- `PaintStyle` has `border_width` and `border`, and `TextStyle` has `weight`.
- `CompileError` has a `file` field, set when the error is in a style sheet.

## [0.1.0] - 2026-12-06

### Added

- Retained UI tree in `cindra-runtime`: node arena, Taffy flexbox layout,
  hit-testing, hover and click, damage tracking and a banded CPU painter.
- Show and hide a node and its subtree.
- Demo and benchmark example (`cindra-runtime/examples/demo.rs`).
- A module can be mounted, bound to an app and run: `view` (mounting, expression
  evaluation, bindings, reload), `state`, `platform` (the window loop) and a
  `testing::Headless` host, with `examples/ir_counter.rs`.
- Text: a node can show text (fixed in the module or set by a `Text` binding). It is
  shaped with Parley, sized during layout and drawn with `vello_cpu`. Fonts come
  from the system, looked up by name when text is first used.
- `FontSize` declaration in the IR, and `examples/snapshot.rs`, which paints the
  counter with no window and saves a PNG.
- `NodeKey::from_id`, so a node's key is the hash of its `id`. `Headless` finds nodes
  by id (`ui.click("add")`).
- `x-if`: a subtree is created when its condition turns true and removed when it
  turns false. Its bindings only run while it exists.
- `x-for` with keyed rows: loop variables point into the app's data, a click in a
  row runs with that row's values, and `x-if` works inside rows. `UiState::len`
  tells the runtime how long a list is.
- A click on something inside an interactive node goes to that node, as in a
  browser.
- Scroll containers (`NodeKind::Scroll`): the wheel scrolls, contents are clipped
  to the box, and hit-testing stops at its edge. An `x-for` directly inside one
  only keeps the rows near the viewport, with spacers for the rest, so a list of
  a million costs the same as a list of a hundred. Rows must all be one height.
- `examples/ir_roster.rs`, a scrolling list in a window.
- Text inputs: `x-model` (`Target::Model`) writes what is typed back through
  `UiState::set`. Click or Tab to focus; typing, deleting, moving and selecting
  with the keyboard work, on one line. `examples/ir_form.rs` shows it.
- Dragging selects text in an input. Input method (IME) composition is shown at
  the caret and written to the app only once committed.
- Copy, cut and paste in text inputs, through `arboard`. Pasted text is kept to
  one line. On Linux this is the X11 clipboard (XWayland under Wayland).
- Undo and redo (a word at a time), double click to select a word, Shift-click to
  extend, and a right-click menu drawn by the runtime.
- `cindra-compiler` compiles static HTML with Tailwind-style utility classes into
  an `IrModule`, with `line:column` errors for anything outside the subset.
  `cargo run -p cindra-compiler --example show` opens a file in a window.
- The compiler reads `x-text`, `x-show`, `:class`, `@click`, `x-model`, and
  `<template>` with `x-if` or `x-for`. Expressions are checked for names and types
  against the app's field table. `--example app` runs three apps from HTML.
- `#[derive(UiState)]` and `#[ui_actions]`, `Tracked<T>`, and
  `table_from_source` in the compiler, which reads an app's field table from its
  Rust source. `cargo run -p cindra --example todo` is an app written this way.
- `cindra::window(title).run(app, ui!("ui/index.html"))`. `ui!` compiles the screen
  while the app is built and puts it in the binary. Debug builds are in dev mode:
  each save of the file is swapped into the open window, keeping app data, focus,
  carets, undo history and scroll positions. `.dev_mode(false)` turns that off,
  and release builds do not contain it.
- `cindra check` compiles a screen and prints its errors.
- An agent skill in `skills/cindra/`, with a markup reference generated from the
  compiler (`cargo run -p cindra-compiler --example skill`). A test fails when it
  is out of date.
- `examples/stress.rs`, which times big lists with no window.
