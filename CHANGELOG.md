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
- Placeholder crates for the IR, macros, compiler and CLI.

### Changed

- `NodeId` is generational, so IDs of removed nodes are rejected.
- `UiCore` is now `UiTree`, and the painter moved to `cindra_runtime::render`.
