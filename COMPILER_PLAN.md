# HTML compiler plan

Milestones 1 to 4 are built; 5 and 6 are not. This plans `cindra-compiler`: HTML in,
`IrModule` out. The markup rules are in sections 3 to 5 of the
[spec](TechSpecs.md); the crate's job and dependencies are in section 2.4 of the
[architecture notes](TechArchitecture.md).

## What success looks like

The three hand-written fixtures (`testing::counter`, `roster`, `form`) are
rewritten as `.html` files, compile to modules that pass the same headless tests,
and the hand-written Rust modules are deleted.

## Where the field table comes from (decided: read the source)

The compiler has to know the app's fields and actions to turn `user.name` into
indices. A macro cannot hand that to another macro, and a build script runs before
the app's types exist.

| Option | For | Against |
| --- | --- | --- |
| **Read the Rust source with `syn`** (chosen) | Works in `build.rs`, `cindra check` and `cindra dev` without running anything | Sees only what is written: a type from a macro or an alias is not understood |
| The app prints its own table | Always exactly right | The app must build and run before markup can be checked |
| The derive writes a file | Simple to read back | Macros with side effects go stale and break with incremental builds |

The risk of reading source is contained: the module carries the schema hash, so if
the compiler and the derive ever disagree, mounting fails loudly instead of
reading the wrong field. Both should share one piece of code that turns a `syn`
struct into a `FieldTable`.

## Pipeline

```text
.html --html5gum--> tokens --strict tree builder--> markup tree
markup tree --components flattened--> markup tree
markup tree + FieldTable --expressions, directives, classes--> IrModule
IrModule --validate()--> bytes
```

Every stage keeps the source position, so every error is `file:line:column`, says
what is wrong, and suggests what to write instead.

## Milestones

Each ends with something that runs.

1. **Static markup.** (done) Elements, text, `id`, and a first set of utility classes
   (flex, gap, padding, size, background, text colour and size, radius). Done when
   a hand-written `.html` shows in a window.
2. **Expressions and directives** (done, except as below), against a field table written by hand:
   `x-text`, `x-show`, `:class`, `@click`, `x-if`, `x-for` with `:key`, `x-model`.
   `overflow-y-auto` becomes a scroll container. Done when the three fixtures
   compile from HTML.

   Left out of it: `a ? b : c`, `.length`, `toggle()` and `set()`, placeholders,
   and borders. The hand-written Rust modules are still there, since the
   runtime's own tests use them.
3. **Field table from source** (done), and `#[derive(UiState)]` and `#[ui_actions]` in
   `cindra-macros`. Done when an app has no hand-written `UiState`.
4. **`cindra dev`** (done without a command: every debug build is in dev mode,
   `ui!` embeds the screen, and release builds have no watcher or compiler): watch, recompile, `replace_module`. Done when saving a file
   changes the open window without losing what was typed.
5. **Components:** `<ui-props>`, slots, attribute fallthrough. Done when the
   team-directory sketch compiles.
6. **`subset.txt`**, `cindra check`, and the spec's LLM test (16 of 20 prompts
   compile unedited).

Start with 1 and 2. They need no macros and no CLI.

## What the runtime and IR still lack

The compiler can only emit what exists. The team-directory sketch needs:

| Gap | Needed by milestone |
| --- | --- |
| Border width and colour, font weight | 1 |
| Placeholder text on inputs | 2 |
| Text mixed with elements in one node (today a text node has no children) | 2, or reject it with a clear error |
| `a ? b : c`, `.length` | 2 |
| Built-in `toggle()` and `set()` actions | 2 |
| `.debounce` and `.lazy` on `x-model` | 3 |
| Computed methods, including `x-for` over a computed list | 3 |
| Focus and scroll kept across `replace_module` | 4 |
| Bound attributes such as `:id` and `:disabled` | 5 |
| Grid | later |

Anything not supported yet is a compile error that says so. Silently ignoring a
class or attribute would teach authors, and language models, the wrong subset.

## How it is tested

- **Golden modules:** a small `.html` beside the `IrModule` it should produce.
- **Errors:** a bad input beside the exact message and position expected.
- **End to end:** compile, mount in `Headless`, click and type.
- **Fuzzing, later:** `cindra dev` feeds the parser half-typed files, so it must
  never panic.

## Open questions

1. How is a node's key derived from its structural path, so that hot reload keeps
   state when a sibling is added above it? Today it is the position of the node
   and of every node above it, so adding a sibling changes it.
2. When are `.css` files read? Utility classes came first.
3. Should `hover:` work on an element with no event? Today it does not, because
   the runtime only tracks the pointer over elements that take clicks.
