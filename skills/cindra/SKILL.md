---
name: cindra
description: Build desktop apps with Cindra, a Rust GUI toolkit where the UI is HTML with Alpine-style attributes (x-text, x-for, @click) and the state is a plain Rust struct. Use when a project depends on the `cindra` crate, uses `ui!("...html")`, or the user asks for a Cindra screen.
---

# Cindra

A Cindra app is a Rust struct plus an HTML file. There is no JavaScript and no
virtual DOM. The HTML is checked against the struct when the app is built.

## Layout

```text
Cargo.toml        depends on `cindra`
src/main.rs       the state, its actions, and main
ui/index.html     the screen (a path in `ui!` is relative to the folder with Cargo.toml)
```

## The state

```rust
use cindra::prelude::*;

#[derive(UiState)]
struct Todo { id: u32, title: String, done: bool }

#[derive(UiState, Default)]
struct App {
    draft: String,
    todos: Tracked<Vec<Todo>>,   // wrap long lists in Tracked
    next_id: u32,
}

#[ui_actions]
impl App {
    fn add(&mut self) { /* ... */ }
    fn remove(&mut self, id: u32) { /* ... */ }
}

fn main() -> cindra::Result {
    cindra::window("To-do").size(420, 520).run(App::default(), ui!("ui/index.html"))
}
```

- Fields can be numbers, `bool`, `String`, `Option<T>`, `Vec<T>`, `Tracked<T>` and
  structs that derive `UiState`. Mark anything else `#[ui(skip)]`.
- Only methods in the `#[ui_actions]` block can be called from HTML. They take
  `&mut self` and owned arguments (numbers, `bool`, `String`) and return nothing.
- The app struct needs exactly one `#[ui_actions]` block, even an empty one.
- Everything the screen should show lives in the struct. There is nowhere else
  for state, so a counter is a field and a method, never a variable in the HTML.

## The screen

Plain HTML, Alpine-style attributes and Tailwind-style classes. The full list is
in [references/markup.md](references/markup.md); read it before writing markup.
The rules that matter most:

- One root element. Close every tag (`<div></div>`, not `<div />`).
- An element holds text or child elements, never both. Put text in a `<span>`.
- Repeat with `<template x-for="item in items" :key="item.id">`. The `:key` is
  required.
- Anything not in the reference is a compile error. Do not guess at classes or
  attributes; use the nearest one that is listed.
- A look used more than once gets a name in `ui/style.css`, linked with
  `<link rel="stylesheet" href="style.css">` before the root element:
  `.btn { @apply px-4 h-10 rounded bg-blue-600; }` and `.btn:hover { @apply bg-blue-500; }`.
  Do not repeat the same long class list on many elements.
- Logic does not go in HTML. There are no ternaries, no `.length`, no arithmetic
  except `+`. Add a field or a method to the struct instead.

## Working: check every change

Use `cindra check` as the loop. It compiles the screens against the state in `src/`
without building the app, and takes a moment.

```sh
cindra check                        # ui/index.html
cindra check ui/index.html ui/settings.html
cindra check --src crates/app/src   # when the state is somewhere else
```

If the command is not found, install it once:

```sh
cargo install --git https://github.com/ferrolites/cindra cindra-cli
```

1. Write or change the struct and the HTML.
2. Run `cindra check`. A mistake is printed as `file:line:column: message`, and the
   message usually says what to write instead.
3. Fix it and run `cindra check` again. Repeat until every file says `ok`. Do not
   hand back a screen that has not passed.
4. Then `cargo build`. A screen that passes `cindra check` compiles in the app too.
5. A debug build reloads the HTML each time it is saved, so markup changes need no
   restart. Changes to Rust code need one.

Run it again after changing the struct, too: renaming a field breaks every screen
that uses it, and `cindra check` finds them all.

## Common mistakes

- `x-model` needs a `String` field, not an `Option<String>` or a number.
- Conditions (`x-show`, `x-if`, `:class`) need `bool`, not an `Option<bool>`.
  Compare instead: `selected == user.id` works on an `Option`.
- `hover:bg-*` only works on an element that also has a `bg-*` class, and only
  on elements that have `@click` or are inputs.
- A `div` stacks its children. Add `flex` to put them in a row.
- Give elements an `id` if their state (focus, scroll) should survive a reload.

## Not available yet

Components and `<slot>`, computed methods, borders, font weights, grid,
CSS variables and media queries, scrollbars, accessibility, `x-transition`, `.debounce`, and the built-in
`toggle()` and `set()`. Tell the user when a request needs one of these.
