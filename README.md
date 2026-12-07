<div align="center">

<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/cindra-lockup-dark.svg">
    <img src="assets/logo/cindra-lockup.svg" alt="Cindra" width="372">
  </picture>
</h1>

**Native desktop apps in Rust, with the UI written in HTML.**<br>
No webview, no JavaScript, and no GPU context just to draw some buttons.

[Why](#why) · [Try it](#try-it) · [Roadmap](ROADMAP.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

</div>

> [!WARNING]
> Cindra is young. There is no accessibility support yet, and any release may break
> the API.

## Why

HTML is a pretty good way to describe an interface. Shipping a whole browser to
render it is a pretty expensive one. And most desktop UIs sit still most of the
time, so they shouldn't be burning CPU or holding a few hundred megabytes while
they do.

So Cindra takes the parts of the web that are nice to write and leaves the rest.

- **A strict subset of HTML and CSS.** Flexbox, Tailwind-style classes and your own
  class names from `.css` files. If something
  isn't supported, you get an error that tells you where.
- **Alpine-style attributes** such as `x-for`, `x-model` and `@click`.
- **Your state is a plain struct.** No virtual DOM, no hooks, no rust ownership shenanigans. Methods take `&mut self` and change things.
- **Drawn on the CPU.** Only the damaged parts of the window get repainted.
- **Hot reload in debug builds.** Release binaries carry the compiled screen and
  no parser.

## What it looks like

`ui/index.html`:

```html
<main class="flex flex-col gap-3 p-4 bg-zinc-950 text-white">
  <input class="px-2 h-8 rounded bg-zinc-800" x-model="draft">
  <button class="h-8 rounded bg-blue-600" @click="add()">Add</button>

  <template x-for="(todo, i) in todos" :key="i">
    <p x-text="todo"></p>
  </template>
</main>
```

`src/main.rs`:

```rust
use cindra::prelude::*;

#[derive(UiState, Default)]
struct App {
    draft: String,
    todos: Tracked<Vec<String>>,
}

#[ui_actions]
impl App {
    fn add(&mut self) {
        self.todos.push(std::mem::take(&mut self.draft));
    }
}

fn main() -> cindra::Result {
    cindra::window("To-do").run(App::default(), ui!("ui/index.html"))
}
```

## Try it

```sh
cargo add cindra --git https://github.com/ferrolites/cindra
```

The version on crates.io (0.1.0) is older and has no style sheets.

Or run the example, then edit `cindra/examples/todo/todo.html` and save:

```sh
git clone https://github.com/ferrolites/cindra
cd cindra
cargo run -p cindra --example todo
```

## With an AI agent

If you want to use AI to build apps, we got a skill for you!

```sh
npx skills add ferrolites/cindra
```

## License

[MPL-2.0](LICENSE), so your app can be closed source. The CLI is
[GPL-3.0-only](cindra-cli/LICENSE). The logo is
[CC BY-ND 4.0](assets/logo/LICENSE.md).
