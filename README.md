<div align="center">

<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/cindra-lockup-dark.svg">
    <img src="assets/logo/cindra-lockup.svg" alt="Cindra" width="372">
  </picture>
</h1>

**Native desktop apps in Rust, with the UI written in HTML.**<br>
No webview, no JavaScript, and no GPU context just to draw some buttons.

[Why](#why) · [Try it](#what-you-can-run-today) · [Roadmap](ROADMAP.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

</div>

> [!WARNING]
> **Cindra is very young.** Today it can lay out boxes, handle hover and clicks,
> and repaint only what changed. It can't read HTML or draw text yet....

## Why

HTML is a pretty good way to describe an interface. Shipping a whole browser to
render it is a pretty expensive one. And most desktop UIs sit still most of the
time, so they shouldn't be burning CPU or holding a few hundred megabytes while
they do.

So Cindra takes the parts of the web that are nice to write and leaves the rest.

- **A strict subset of HTML and CSS.** Flexbox, grid and Tailwind-style classes.
  If something isn't supported, you get an error that tells you where.
- **Alpine-style attributes** such as `x-for`, `x-model` and `@click`.
- **Your state is a plain struct.** No virtual DOM, no hooks, no `Rc<RefCell>`
  maze. Methods take `&mut self` and change things.
- **Drawn on the CPU.** Only the damaged parts of the window get repainted.
- **One compiled format** for both hot reload and release builds, and release
  binaries ship without any parser.

## What it should look like

This is the goal, not what works today.

```html
<main class="p-6 flex flex-col gap-4">
  <input x-model.debounce="search" placeholder="Search team..." />

  <template x-for="user in users" :key="user.id">
    <button @click="select_user(user.id)" x-text="user.name"></button>
  </template>
</main>
```

```rust
#[derive(UiState, Default)]
struct App {
    search: String,
    selected_id: Option<u32>,
    users: Tracked<Vec<User>>,
}

#[ui_actions]
impl App {
    fn select_user(&mut self, id: u32) {
        self.selected_id = Some(id);
    }
}

fn main() {
    App::default().run("ui/index.html");
}
```

## What you can run today

```sh
git clone https://github.com/BersisSe/cindra
cd cindra
cargo run --release -p cindra-runtime --example demo
```

On Windows 11, its first frame at 1080p uses about 10 MB of private working set.
That's boxes only, with no text or accessibility tree, so expect the number to
grow. The target for a real app is 25 MB or less at idle.

## Where it's going

| Status | Milestone |
| :----: | --------- |
| ✅ | Window, CPU rendering and dirty-region repaint |
| ✅ | Flexbox layout, hover and click |
| ⬜ | Text, input editing, IME and accessibility |
| ⬜ | Smooth scrolling through 10,000 rows |
| ⬜ | HTML/CSS compiler and state macros |
| ⬜ | Hot reload and the `cindra` CLI |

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
