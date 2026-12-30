# cindra-markdown

Markdown for [Cindra](https://github.com/ferrolites/cindra) apps. It is made for text
that is still arriving, such as the reply of a language model: only the end is drawn
again.

```rust
use cindra::prelude::*;
use cindra_markdown::Markdown;

#[derive(UiState)]
struct App {
    reply: Markdown,
}

// Markdown::from("# Hello") for a whole text, and as more of it arrives:
app.reply.push_str("some **more**");
```

```html
<link rel="components" href="cindra-markdown">
<main>
  <md-view :text="reply"></md-view>
</main>
```

## Copying code

`:copyable="true"` puts a Copy button on code blocks. Cindra has no clipboard for apps
yet, so the app does the copying, for instance with the `arboard` crate:

```html
<md-view :text="reply" :copyable="true" @copy="copy($event)"></md-view>
```

## Colours

Text takes its colour from the element around it. The rest are variables:

```css
:root {
  --md-code: #18181b;    /* behind code blocks */
  --md-line: #3f3f46;    /* borders, rules and quotes */
  --md-muted: #a1a1aa;   /* the language of a code block */
  --md-button: #27272a;  /* the Copy button */
}
```

## What it shows

Headings, paragraphs, **bold**, *italic*, ~~struck~~ and `code`, lists in lists, tasks,
quotes, code blocks, rules and tables.

Not yet: links that can be clicked (the address is shown instead), images, and colours
in code. HTML is shown as it is written.

## Example

```sh
cargo run -p cindra-markdown --example stream
```
