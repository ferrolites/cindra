//! Turns the element tree into IR. It also applies text inheritance and block
//! layout, which the IR does not have.

use std::collections::HashSet;

use cindra_ir::{
    Action, ActionIdx, Binding, Color, Content, Decl, Event, EventBinding, FieldTable,
    FlexDirection, IrModule, IrNode, Length, LocalIdx, NodeIdx, NodeKey, NodeKind, Side, State,
    StrIdx, Style, StyleIdx, Target, Type,
};

use crate::CompileError;
use crate::classes::{self, Classes};
use crate::css::Sheet;
use crate::expr::{Local, Parser, describe};
use crate::markup::Element;

/// Elements the subset knows. They differ only in what a screen reader will
/// eventually be told, except for `input`.
pub(crate) const ELEMENTS: [&str; 18] = [
    "main", "div", "section", "article", "header", "footer", "nav", "aside", "h1", "h2", "h3",
    "h4", "p", "span", "button", "label", "ul", "li",
];

/// Width an input has when no class gives one, as it has no content to size it.
const INPUT_WIDTH: f32 = 200.0;

/// Side of a checkbox when no class gives one.
const CHECKBOX_SIZE: f32 = 18.0;

/// Size of a canvas when no class gives one, which is what HTML gives it.
const CANVAS_SIZE: (f32, f32) = (300.0, 150.0);

/// The controls that get a look of their own before any class.
#[derive(Clone, Copy)]
enum Control {
    None,
    Text,
    Checkbox,
    Canvas,
}

/// What a child takes from its parents unless it says otherwise.
#[derive(Clone, Copy, Default)]
struct Inherited {
    text_color: Option<Color>,
    font_size: Option<f32>,
    font_weight: Option<u16>,
}

/// Loop variables are numbered in a 64-bit set by the IR's checks.
const MAX_LOCALS: usize = 64;

struct Emitter<'a> {
    source: &'a str,
    sheet: &'a Sheet,
    table: &'a FieldTable,
    /// The loop variables in force where the walk is now.
    locals: Vec<Local>,
    module: IrModule,
    ids: HashSet<String>,
}

pub(crate) fn emit(
    source: &str,
    root: &Element,
    table: &FieldTable,
    sheet: &Sheet,
) -> Result<IrModule, CompileError> {
    let mut emitter = Emitter {
        sheet,
        source,
        table,
        locals: Vec::new(),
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
        if element.name == "template" {
            return self.template(element, parent, path, inherited);
        }
        let is_input = element.name == "input";
        let is_checkbox = is_input && element.attribute("type") == Some("checkbox");
        let is_canvas = element.name == "canvas";
        if !is_input && !is_canvas && !ELEMENTS.contains(&element.name.as_str()) {
            let message = format!("unsupported element <{}>", element.name);
            return Err(self.error(element, message));
        }
        self.check_attributes(element)?;
        if is_canvas {
            self.check_canvas(element)?;
        }

        let mut classes = Classes::default();
        for class in element.attribute("class").unwrap_or("").split_whitespace() {
            classes::apply(class, &mut classes, self.sheet)
                .map_err(|why| self.error(element, why))?;
        }
        inherited.text_color = classes.text_color.or(inherited.text_color);
        inherited.font_size = classes.font_size.or(inherited.font_size);
        inherited.font_weight = classes.font_weight.or(inherited.font_weight);

        if !element.text.is_empty() && !element.children.is_empty() {
            return Err(self.error(
                element,
                format!(
                    "<{}> has both text and elements; put the text in a <span>",
                    element.name
                ),
            ));
        }
        if is_canvas && classes.scrolls {
            return Err(self.error(element, "a <canvas> cannot scroll"));
        }
        let kind = match (is_input, classes.scrolls) {
            _ if is_canvas && element.attribute("gpu").is_some() => NodeKind::GpuCanvas,
            _ if is_canvas => NodeKind::Canvas,
            (true, _) if is_checkbox => NodeKind::Checkbox,
            (true, _) => NodeKind::TextInput,
            (false, true) if element.attribute("x-stick").is_some() => NodeKind::StickyScroll,
            (false, true) => NodeKind::Scroll,
            (false, false) => NodeKind::Box,
        };
        match element.attribute("x-stick") {
            Some(edge) if edge != "bottom" => {
                return Err(self.error(
                    element,
                    "write `x-stick=\"bottom\"`; there is no other edge",
                ));
            }
            Some(_) if !kind.scrolls() => {
                let why = "`x-stick` goes on an element that scrolls; add `overflow-y-auto`";
                return Err(self.error(element, why));
            }
            _ => {}
        }
        if kind.scrolls() && !element.text.is_empty() {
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
        let bound_text = element.attribute("x-text").is_some();
        if bound_text && !(element.text.is_empty() && element.children.is_empty()) {
            return Err(self.error(element, "an element with `x-text` must be empty"));
        }
        if bound_text && (is_input || kind.scrolls()) {
            return Err(self.error(element, "`x-text` cannot go on this element"));
        }
        let text = (!element.text.is_empty()).then(|| self.string(&element.text));
        let shows_text = text.is_some() || bound_text || is_input;
        let control = match kind {
            NodeKind::TextInput => Control::Text,
            NodeKind::Checkbox => Control::Checkbox,
            NodeKind::Canvas | NodeKind::GpuCanvas => Control::Canvas,
            _ => Control::None,
        };
        let style = self.style(element, classes, inherited, shows_text, control)?;

        let here = NodeIdx(self.module.nodes.len() as u32);
        self.module.nodes.push(IrNode {
            key,
            parent,
            end: here, // set below, once the children are written
            content: Content::Element { kind, text },
            style,
        });
        self.directives(element, here, shows_text)?;
        for (position, child) in element.children.iter().enumerate() {
            let path = format!("{path}/{position}");
            self.element(child, Some(here), &path, inherited)?;
        }
        self.module.nodes[here.0 as usize].end = NodeIdx(self.module.nodes.len() as u32);
        Ok(())
    }

    /// What a `<canvas>` needs. The app finds its canvas by `id`, so there must be
    /// one, and it must stand for a single place on screen.
    fn check_canvas(&self, element: &Element) -> Result<(), CompileError> {
        let problem = if element
            .attribute("gpu")
            .is_some_and(|value| !value.is_empty())
        {
            "`gpu` takes no value"
        } else if element.attribute("id").is_none_or(str::is_empty) {
            "a <canvas> needs an `id`, which is how the app finds it"
        } else if !element.children.is_empty() || !element.text.is_empty() {
            "a <canvas> must be empty; the app draws what is in it"
        } else if !self.locals.is_empty() {
            // Only `x-for` brings in loop variables.
            "a <canvas> cannot be inside an `x-for`"
        } else {
            return Ok(());
        };
        Err(self.error(element, problem))
    }

    fn check_attributes(&self, element: &Element) -> Result<(), CompileError> {
        for (name, value) in &element.attributes {
            let problem = match name.as_str() {
                "x-text" if element.name == "canvas" => {
                    "`x-text` cannot go on a <canvas>".to_string()
                }
                "class" | "id" | "x-text" | "x-show" | "x-stick" | ":class" | "@click" => continue,
                "gpu" if element.name == "canvas" => continue,
                "x-model" if element.name == "input" => continue,
                "x-model" => "`x-model` goes on an <input>".to_string(),
                "@keydown.enter"
                    if element.name == "input" && element.attribute("type") != Some("checkbox") =>
                {
                    continue;
                }
                "@keydown.enter" => "`@keydown.enter` goes on a text <input>".to_string(),
                n if n.starts_with("@keydown") => {
                    format!("`{n}` is not supported yet; the only key is `@keydown.enter`")
                }
                "x-if" | "x-for" | ":key" => format!("`{name}` goes on a <template>"),
                n if n.starts_with("x-model.") || n.starts_with("@click.") => {
                    format!("modifiers are not supported yet: `{n}`")
                }
                "type" if element.name == "button" && value == "button" => continue,
                "type" if element.name == "input" && (value == "text" || value == "checkbox") => {
                    continue;
                }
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

    /// A parser for one attribute's value, writing into the module.
    fn parser(&mut self, element: &Element, value: &str) -> Result<Parser<'_>, CompileError> {
        let source = self.source;
        Parser::new(value, self.table, &self.locals, &mut self.module.exprs)
            .map_err(|why| CompileError::at(source, element.offset, why))
    }

    /// The bindings and events an element asks for.
    fn directives(
        &mut self,
        element: &Element,
        node: NodeIdx,
        shows_text: bool,
    ) -> Result<(), CompileError> {
        for (name, value) in &element.attributes {
            // Every error from here names the attribute it came from.
            let source = self.source;
            let fail = |why: String| {
                CompileError::at(source, element.offset, format!("{name}=\"{value}\": {why}"))
            };
            match name.as_str() {
                "x-text" => {
                    let (expr, ty) = self.parser(element, value)?.whole().map_err(fail)?;
                    if matches!(ty, Type::List(_) | Type::Struct(_)) {
                        return Err(fail(format!("{} cannot be shown as text", describe(&ty))));
                    }
                    self.bind(node, Target::Text, expr);
                }
                "x-show" => {
                    let expr = self
                        .parser(element, value)?
                        .whole_of(&Type::Bool, "`x-show`")
                        .map_err(fail)?;
                    self.bind(node, Target::Show, expr);
                }
                "x-model" => {
                    // A text input writes what was typed; a checkbox writes a bool.
                    let ty = if element.attribute("type") == Some("checkbox") {
                        Type::Bool
                    } else {
                        Type::Str
                    };
                    let expr = self
                        .parser(element, value)?
                        .whole_of(&ty, "`x-model`")
                        .map_err(fail)?;
                    if !matches!(
                        self.module.exprs[expr.0 as usize],
                        cindra_ir::Expr::Path { .. }
                    ) {
                        return Err(fail("`x-model` needs a field to write to".into()));
                    }
                    self.bind(node, Target::Model, expr);
                }
                ":class" => {
                    let entries = self.parser(element, value)?.class_map().map_err(fail)?;
                    for (list, condition) in entries {
                        let style = self.patch(&list, shows_text).map_err(fail)?;
                        self.bind(node, Target::Class(style), condition);
                    }
                }
                "@click" | "@keydown.enter" => {
                    let event = if name == "@click" {
                        Event::Click
                    } else {
                        Event::Enter
                    };
                    let (action, arguments) = self.parser(element, value)?.call().map_err(fail)?;
                    self.module.events.push(EventBinding {
                        node,
                        event,
                        action: Action::Call(ActionIdx(action as u32), arguments),
                    });
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn bind(&mut self, node: NodeIdx, target: Target, expr: cindra_ir::ExprIdx) {
        self.module.bindings.push(Binding { node, target, expr });
    }

    /// The style a `:class` entry lays over the element's own while it is on.
    fn patch(&mut self, list: &str, shows_text: bool) -> Result<StyleIdx, String> {
        let mut classes = Classes::default();
        for class in list.split_whitespace() {
            classes::apply(class, &mut classes, self.sheet)?;
        }
        if classes.scrolls {
            return Err("scrolling cannot be switched on and off".into());
        }
        let mut base = Vec::new();
        base.extend(classes.direction.map(Decl::FlexDirection));
        base.extend(classes.base);
        if classes.text_color.is_some()
            || classes.font_size.is_some()
            || classes.font_weight.is_some()
        {
            // Children would not follow, since the IR does not inherit.
            if !shows_text {
                return Err("text classes in `:class` go on the element with the text".into());
            }
            base.extend(classes.text_color.map(Decl::TextColor));
            base.extend(classes.font_size.map(Decl::FontSize));
            base.extend(classes.font_weight.map(Decl::FontWeight));
        }
        let variants = [
            (State::Hover, classes.hover),
            (State::Active, classes.active),
        ]
        .into_iter()
        .filter(|(_, decls)| !decls.is_empty())
        .collect();
        Ok(self.shared_style(Style { base, variants }))
    }

    /// `<template x-if>` or `<template x-for>`.
    fn template(
        &mut self,
        element: &Element,
        parent: Option<NodeIdx>,
        path: &str,
        inherited: Inherited,
    ) -> Result<(), CompileError> {
        let Some(parent) = parent else {
            return Err(self.error(element, "the root cannot be a <template>"));
        };
        if element.children.is_empty() || !element.text.is_empty() {
            return Err(self.error(element, "a <template> holds elements"));
        }
        for (name, _) in &element.attributes {
            if !matches!(name.as_str(), "x-if" | "x-for" | ":key") {
                return Err(self.error(element, format!("`{name}` cannot go on a <template>")));
            }
        }

        let outer = self.locals.len();
        let content = match (element.attribute("x-if"), element.attribute("x-for")) {
            (Some(condition), None) => {
                let source = self.source;
                let cond = self
                    .parser(element, condition)?
                    .whole_of(&Type::Bool, "`x-if`")
                    .map_err(|why| {
                        CompileError::at(source, element.offset, format!("x-if: {why}"))
                    })?;
                Content::If { cond }
            }
            (None, Some(clause)) => self.for_clause(element, clause)?,
            _ => {
                return Err(self.error(element, "a <template> needs `x-if` or `x-for`"));
            }
        };

        // Keyed like any node, though it never shows.
        let here = NodeIdx(self.module.nodes.len() as u32);
        let style = self.shared_style(Style::default());
        self.module.nodes.push(IrNode {
            key: NodeKey::from_id(&format!("{path}/")),
            parent: Some(parent),
            end: here,
            content,
            style,
        });
        for (position, child) in element.children.iter().enumerate() {
            let path = format!("{path}/{position}");
            self.element(child, Some(here), &path, inherited)?;
        }
        self.module.nodes[here.0 as usize].end = NodeIdx(self.module.nodes.len() as u32);
        self.locals.truncate(outer);
        Ok(())
    }

    /// `item in list` or `(item, i) in list`, with `:key`. Leaves the loop
    /// variables in force for the template's contents.
    fn for_clause(&mut self, element: &Element, clause: &str) -> Result<Content, CompileError> {
        let source = self.source;
        let fail = |why: String| CompileError::at(source, element.offset, why);
        let shape = || fail(format!("write `x-for` as `item in list`, found `{clause}`"));

        let (names, list) = clause.split_once(" in ").ok_or_else(shape)?;
        let names = names.trim();
        let (item, index) = match names.strip_prefix('(').and_then(|n| n.strip_suffix(')')) {
            Some(pair) => {
                let (item, index) = pair.split_once(',').ok_or_else(shape)?;
                (item.trim(), Some(index.trim()))
            }
            None => (names, None),
        };
        let is_name = |n: &str| {
            n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        if !is_name(item) || index.is_some_and(|i| !is_name(i) || i == item) {
            return Err(shape());
        }
        if self.locals.len() + 2 > MAX_LOCALS {
            return Err(fail("too many nested loops".into()));
        }

        let (list, ty) = self
            .parser(element, list)?
            .whole()
            .map_err(|why| fail(format!("x-for: {why}")))?;
        let Type::List(item_type) = ty else {
            return Err(fail(format!("x-for needs a list, found {}", describe(&ty))));
        };
        let Some(key) = element.attribute(":key") else {
            return Err(fail(
                "`x-for` needs a `:key`, such as `:key=\"item.id\"`".into(),
            ));
        };

        let item_local = LocalIdx(self.locals.len() as u32);
        self.locals.push(Local {
            name: item.to_string(),
            index: item_local,
            ty: *item_type,
        });
        let index = index.map(|name| {
            let local = LocalIdx(self.locals.len() as u32);
            self.locals.push(Local {
                name: name.to_string(),
                index: local,
                ty: Type::Int {
                    signed: false,
                    bits: 64,
                },
            });
            local
        });

        let (key, key_type) = self
            .parser(element, key)?
            .whole()
            .map_err(|why| fail(format!(":key: {why}")))?;
        if !matches!(key_type, Type::Int { .. } | Type::Str) {
            return Err(fail("a `:key` is an integer or text".into()));
        }
        Ok(Content::For {
            list,
            key,
            item: item_local,
            index,
        })
    }

    fn shared_style(&mut self, style: Style) -> StyleIdx {
        // Elements that look alike share one entry.
        let found = self.module.styles.iter().position(|s| *s == style);
        let at = found.unwrap_or_else(|| {
            self.module.styles.push(style);
            self.module.styles.len() - 1
        });
        StyleIdx(at as u32)
    }

    fn style(
        &mut self,
        element: &Element,
        classes: Classes,
        inherited: Inherited,
        shows_text: bool,
        control: Control,
    ) -> Result<StyleIdx, CompileError> {
        let own_font_size = classes.font_size;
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
        match control {
            Control::Text => base.push(Decl::Width(Length::Px(INPUT_WIDTH))),
            // A box with a border, sized for its mark. Classes come after, so
            // they can change any of it.
            Control::Checkbox => base.extend([
                Decl::Width(Length::Px(CHECKBOX_SIZE)),
                Decl::Height(Length::Px(CHECKBOX_SIZE)),
                Decl::BorderWidth(1.0),
                Decl::Radius(3.0),
                Decl::Padding(Side::Left, 3.0),
                Decl::FontSize(12.0),
            ]),
            Control::Canvas => base.extend([
                Decl::Width(Length::Px(CANVAS_SIZE.0)),
                Decl::Height(Length::Px(CANVAS_SIZE.1)),
            ]),
            Control::None => {}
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
            // A checkbox keeps the size of its mark unless its own class says.
            let font_size = match control {
                Control::Checkbox => own_font_size,
                _ => inherited.font_size,
            };
            base.extend(font_size.map(Decl::FontSize));
            base.extend(inherited.font_weight.map(Decl::FontWeight));
        }

        let variants = [
            (State::Hover, classes.hover),
            (State::Active, classes.active),
        ]
        .into_iter()
        .filter(|(_, decls)| !decls.is_empty())
        .collect();
        Ok(self.shared_style(Style { base, variants }))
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
