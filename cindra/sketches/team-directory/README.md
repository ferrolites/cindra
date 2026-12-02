# API sketch: team directory

What it should feel like to build an app on Cindra. **Nothing here is compiled.**
Cargo only builds `src/`, `examples/` and `tests/`, so this folder can use types
that don't exist yet. It is the target the runtime's public API is designed
against; when the API is built, this becomes a real example.

- [main.rs](main.rs): the app, written against the intended API of the `cindra` crate
- [ui/index.html](ui/index.html) and [ui/components/user-card.html](ui/components/user-card.html): the markup, from the spec's example
- [tests.rs](tests.rs): testing the same app with no window

## What the user touches

The whole API fits in a few lines:

```rust
use cindra::prelude::*;        // everything, in one import

fn main() -> cindra::Result {
    cindra::window("Team directory")
        .size(960, 640)
        .run(App::default(), ui!("ui/index.html"))
}
```

| Name | What it is |
| --- | --- |
| `prelude` | The derives, `Tracked`, `Ctx` and the rest, so one `use` is enough |
| `window(title)` | Starts describing a window; `.size()`, `.min_size()` and so on |
| `.run(app, ui)` | Opens the window and blocks until it closes |
| `ui!("path")` | The compiled markup: read from disk in debug builds, embedded in release |
| `Ctx` | Optional last argument of an action, for async work and OS features |
| `testing::Headless` | The same app with no window, for tests |

**The user never sees** `winit`, `softbuffer`, `UiTree`, `IrModule` or any index
type. Those are the runtime's business.

## Choices to react to

1. **`ctx` is an ordinary argument.** An action asks for `&mut Ctx` only when it
   needs one, and markup never passes it. The alternative is storing a handle in
   the app struct, which means `Option` fields and `unwrap`. The spec shows
   `ctx.spawn(...)` but not how an action gets `ctx`; this is my proposal.
2. **One `ui!` for both modes.** There is nothing to switch for release. The cost
   is a macro that does something different per profile, so it must say so in its
   documentation (rule 15).
3. **The window is described before the app.** `.run(app, ui)` takes the state as
   an argument. The spec's shorthand `App::default().run("ui/index.html")` is a
   method the derive would add to the user's struct; I'd keep it as a shortcut
   but not as the main form, since it hides where the window options go.
4. **Tests find nodes by `id`.** Markup already uses `id` for stable keys, so
   tests get readable handles for free. Rows made by `x-for` build theirs from
   the row (`'select-' + users[i].id`).
5. **Tests can see the work done.** `last_update()` reports how many bindings
   ran and whether layout ran. That turns "only what changed is recomputed" into
   something a test can check, not just a claim.
6. **Errors are `cindra::Result`.** A bad module in a dev reload shows an error
   and keeps the old UI; it never closes the app.

## Not in this sketch

Multiple windows, tray icons, notifications, file pickers, and snapshot/undo.
They fit as more methods on `Ctx` and on the window builder, and nothing above
should need to change.

## Open questions

- Is `cindra::window(...)` or `cindra::App::new(...)` the better entry point?
- Does the dev-mode `ui!` path resolve against the crate root or the working
  directory? Crate root is more predictable.
- How does an app mutate a `Tracked<T>` field without `*app.users = ...`? The
  deref in the sketch is the least pleasant line.
