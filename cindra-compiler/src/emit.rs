//! Turning the element tree into IR.
//!
//! Nodes are written parents first, as the IR wants them. Two things CSS does by
//! itself are done here, because the IR does not: text colour and size are
//! inherited, and an element without `flex` stacks its children as a block would.

use std::collections::HashSet;

use cindra_ir::{
    Color, Content, Decl, FieldTable, FlexDirection, IrModule, IrNode, Length, NodeIdx, NodeKey,
    NodeKind, State, StrIdx, Style, StyleIdx,
};

use crate::CompileError;
use crate::classes::{self, Classes};
use crate::markup::Element;

/// Elements the subset knows. They differ only in what a screen reader will
/// eventually be told, except for `input`.
const ELEMENTS: [&str; 18] = [
    "main", "div", "section", "article", "header", "footer", "nav", "aside", "h1", "h2", "h3",
    "h4", "p", "span", "button", "label", "ul", "li",
];

/// Width an input has when no class gives one, as it has no content to size it.
const INPUT_WIDTH: f32 = 200.0;

/// What a child takes from its parents unless it says otherwise.
#[derive(Clone, Copy, Default)]
struct Inherited {
    text_color: Option<Color>,
    font_size: Option<f32>,
}

struct Emitter<'a> {
    source: &'a str,
    module: IrModule,
    ids: HashSet<String>,
}

pub(crate) fn emit(
    source: &str,
    root: &Element,
    table: &FieldTable,
) -> Result<IrModule, CompileError> {
    let mut emitter = Emitter {
        source,
        module: IrModule {
            schema: table.schema_hash(),
            strings: Vec::new(),
            nodes: Vec::new(),
            styles: Vec::new(),
            exprs: Vec::new(),
            bindings: Vec::new(),
            events: Vec::new(),
        },
        ids: HashSet::new(),
    };
    emitter.element(root, None, "", Inherited::default())?;
    Ok(emitter.module)
}

impl Emitter<'_> {
    fn error(&self, element: &Element, message: impl Into<String>) -> CompileError {
        CompileError::at(self.source, element.offset, message)
    }

    /// Writes `element` and everything in it. `path` says where it is, such as
    /// `/0/2`, and gives its key when it has no `id`.
    fn element(
        &mut self,
        element: &Element,
        parent: Option<NodeIdx>,
        path: &str,
        mut inherited: Inherited,
    ) -> Result<(), CompileError> {
        let is_input = element.name == "input";
        if !is_input && !ELEMENTS.contains(&element.name.as_str()) {
            let message = if element.name == "template" {
                "<template> with `x-if` and `x-for` is not supported yet".to_string()
            } else {
                format!("unsupported element <{}>", element.name)
            };
            return Err(self.error(element, message));
        }
        self.check_attributes(element)?;

        let mut classes = Classes::default();
        for class in element.attribute("class").unwrap_or("").split_whitespace() {
            classes::apply(class, &mut classes).map_err(|why| self.error(element, why))?;
        }
        inherited.text_color = classes.text_color.or(inherited.text_color);
        inherited.font_size = classes.font_size.or(inherited.font_size);

        if !element.text.is_empty() && !element.children.is_empty() {
            return Err(self.error(
                element,
                format!(
                    "<{}> has both text and elements; put the text in a <span>",
                    element.name
                ),
            ));
        }
        let kind = match (is_input, classes.scrolls) {
            (true, _) => NodeKind::TextInput,
            (false, true) => NodeKind::Scroll,
            (false, false) => NodeKind::Box,
        };
        if kind == NodeKind::Scroll && !element.text.is_empty() {
            return Err(self.error(element, "a scrolling element cannot hold text directly"));
        }

        let key = match element.attribute("id") {
            Some(id) => {
                if !self.ids.insert(id.to_string()) {
                    return Err(self.error(element, format!("the id `{id}` is used twice")));
                }
                NodeKey::from_id(id)
            }
            // A path starts with `/`, so it is unlikely to be anyone's id.
            None => NodeKey::from_id(&format!("{path}/")),
        };
        let text = (!element.text.is_empty()).then(|| self.string(&element.text));
        let shows_text = text.is_some() || is_input;
        let style = self.style(element, classes, inherited, shows_text, is_input)?;

        let here = NodeIdx(self.module.nodes.len() as u32);
        self.module.nodes.push(IrNode {
            key,
            parent,
            end: here, // set below, once the children are written
            content: Content::Element { kind, text },
            style,
        });
        for (position, child) in element.children.iter().enumerate() {
            let path = format!("{path}/{position}");
            self.element(child, Some(here), &path, inherited)?;
        }
        self.module.nodes[here.0 as usize].end = NodeIdx(self.module.nodes.len() as u32);
        Ok(())
    }

    fn check_attributes(&self, element: &Element) -> Result<(), CompileError> {
        for (name, value) in &element.attributes {
            let problem = match name.as_str() {
                "class" | "id" => continue,
                "type" if element.name == "button" && value == "button" => continue,
                "type" if element.name == "input" && value == "text" => continue,
                "type" => format!("`type=\"{value}\"` is not supported"),
                "style" => "inline styles are not supported; use classes".to_string(),
                n if n.starts_with("x-") || n.starts_with(':') || n.starts_with('@') => {
                    format!("`{n}` is not supported yet")
                }
                n => format!("unsupported attribute `{n}`"),
            };
            return Err(self.error(element, problem));
        }
        Ok(())
    }

    fn style(
        &mut self,
        element: &Element,
        classes: Classes,
        inherited: Inherited,
        shows_text: bool,
        is_input: bool,
    ) -> Result<StyleIdx, CompileError> {
        let mut base = Vec::new();
        // A block stacks its children; `flex` puts them in a row unless told
        // otherwise.
        let direction = classes.direction.unwrap_or(if classes.flex {
            FlexDirection::Row
        } else {
            FlexDirection::Column
        });
        if direction == FlexDirection::Column && !element.children.is_empty() {
            base.push(Decl::FlexDirection(FlexDirection::Column));
        }
        if is_input {
            base.push(Decl::Width(Length::Px(INPUT_WIDTH)));
        }
        let has_background = classes
            .base
            .iter()
            .any(|decl| matches!(decl, Decl::Background(_)));
        if !has_background && !(classes.hover.is_empty() && classes.active.is_empty()) {
            return Err(self.error(
                element,
                "`hover:bg-*` and `active:bg-*` need a `bg-*` class to change from",
            ));
        }
        base.extend(classes.base);
        if shows_text {
            base.extend(inherited.text_color.map(Decl::TextColor));
            base.extend(inherited.font_size.map(Decl::FontSize));
        }

        let variants = [
            (State::Hover, classes.hover),
            (State::Active, classes.active),
        ]
        .into_iter()
        .filter(|(_, decls)| !decls.is_empty())
        .collect();
        let style = Style { base, variants };

        // Elements that look alike share one entry.
        let found = self.module.styles.iter().position(|s| *s == style);
        let at = found.unwrap_or_else(|| {
            self.module.styles.push(style);
            self.module.styles.len() - 1
        });
        Ok(StyleIdx(at as u32))
    }

    fn string(&mut self, text: &str) -> StrIdx {
        let found = self.module.strings.iter().position(|s| s == text);
        let at = found.unwrap_or_else(|| {
            self.module.strings.push(text.to_string());
            self.module.strings.len() - 1
        });
        StrIdx(at as u32)
    }
}
