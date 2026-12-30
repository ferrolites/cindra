//! A plain-text list of what the compiler accepts. It is the reference in the
//! Cindra agent skill (`skills/cindra/`), so it is kept short.
//!
//! Elements, classes and colours come from the compiler's own tables. The rest is
//! written here, and a test compiles its example.

use crate::classes::{fixed_names, palette, spaced_prefixes};
use crate::emit::ELEMENTS;

/// A screen that uses every directive, which the tests compile.
pub(crate) const EXAMPLE: &str = r#"<main class="flex flex-col gap-2 p-4 bg-zinc-950 text-white">
  <input id="draft" class="w-64 h-8 px-2 rounded bg-zinc-800" x-model="draft" @keydown.enter="add()">
  <button class="px-3 h-8 rounded bg-blue-600 hover:bg-blue-500" @click="add()">Add</button>
  <p x-show="open" x-text="draft"></p>
  <div class="overflow-y-auto h-48 flex flex-col gap-1">
    <template x-for="(todo, i) in todos" :key="todo.id">
      <div class="flex gap-2 h-8 px-2 bg-zinc-900" :class="{ 'bg-blue-900': selected == todo.id }"
           @click="select(todo.id)">
        <span x-text="todo.title"></span>
        <template x-if="selected == todo.id"><span>*</span></template>
      </div>
    </template>
  </div>
</main>
"#;

/// What the compiler accepts, as plain text.
pub fn reference() -> String {
    let mut text = String::new();
    let mut section = |title: &str, body: &str| {
        text.push_str(title);
        text.push('\n');
        text.push_str(body.trim_end());
        text.push_str("\n\n");
    };

    section(
        "CINDRA MARKUP REFERENCE",
        "One file is one screen with a single root element. Write plain HTML with\n\
         Alpine-style attributes. There is no JavaScript. Everything not listed is a\n\
         compile error. Close every tag: `<div></div>`, never `<div />`.",
    );

    section(
        "ELEMENTS",
        &format!(
            "{}\ninput (single line; type=\"text\" or none)\n\
             input type=\"checkbox\" (x-model a bool; a click flips it)\n\
             canvas (the app draws it with Window::canvas; needs an id, is empty, 300 by 150\n\
             \x20       unless sized, not in x-for. `<canvas gpu>` is not supported yet and stays empty)\ntemplate (only with x-if or x-for)\n\
             An element holds text or elements, not both. Put text in a <span>.",
            ELEMENTS.join(" ")
        ),
    );

    section(
        "ATTRIBUTES",
        "class, id\n\
         x-text=\"expr\"       text of an empty element; a RichText field shows its styles\n\
         x-show=\"expr\"       keep the element, hide it while false\n\
         x-model=\"field\"     on <input>: a text field (String), written as you type,\n\
         \x20                   or on a checkbox a bool field\n\
         x-stick=\"bottom\"    on a scrolling element: stay at the end as items are added,\n\
         \x20                   unless the user has scrolled up. For chats and logs; its items\n\
         \x20                   may differ in height, and all exist, so keep it to about 1000\n\
         :class=\"{ 'classes': expr }\"   classes that apply while expr is true\n\
         @click=\"action(args)\"   call a method of the app\n\
         @keydown.enter=\"action(args)\"   on a text <input>: call it when Enter is pressed\n\
         <template x-if=\"expr\">   mount its contents while expr is true\n\
         <template x-for=\"item in list\" :key=\"item.id\">   one copy per item; :key is required\n\
         <template x-for=\"(item, i) in list\" :key=\"i\">   i is the position, from 0\n\
         Not supported: x-data, x-ref, x-init, x-effect, x-transition, modifiers such as\n\
         .debounce or .stop, other keys, style=\"...\", other attributes.",
    );

    section(
        "COMPONENTS",
        "components/user-card.html, next to the screen, is <user-card></user-card> in it. The\n\
         name needs a `-`. The file is one root element, with its props before it:\n\
         <props name role=\"'Guest'\" active=\"false\"></props>\n\
         A prop with a default (a literal; text in quotes) may be left out. On the tag,\n\
         :name=\"expr\" gives a value and name=\"text\" gives text. Inside, only the props can be\n\
         read, not the app's fields or actions.\n\
         class, :class, id and events on the tag go to the root element; x-* do not.\n\
         <slot></slot> holds what is inside the tag, <slot name=\"foot\"> the elements with\n\
         slot=\"foot\", and what is in the <slot> itself shows if there is none.\n\
         <props text @copy> declares an event, @click=\"copy(text)\" inside sends it with\n\
         one value or none, and @copy=\"save($event)\" on the tag handles it.\n\
         <link rel=\"components\" href=\"crate-name\"> before the root brings the components of a\n\
         crate the app depends on. Their tags start with the crate's prefix.\n\
         Not supported: a component inside itself.",
    );

    section(
        "EXPRESSIONS",
        "Fields of the app (`name`, `user.name`, `users[i]`), loop variables, numbers,\n\
         'text', true, false, `!`, `&&`, `||`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `+` and\n\
         parentheses.\n\
         `==` and `!=` accept an Option; everything else needs the plain type. Conditions\n\
         are bool. `+` adds numbers or joins text.\n\
         Not supported: `a ? b : c`, `.length`, `-`, `*`, `/`, assignment, method calls,\n\
         toggle(), set(). Put the logic in a method of the app.",
    );

    let (families, shades) = palette();
    let spaced: Vec<String> = spaced_prefixes().map(|p| format!("{p}-N")).collect();
    section(
        "CLASSES",
        &format!(
            "{}\n\
             {}   (N is a number of 4 pixel units, such as p-4 or w-64)\n\
             bg-COLOR  text-COLOR  border-COLOR   COLOR is white, black, or FAMILY-SHADE\n\
             hover:bg-COLOR  active:bg-COLOR   (the element also needs a bg-* class)\n\
             FAMILY: {}\n\
             SHADE: {}\n\
             A div stacks its children. Add `flex` to put them in a row.\n\
             A border takes room and is the same on every side.\n\
             Text starts at the top left of its box. To centre or right-align it, put it\n\
             in a <span> and give the parent flex justify-center items-center.\n\
             Not supported: grid, positioning, shadows, text-center, other variants.",
            fixed_names().collect::<Vec<_>>().join(" "),
            spaced.join(" "),
            families.collect::<Vec<_>>().join(" "),
            shades.join(" "),
        ),
    );

    section(
        "STYLE SHEETS",
        "Name a look you use more than once. Put <link rel=\"stylesheet\" href=\"style.css\">\n\
         before the root element; the path is relative to the HTML file. A rule is one class:\n\
         .btn { @apply px-4 h-10 rounded bg-blue-600; padding: 8px 16px; }\n\
         .btn:hover { @apply bg-blue-500; }\n\
         @apply lists utility classes. Properties: width height min-width min-height\n\
         max-width max-height padding margin (and -top -right -bottom -left) gap background\n\
         color font-size font-weight border (1px solid #333) border-width border-color\n\
         border-radius display (flex, block, none) flex-direction flex-wrap\n\
         flex-grow flex-shrink align-items justify-content overflow-y. Lengths are px, rem, %\n\
         or auto; colours are #rgb or #rrggbb. Only the background can change on :hover and\n\
         :active. Classes on an element apply in the order written, so the last one wins.\n\
         A class name must not be a built-in class.\n\
         Variables: declare them in :root { --accent: #2563eb; } and use var(--accent) or\n\
         var(--accent, #fff) as a property value. They work across all linked sheets, but\n\
         not inside @apply.\n\
         Not supported: other selectors, @media, @import, calc(), rgb(), !important, <style>,\n\
         style=\"...\".",
    );

    section("EXAMPLE", EXAMPLE);
    text.truncate(text.trim_end().len());
    text.push('\n');
    text
}

/// [`reference()`] as the Markdown file the skill ships. `skills/cindra/references/
/// markup.md` must equal this; the `skill` example rewrites it.
pub fn reference_file() -> String {
    format!(
        "# Cindra markup reference\n\n\
         Generated from the compiler by `cargo run -p cindra-compiler --example skill`. \
         Do not edit by hand.\n\n```text\n{}```\n",
        reference()
    )
}

#[cfg(test)]
mod tests {
    use cindra_ir::{ActionDef, FieldDef, FieldTable, StructDef, StructIdx, Type};

    use super::*;
    use crate::classes::{fixed_names, palette, spaced_prefixes};
    use crate::compile;

    fn field(name: &str, ty: Type) -> FieldDef {
        FieldDef {
            name: name.into(),
            ty,
        }
    }

    /// An app for the example: `draft`, `open`, `selected`, a list of `todos`, and
    /// the actions `add` and `select`.
    fn table() -> FieldTable {
        let number = Type::Int {
            signed: false,
            bits: 32,
        };
        FieldTable {
            structs: vec![
                StructDef {
                    name: "App".into(),
                    fields: vec![
                        field("draft", Type::Str),
                        field("open", Type::Bool),
                        field("selected", Type::Option(Box::new(number.clone()))),
                        field("todos", Type::List(Box::new(Type::Struct(StructIdx(1))))),
                    ],
                },
                StructDef {
                    name: "Todo".into(),
                    fields: vec![field("id", number.clone()), field("title", Type::Str)],
                },
            ],
            actions: vec![
                ActionDef {
                    name: "add".into(),
                    params: vec![],
                },
                ActionDef {
                    name: "select".into(),
                    params: vec![number],
                },
            ],
        }
    }

    fn accepts(class: &str) -> bool {
        compile(&format!("<div class=\"{class}\"></div>"), &table()).is_ok()
    }

    #[test]
    fn the_example_compiles() {
        compile(EXAMPLE, &table()).unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn every_class_it_lists_is_accepted() {
        for name in fixed_names() {
            assert!(accepts(name), "{name}");
        }
        for prefix in spaced_prefixes() {
            assert!(accepts(&format!("{prefix}-4")), "{prefix}");
        }
        let (families, shades) = palette();
        let families: Vec<_> = families.collect();
        for family in &families {
            for shade in shades {
                assert!(accepts(&format!("bg-{family}-{shade}")), "{family}-{shade}");
            }
        }
    }

    #[test]
    fn it_names_each_element_and_family() {
        let text = reference();
        for element in ELEMENTS {
            assert!(text.contains(element), "{element}");
        }
        assert!(text.contains("zinc") && text.contains("overflow-y-auto"));
        assert!(text.ends_with("</main>\n"), "{text:?}");
    }
}
