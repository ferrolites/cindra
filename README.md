<div align="center">

<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/cindra-lockup-dark.svg">
    <img src="assets/logo/cindra-lockup.svg" alt="Cindra" width="372">
  </picture>
</h1>

**Native desktop apps in Rust, with the UI written in HTML.**<br>
No webview, no JavaScript, and no GPU context just to draw some buttons.

[Why](#why) · [Live apps](#live-apps) · [Try it](#try-it) · [Roadmap](ROADMAP.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

</div>

> [!WARNING]
> Cindra is young, and any release may break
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
- **Alpine-style attributes** such as `x-for`, `x-model`, `@click` and `@keydown.enter`.
- **Your state is a plain struct.** No virtual DOM, no hooks, no rust ownership shenanigans. Methods take `&mut self` and change things.
- **Drawn on the CPU.** Only the damaged parts of the window get repainted.
- **Live when you need it.** Draw on a `<canvas>`, and update the screen from any
  thread.
- **Hot reload in debug builds.** Release binaries carry the compiled screen and
  no parser.

## What it looks like

`ui/index.html`:

```html
<main class="flex flex-col gap-3 p-4 bg-zinc-950 text-white">
  <input class="px-2 py-1 h-8 rounded bg-zinc-800" x-model="draft" @keydown.enter="add()">
  <button class="px-3 py-1 h-8 rounded bg-blue-600" @click="add()">Add</button>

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

## Background Work

Slow work goes on its own thread. A `Handle` sends the result back, and the screen
updates itself:

```rust
#[derive(UiState)]
struct App {
    progress: u32,
    #[ui(skip)]
    handle: Handle<App>,
}

#[ui_actions]
impl App {
    fn start(&mut self) {
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            for percent in 1..=100 {
                std::thread::sleep(std::time::Duration::from_millis(50)); // the slow part
                if !handle.update(move |app| app.progress = percent) {
                    return; // the window has closed
                }
            }
        });
    }
}
```

And anything HTML can't draw, you can:

```rust
impl App {
    fn draw_bar(&self, canvas: &mut Canvas) {
        let width = canvas.width() * self.progress as f32 / 100.0;
        canvas.fill_rect(0.0, 0.0, width, canvas.height(), Color::hex(0x2563eb));
    }
}

fn main() -> cindra::Result {
    cindra::window("Progress")
        .canvas("bar", App::draw_bar)
        .run_with(|handle| App { progress: 0, handle }, ui!("ui/index.html"))
}
```

```html
<main class="flex flex-col gap-3 p-4">
  <canvas id="bar" class="w-full h-2 bg-zinc-800"></canvas>
  <button class="px-3 py-1 h-8 rounded bg-blue-600" @click="start()">Start</button>
</main>
```

It is drawn again whenever the state changes, so there is nothing to refresh. For a
list that keeps growing, like a chat or a log, `x-stick="bottom"` follows the newest
item until you scroll up.

## Try it

```sh
cargo add cindra
```

On Linux, building needs the fontconfig development files
(`libfontconfig1-dev` on Debian and Ubuntu).

Or run an example, then edit `cindra/examples/todo/todo.html` and save:

```sh
git clone https://github.com/ferrolites/cindra
cd cindra
cargo run -p cindra --example todo
```

| Example | Shows |
| --- | --- |
| `todo` | Lists, inputs and style sheets |
| `team` | A component with props and a slot |
| `rich` | Bold, code and colours in one text |
| `chart` | Drawing on a `<canvas>` |
| `chat` | Replies streaming in from another thread |

Markdown is in a crate of its own, [cindra-markdown](cindra-markdown/), which works
while the text is still streaming in.

## With an AI agent

If you want to use AI to build apps, we got a skill for you!

```sh
npx skills add ferrolites/cindra
```

## License

[MPL-2.0](LICENSE), so your app can be closed source. The CLI is
[GPL-3.0-only](cindra-cli/LICENSE). The logo is
[CC BY-ND 4.0](assets/logo/LICENSE.md).
