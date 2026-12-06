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
> **Cindra is very young.** You can build a small app with it today, but there is
> no accessibility support yet and any release may break the API.

## Why

HTML is a pretty good way to describe an interface. Shipping a whole browser to
render it is a pretty expensive one. And most desktop UIs sit still most of the
time, so they shouldn't be burning CPU or holding a few hundred megabytes while
they do.

So Cindra takes the parts of the web that are nice to write and leaves the rest.

- **A strict subset of HTML.** Flexbox and Tailwind-style classes. If something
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

Cindra is not on crates.io yet.

```sh
git clone https://github.com/ferrolites/cindra
cd cindra
cargo run -p cindra --example todo
```

Edit `cindra/examples/todo/todo.html` while the window is open and save.

Measured on Windows 11, release builds, private working set: the boxes-only demo
uses about 10 MB at 1080p, and a counter with text about 10.7 MB. The target for
a bare app is 25 MB or less at idle. Accessibility is not in these numbers.

## With an AI agent

The repository has a skill that teaches coding agents Cindra's markup and state rules.
With an agent that supports skills:

```sh
npx skills add ferrolites/cindra
```

The `cindra` command has nothing to do with it, and works the same without.

## Where it's going

| Status | Milestone |
| :----: | --------- |
| ✅ | Window, CPU rendering and dirty-region repaint |
| ✅ | Flexbox layout, scrolling and virtualized lists |
| ✅ | Text and input editing, clipboard and IME |
| ✅ | HTML compiler, state macros and hot reload |
| ⬜ | Accessibility |
| ⬜ | Components, grid and more of CSS |
| 🟨 | The `cindra` CLI: `check` works, `new` and `ship` do not |

See the [roadmap](ROADMAP.md) and [changelog](CHANGELOG.md). The details live in
the [technical spec](TechSpecs.md) and the
[architecture notes](TechArchitecture.md).

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first.

## License

[MPL-2.0](LICENSE). You can build closed-source apps with Cindra, but if you
distribute changes to Cindra's own files, share them.

The command-line tool in `cindra-cli` is [GPL-3.0-only](cindra-cli/LICENSE).

The Cindra logo is not covered by these licenses. It is
[CC BY-ND 4.0](assets/logo/LICENSE.md): use it with credit, but don't alter it.
