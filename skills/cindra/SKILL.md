---
name: cindra
description: Build desktop apps with Cindra, a Rust GUI toolkit where the UI is HTML with Alpine-style attributes (x-text, x-for, @click) and the state is a plain Rust struct. Use when a project depends on the `cindra` crate, uses `ui!("...html")`, or the user asks for a Cindra screen.
---

# Cindra

A Cindra app is a Rust struct plus an HTML file. There is no JavaScript and no
virtual DOM. The HTML is checked against the struct when the app is built.

## Starting a project

```sh
cargo new my-app
cd my-app
cargo add cindra
```

Then write `ui/index.html`, `ui/style.css` and `src/main.rs` as below, and run
`cindra check` before `cargo run`.

## Layout

```text
Cargo.toml        depends on `cindra`
src/main.rs       the state, its actions, and main
ui/index.html     the screen (a path in `ui!` is relative to the folder with Cargo.toml)
ui/style.css      the colours and named looks
ui/components/    parts used more than once; user-card.html is <user-card>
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

- Fields can be numbers, `bool`, `String`, `RichText`, `Option<T>`, `Vec<T>`,
  `Tracked<T>` and structs that derive `UiState`. Mark anything else `#[ui(skip)]`.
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

## Text with more than one style

An element holds one text, so a bold word inside a sentence is not a `<b>`. Keep a
`RichText` in a field and show it with `x-text`:

```rust
use cindra::text::SpanStyle;   // RichText and Color are in the prelude

self.hint = RichText::new().push("Press ").code("Enter").push(" to ").bold("send");
self.log.add("failed", SpanStyle::new().bold().color(Color::hex(0xef4444)));   // in place
```

- Also: `italic`, `strike`, `colored(text, color)` and `styled(text, style)`. `SpanStyle`
  has `mono` too, for letters of one width with no background.
- Size, base colour and base weight come from the element's classes.
- Markup can only show it: no `+`, `==` or `x-model`. There are no links in it yet.

## Components

Markup used more than once goes in a file in `ui/components/`. The file name needs a
`-`, and is the tag. `ui/components/user-card.html`:

```html
<props name role="'Guest'" active="false"></props>
<div class="card" :class="{ 'border-blue-500': active }">
  <span x-text="name"></span>
  <span class="muted" x-text="role"></span>
  <slot></slot>
</div>
```

```html
<user-card :name="user.name" :active="selected == user.id">
  <button class="btn" @click="select(user.id)"><span>Select</span></button>
</user-card>
```

- `:name="expr"` gives a value and `name="text"` gives text. A prop with no default is
  required. A default is a literal, so text needs quotes inside: `role="'Guest'"`.
- A component sees only its props, never the app's fields or actions. To reach the app
  it sends an event: declare it with `<props text @copy>`, send it with
  `@click="copy(text)"`, and handle it on the tag with `@copy="save($event)"`. An event
  carries one value or none. `@click` on the tag goes to the component's root.
- `class`, `:class`, `id` and events on the tag go to the component's root element.
- An `id` inside a component works only if the component is used once.
- For a second place to put things, use `<slot name="footer">` and `slot="footer"` on
  the element that goes there.

### From another crate

With a library of components in `Cargo.toml`, link it before the root element. Its tags
start with its prefix, and its types can be fields of the app:

```html
<link rel="components" href="cindra-notes">
<main><note-list :items="notes" @pick="open($event)"></note-list></main>
```

For markdown, such as the reply of a language model, use `cindra-markdown`: a field
`reply: Markdown`, `self.reply.push_str(&piece)` as it arrives, and
`<md-view :text="reply"></md-view>` in the screen.

To write such a library, put components in `ui/components/`, name them without the
prefix (`list.html`), use the prefix in tags (`<note-list>`) and in `:root` variables
(`--note-color`), and add this to its `Cargo.toml`:

```toml
[package.metadata.cindra]
prefix = "note"
```

## Drawing

For a chart, gauge or picture, put `<canvas id="chart" class="w-full grow"></canvas>` in the
HTML and draw it from the state:

```rust
use cindra::canvas::{Anchor, Path};   // Canvas and Color are in the prelude

impl App {                            // not in the #[ui_actions] block
    fn draw_chart(&self, canvas: &mut Canvas) {
        let color = Color::hex(0x3b82f6);
        canvas.fill_rect(0.0, 0.0, canvas.width() * self.level, 8.0, color);
        canvas.lines(&[(0.0, 40.0), (50.0, 20.0)], 2.0, color);
        canvas.text_at(Anchor::Middle, "Label", canvas.width() / 2.0, 50.0, 12.0, Color::WHITE);
    }
}

cindra::window("Stats")
    .canvas("chart", App::draw_chart)
    .run(App::default(), ui!("ui/index.html"))
```

- Also: `fill_circle`, `line`, `fill(&path, color)`, `stroke(&path, width, color)` and
  `color.alpha(0.5)`. Positions are logical pixels from the canvas's top-left corner.
- It is drawn again after every action, so there is nothing to refresh. Draw only
  from the state, and keep slow work out of it.
- There are no images, animation or pointer positions yet, and `<canvas gpu>` is not
  supported yet: it stays empty.

## Slow work

An action runs on the window's thread, so a network call or long computation in one
freezes the window. Do it on another thread and send the result back through a
`Handle`:

```rust
#[derive(UiState)]
struct App {
    reply: String,
    busy: bool,
    #[ui(skip)]
    handle: Handle<App>,              // in the prelude
}

#[ui_actions]
impl App {
    fn ask(&mut self) {
        if self.busy { return; }      // a second click must not start a second thread
        self.busy = true;
        self.reply.clear();
        let handle = self.handle.clone();
        std::thread::spawn(move || {
            for part in slow_request() {
                // False once the window has closed.
                if !handle.update(move |app| app.reply.push_str(&part)) { return; }
            }
            handle.update(|app| app.busy = false);
        });
    }
}

cindra::window("Ask").run_with(
    |handle| App { reply: String::new(), busy: false, handle },
    ui!("ui/index.html"),
)
```

- `update` returns at once. The change runs later on the window's thread, in order,
  and the screen follows. Keep slow work out of the closure itself.
- Copy what the thread needs out of `self` first; the thread cannot borrow the app.
- The list may have changed by the time a result arrives. Find the item by its id,
  not by an index taken earlier.
- Report failures through the handle as well, so `busy` never stays set.

## Chats and logs

A list that grows at the end wants `x-stick="bottom"` on its scrolling element. It stays
at the newest item, and stops following while the user has scrolled up to read:

```html
<div id="log" class="grow overflow-y-auto flex flex-col gap-2" x-stick="bottom">
  <template x-for="message in messages" :key="message.id">
    <p x-text="message.text"></p>
  </template>
</div>
```

- Give every parent up to the root a height (`h-full`, or `grow` in a `flex flex-col`),
  or the list grows past the window rather than scrolling.
- Without `x-stick`, a list directly in a scrolling element needs items of one height,
  and only the ones in view exist. With it, heights may differ but every item exists,
  so drop the oldest once there are more than about a thousand.

## Making it look good

The window is black and text is white unless you say otherwise, and no element has
a default style: an `<h1>` or `<button>` looks like a `<span>` until you give it
classes. Start from a theme like this and name every repeated look:

```css
:root {
  --page: #09090b;
  --card: #18181b;
  --line: #3f3f46;
  --accent: #2563eb;
  --accent-hover: #3b82f6;
  --muted: #a1a1aa;
}

.page { @apply flex flex-col gap-4 p-6; background: var(--page); }
.card { @apply flex flex-col gap-3 p-4 rounded-xl border; background: var(--card); border-color: var(--line); }
.title { @apply text-2xl font-bold; }
.muted { @apply text-sm; color: var(--muted); }
.field { @apply h-10 px-3 py-2 rounded-lg border grow; background: var(--page); border-color: var(--line); }
.btn { @apply flex justify-center items-center h-10 px-4 rounded-lg font-semibold; background: var(--accent); }
.btn:hover { background: var(--accent-hover); }
```

```html
<link rel="stylesheet" href="style.css">
<main class="page">
  <h1 class="title">Notes</h1>
  <div class="card">
    <span class="muted">Add something to remember.</span>
    <div class="flex gap-2">
      <input class="field" x-model="draft" @keydown.enter="add()">
      <button class="btn" @click="add()"><span>Add</span></button>
    </div>
  </div>
</main>
```

- Centre a button's label by putting it in a `<span>`, as `.btn` above expects.
- Give an input `px-3 py-2` so its text is not against the edge.
- Give an input that has a button beside it `@keydown.enter` with the same action.
  The input keeps the focus, so clear its field in the action, ready for the next.
- Sizes are logical pixels; the display's scale is applied for you.

## Working: check every change

Use `cindra check` as the loop. It compiles the screens against the state in `src/`
without building the app, and takes a moment.

```sh
cindra check                        # ui/index.html
cindra check ui/index.html ui/settings.html
cindra check --src crates/app/src   # when the state is somewhere else
```

If the command is not found, install it. If it rejects something the reference
allows, it is older than the app's `cindra`; install it again with `--force`:

```sh
cargo install cindra-cli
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
- In `:class`, text colour, size and weight go on the element that holds the text,
  not on a parent such as the button around it.
- `:class` entries apply in the order written. Put a highlight after a theme class,
  or the theme's background covers it.
- Variables cannot change while the app runs. A second theme needs its own classes,
  switched with `:class`, so offer one only when asked.
- Use `flex-1` for keys or columns of equal width; `grow` keeps their own widths.
- A `div` stacks its children. Add `flex` to put them in a row.
- Give elements an `id` if their state (focus, scroll) should survive a reload.

## Not available yet

Computed methods, grid, borders on one side, text
alignment, selects, images, media queries, scrollbars, accessibility, `x-transition`, `.debounce`, and the built-in
`toggle()` and `set()`. Tell the user when a request needs one of these.
