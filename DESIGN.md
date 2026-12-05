# Design rules

Cindra is a [Ferrolite](https://ferrolite.org/) project: Rust with less weight.

## Ferrolite principles

Summarised from [ferrolite.org/principles](https://ferrolite.org/principles).

- **Simple first.** An API should read like plain Rust.
- **Your time counts.** Pick the simple way, then measure.
- **Fast enough.** Small and quick, measured, not guessed.
- **Let macros help.** Macros should serve the reader, not hide the code.
- **Correct and maintainable.** Simple is not sloppy.
- **Built in the open.** Source, benchmarks and mistakes.

## Cindra rules

### Documentation

1. Every module starts with a `//!` comment saying what it's for.
2. Every public item has a doc comment. Say why or what it guarantees, not what
   the name already says.
   Enums are documented as a whole: a variant or its field gets a comment only
   for what its name and type cannot say, such as a unit or a sign.

### Boundaries

3. Release builds contain no HTML, CSS or SVG parser, file watcher or debug
   tooling.
4. `cindra-ir` has no windowing, rendering, parsing or async dependencies.
5. App behaviour stays in the app. The runtime never knows what a button means.

### Safety

6. Data from outside the binary is validated and returns errors, never panics.
7. Panics are for programmer mistakes, with a clear message.
8. No `unsafe` without a `// SAFETY:` comment explaining why it holds.

### Performance

9. Do nothing while idle: no polling or frame loop.
10. Redo only what changed.
11. Performance claims name a release build, platform and metric.

### Code

12. Behaviour changes come with tests.
13. A new dependency needs a reason, with default features off where practical.
14. No `Rc<RefCell>` webs in app-facing APIs.
15. Code must be explainable. Prefer plain, repetitive code to clever code.
    Macros are allowed, but each one documents why it exists and what it expands
    to. This applies to everyone, agents included.

The reasoning behind the structure is in
[TechArchitecture.md](TechArchitecture.md).
