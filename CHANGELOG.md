# Changelog

Notable changes to Cindra. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Nothing has been
released yet; until 1.0, any release may break the API.

## [Unreleased]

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
- Copy, cut and paste in text inputs, through `arboard`. Pasted text is kept to\n  one line. On Linux this is the X11 clipboard (XWayland under Wayland).\n- Undo and redo (a word at a time), double click to select a word, Shift-click to
  extend, and a right-click menu drawn by the runtime.
- `cindra-compiler` compiles static HTML with Tailwind-style utility classes into
  an `IrModule`, with `line:column` errors for anything outside the subset.
  `cargo run -p cindra-compiler --example show` opens a file in a window.
- `examples/stress.rs`, which times big lists with no window.
- Placeholder crates for the IR, macros, compiler and CLI.

### Changed

- IR version 1: `Target::Model` was added.
- Text is clipped to its node's box.
- `NodeId` is generational, so IDs of removed nodes are rejected.
- `UiCore` is now `UiTree`, and the painter moved to `cindra_runtime::render`.
- A node with no background now paints nothing, where it used to paint black.
