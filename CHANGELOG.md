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
- Placeholder crates for the IR, macros, compiler and CLI.

### Changed

- `NodeId` is generational, so IDs of removed nodes are rejected.
- `UiCore` is now `UiTree`, and the painter moved to `cindra_runtime::render`.
- A node with no background now paints nothing, where it used to paint black.
