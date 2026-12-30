//! Turns the element tree into IR. It also applies text inheritance and block
//! layout, which the IR does not have.
//!
//! A component leaves no trace in the IR. Its tag is replaced by its contents, read
//! in a [`Scope`] of their own, and what it was given is read in the tag's scope.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use cindra_ir::{
    Action, ActionIdx, Binding, Color, Content, Decl, Event, EventBinding, Expr, FieldTable,
    FlexDirection, IrModule, IrNode, Length, Literal, LocalIdx, NodeIdx, NodeKey, NodeKind, Side,
    State, StrIdx, Style, StyleIdx, Target, Type,
};

use crate::CompileError;
use crate::classes::{self, Classes};
use crate::component::{Component, File, Library, closest, is_component, is_element_event};
use crate::css::Sheet;
use crate::expr::{Call, Local, Names, Parser, Prop, describe};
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

/// How deep elements, components and slots may nest together. The IR's own checks
/// allow a little more.
const MAX_DEPTH: usize = 120;

/// Most nodes and expressions one screen may have, as in the IR's own checks.
/// Components that use each other can multiply into very many.
const MAX_ENTRIES: usize = 65_536;

/// What a piece of markup can refer to. It depends on the file the markup is
/// written in, not on where it ends up.
#[derive(Clone)]
struct Scope<'a> {
    file: &'a File,
    names: Names,
    /// The component the markup is written in, if it is in one.
    within: Option<Rc<Use<'a>>>,
    /// What that component was given to hold, by the name of the slot.
    slots: Rc<HashMap<&'a str, Slot<'a>>>,
    /// What the component's tag does with its events, by name.
    handlers: Rc<HashMap<&'a str, Handler<'a>>>,
}

/// `@copy="save($event)"` on a component's tag.
struct Handler<'a> {
    attribute: (&'a str, &'a str),
    offset: usize,
    scope: Scope<'a>,
}

/// One use of a component.
struct Use<'a> {
    name: &'a str,
    /// Where its tag is, as `file:line:column`.
    place: String,
    /// The component that tag is written in.
    outer: Option<Rc<Use<'a>>>,
}

/// Elements given to a component, and the scope they are written in.
#[derive(Clone)]
struct Slot<'a> {
    elements: Vec<&'a Element>,
    scope: Scope<'a>,
}

/// Names and values, as written on a tag.
type Attributes<'a> = Vec<(&'a str, &'a str)>;

/// `class`, `id` and events written on a component's tag. They go on its root.
#[derive(Clone)]
struct Extra<'a> {
    tag: &'a Element,
    attributes: Attributes<'a>,
    scope: Scope<'a>,
}

impl Scope<'_> {
    /// An error at byte `offset`. In a component it also says which use of it is
    /// being compiled, as the mistake may be in what it was given.
    fn error(&self, offset: usize, message: impl Into<String>) -> CompileError {
        let mut message = message.into();
        let mut within = self.within.as_deref();
        while let Some(component) = within {
            message += &format!("\n  in <{}> at {}", component.name, component.place);
            within = component.outer.as_deref();
        }
        self.file.error(offset, message)
    }

    /// The names of the components the markup is written in, innermost first.
    fn components(&self) -> impl Iterator<Item = &str> {
        std::iter::successors(self.within.as_deref(), |component| {
            component.outer.as_deref()
        })
        .map(|component| component.name)
    }
}

struct Emitter<'a> {
    /// The class names of each owner of files, the app first.
    sheets: &'a [Sheet],
    table: &'a FieldTable,
    /// `None` for markup given as text, which has no folder to find them in.
    library: Option<&'a Library>,
    /// The scope of the markup being walked.
    scope: Scope<'a>,
    /// How many loop variables are in force, seen by the scope or not.
    loop_variables: usize,
    depth: usize,
    module: IrModule,
    ids: HashSet<String>,
}

pub(crate) fn emit(
    screen: &File,
    table: &FieldTable,
    sheets: &[Sheet],
    library: Option<&Library>,
) -> Result<IrModule, CompileError> {
    let mut emitter = Emitter {
        sheets,
        table,
        library,
        scope: Scope {
            file: screen,
            names: Names::default(),
            within: None,
            slots: Rc::default(),
            handlers: Rc::default(),
        },
        loop_variables: 0,
        depth: 0,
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
    let root = &screen.document.root;
    emitter.element(root, None, "", Inherited::default(), &[])?;
    Ok(emitter.module)
}

impl<'a> Emitter<'a> {
    fn error(&self, element: &Element, message: impl Into<String>) -> CompileError {
        self.scope.error(element.offset, message)
    }

    /// Runs `body` with `scope` in force.
    fn in_scope<T>(&mut self, scope: Scope<'a>, body: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.scope, scope);
        let result = body(self);
        self.scope = outer;
        result
    }

    /// Writes `element` and everything in it, whatever kind of thing it is.
    /// `extras` are what component tags put on it, the innermost tag first.
    fn element(
        &mut self,
        element: &'a Element,
        parent: Option<NodeIdx>,
        path: &str,
        inherited: Inherited,
        extras: &[Extra<'a>],
    ) -> Result<(), CompileError> {
        if self.depth == MAX_DEPTH {
            let message = format!("elements and components nest more than {MAX_DEPTH} deep");
            return Err(self.error(element, message));
        }
        if self.module.nodes.len().max(self.module.exprs.len()) >= MAX_ENTRIES {
            return Err(self.error(element, "this screen has too many elements"));
        }
        self.depth += 1;
        let written = match element.name.as_str() {
            "slot" => self.slot(element, parent, path, inherited),
            "template" => {
                if let Some(extra) = extras.iter().find(|extra| !extra.attributes.is_empty()) {
                    let message = format!(
                        "`{}` cannot go here, because the component's root is a <template>",
                        extra.attributes[0].0
                    );
                    return Err(extra.scope.error(extra.tag.offset, message));
                }
                self.template(element, parent, path, inherited)
            }
            name if is_component(name) => self.component(element, parent, path, inherited, extras),
            _ => self.plain(element, parent, path, inherited, extras),
        };
        self.depth -= 1;
        written
    }

    /// Writes the component that `tag` stands for in its place.
    fn component(
        &mut self,
        tag: &'a Element,
        parent: Option<NodeIdx>,
        path: &str,
        inherited: Inherited,
        extras: &[Extra<'a>],
    ) -> Result<(), CompileError> {
        let name = tag.name.as_str();
        let Some(library) = self.library else {
            let message = "this screen uses a component, so it must be compiled from its file";
            return Err(self.error(tag, message));
        };
        // Loading has read every component there is a tag for.
        let component = library
            .components
            .get(name)
            .ok_or_else(|| self.error(tag, format!("there is no component <{name}>")))?;
        if self.scope.components().any(|outer| outer == name) {
            let message = format!("<{name}> cannot contain itself, directly or through another");
            return Err(self.error(tag, message));
        }

        let within = Rc::new(Use {
            name,
            place: self.scope.file.place(tag.offset),
            outer: self.scope.within.clone(),
        });
        let mut scope = Scope {
            file: &component.file,
            names: Names {
                locals: Vec::new(),
                props: Some(Rc::default()),
                events: Rc::new(component.events.clone()),
                event: None,
            },
            within: Some(within),
            slots: Rc::default(),
            handlers: Rc::default(),
        };
        scope.handlers = Rc::new(self.handlers(tag, component)?);
        let (props, attributes) = self.props(tag, component, &scope)?;
        scope.names.props = Some(Rc::new(props));
        scope.slots = Rc::new(self.slots(tag, component)?);

        let mut all = vec![Extra {
            tag,
            attributes,
            scope: self.scope.clone(),
        }];
        all.extend(extras.iter().cloned());
        self.in_scope(scope, |emitter| {
            let root = &component.file.document.root;
            emitter.element(root, parent, path, inherited, &all)
        })
    }

    /// What `tag` does with the events of its component. An event that it leaves out
    /// does nothing.
    fn handlers(
        &self,
        tag: &'a Element,
        component: &Component,
    ) -> Result<HashMap<&'a str, Handler<'a>>, CompileError> {
        let mut handlers = HashMap::new();
        for (name, value) in &tag.attributes {
            let Some(event) = name.strip_prefix('@') else {
                continue;
            };
            if component.events.iter().any(|declared| declared == event) {
                let handler = Handler {
                    attribute: (name, value),
                    offset: tag.offset,
                    scope: self.scope.clone(),
                };
                handlers.insert(event, handler);
            } else if !is_element_event(event) {
                let hint = closest(event, &component.events)
                    .map(|other| format!("; did you mean `@{other}`?"))
                    .unwrap_or_default();
                let message = format!("<{}> has no event `@{event}`{hint}", tag.name);
                return Err(self.error(tag, message));
            }
        }
        Ok(handlers)
    }

    /// Sorts the attributes of `tag` into the component's props and those that go
    /// on its root. `inside` is the component's scope, with no props yet.
    fn props(
        &mut self,
        tag: &'a Element,
        component: &'a Component,
        inside: &Scope<'a>,
    ) -> Result<(Vec<Prop>, Attributes<'a>), CompileError> {
        let mut for_root = Vec::new();
        for (name, value) in &tag.attributes {
            let plain = name.strip_prefix(':').unwrap_or(name);
            if component.props.iter().any(|prop| prop.name == plain) {
                continue;
            }
            let problem = match name.as_str() {
                "class" | ":class" | "id" => {
                    for_root.push((name.as_str(), value.as_str()));
                    continue;
                }
                n if n.starts_with('@') => {
                    // The others are the component's own, and handled already.
                    if n.strip_prefix('@').is_some_and(is_element_event) {
                        for_root.push((name.as_str(), value.as_str()));
                    }
                    continue;
                }
                "slot" => continue,
                "x-if" | "x-for" | ":key" => format!("`{name}` goes on a <template>"),
                n if n.starts_with("x-") => {
                    format!("`{n}` cannot go on a component; put it on an element around it")
                }
                _ => {
                    let hint = closest(plain, component.props.iter().map(|prop| &prop.name))
                        .map(|other| format!("; did you mean `{other}`?"))
                        .unwrap_or_default();
                    format!("<{}> has no prop `{plain}`{hint}", tag.name)
                }
            };
            return Err(self.error(tag, problem));
        }

        let mut props = Vec::new();
        let mut missing = Vec::new();
        for declared in &component.props {
            let name = &declared.name;
            let default = match &declared.default {
                Some(default) => Some(self.default_value(name, default, component, inside)?),
                None => None,
            };
            let bound = tag.attribute(&format!(":{name}"));
            let (expr, ty) = match (bound, tag.attribute(name)) {
                (Some(_), Some(_)) => {
                    let message = format!("`{name}` and `:{name}` are the same prop; keep one");
                    return Err(self.error(tag, message));
                }
                (Some(value), None) => {
                    let parsed = self.parser(tag.offset, value)?.whole();
                    parsed.map_err(|why| self.error(tag, format!(":{name}=\"{value}\": {why}")))?
                }
                (None, Some(text)) => {
                    // The default shows what kind of value the component expects.
                    if let Some((_, ty)) = &default
                        && *ty != Type::Str
                    {
                        let message = format!(
                            "`{name}` is {}, and `{name}=\"{text}\"` gives it text; write \
                             `:{name}=\"...\"` to give it a value",
                            describe(ty)
                        );
                        return Err(self.error(tag, message));
                    }
                    self.module
                        .exprs
                        .push(Expr::Literal(Literal::String(text.to_string())));
                    let last = self.module.exprs.len() as u32 - 1;
                    (cindra_ir::ExprIdx(last), Type::Str)
                }
                (None, None) => match default {
                    Some(default) => default,
                    None => {
                        missing.push(format!("`{name}`"));
                        continue;
                    }
                },
            };
            props.push(Prop {
                name: name.clone(),
                expr,
                ty,
            });
        }
        if !missing.is_empty() {
            let message = format!("<{}> needs {}", tag.name, missing.join(" and "));
            return Err(self.error(tag, message));
        }
        Ok((props, for_root))
    }

    /// What a prop is when the tag does not give it.
    fn default_value(
        &mut self,
        name: &str,
        value: &str,
        component: &Component,
        inside: &Scope<'a>,
    ) -> Result<(cindra_ir::ExprIdx, Type), CompileError> {
        let exprs = &mut self.module.exprs;
        Parser::new(value, self.table, &inside.names, exprs)
            .and_then(|mut parser| parser.whole())
            .map_err(|why| {
                let message = format!(
                    "{name}=\"{value}\": {why}. A default is a value such as `0`, `false` or \
                     `'text'`"
                );
                inside.error(component.props_offset, message)
            })
    }

    /// Sorts what is inside `tag` into the component's slots.
    fn slots(
        &self,
        tag: &'a Element,
        component: &Component,
    ) -> Result<HashMap<&'a str, Slot<'a>>, CompileError> {
        if !tag.text.is_empty() {
            let message = format!(
                "<{}> has both text and elements; put the text in a <span>",
                tag.name
            );
            return Err(self.error(tag, message));
        }
        let mut slots: HashMap<&str, Slot<'a>> = HashMap::new();
        for child in &tag.children {
            let name = child.attribute("slot").unwrap_or("");
            if !component.slots.iter().any(|slot| slot == name) {
                let message = if name.is_empty() {
                    format!("<{}> has no <slot>, so it cannot hold this", tag.name)
                } else {
                    let hint = closest(name, &component.slots)
                        .filter(|other| !other.is_empty())
                        .map(|other| format!("; did you mean `{other}`?"))
                        .unwrap_or_default();
                    format!("<{}> has no slot `{name}`{hint}", tag.name)
                };
                return Err(self.error(child, message));
            }
            let slot = slots.entry(name).or_insert_with(|| Slot {
                elements: Vec::new(),
                scope: self.scope.clone(),
            });
            slot.elements.push(child);
        }
        Ok(slots)
    }

    /// Writes what the component was given in place of a `<slot>`, or else what is
    /// inside the `<slot>`. It has no node of its own.
    fn slot(
        &mut self,
        element: &'a Element,
        parent: Option<NodeIdx>,
        path: &str,
        inherited: Inherited,
    ) -> Result<(), CompileError> {
        if self.scope.within.is_none() {
            return Err(self.error(element, "a <slot> belongs in a component"));
        }
        if !element.text.is_empty() {
            let message = "<slot> has both text and elements; put the text in a <span>";
            return Err(self.error(element, message));
        }
        let slots = Rc::clone(&self.scope.slots);
        let given = slots.get(element.attribute("name").unwrap_or(""));
        let (elements, scope) = match given {
            Some(slot) => (slot.elements.clone(), slot.scope.clone()),
            None => (element.children.iter().collect(), self.scope.clone()),
        };
        self.in_scope(scope, |emitter| {
            for (position, child) in elements.into_iter().enumerate() {
                let path = format!("{path}/{position}");
                emitter.element(child, parent, &path, inherited, &[])?;
            }
            Ok(())
        })
    }

    /// Writes one of HTML's own elements. `path` says where it is, such as `/0/2`,
    /// and gives its key when it has no `id`.
    fn plain(
        &mut self,
        element: &'a Element,
        parent: Option<NodeIdx>,
        path: &str,
        mut inherited: Inherited,
        extras: &[Extra<'a>],
    ) -> Result<(), CompileError> {
        let is_input = element.name == "input";
        let is_checkbox = is_input && element.attribute("type") == Some("checkbox");
        let is_canvas = element.name == "canvas";
        if !is_input && !is_canvas && !ELEMENTS.contains(&element.name.as_str()) {
            let has_file = self
                .library
                .is_some_and(|library| library.has_file(&element.name));
            let hint = if has_file {
                "; the name of a component needs a `-`, such as `my-card`"
            } else {
                ""
            };
            let message = format!("unsupported element <{}>{hint}", element.name);
            return Err(self.error(element, message));
        }
        self.check_attributes(element, extras)?;
        // The outermost tag decides, as with classes.
        let id = extras
            .iter()
            .rev()
            .find_map(|extra| {
                let found = extra.attributes.iter().find(|(name, _)| *name == "id");
                found.map(|&(_, id)| (id, &extra.scope, extra.tag))
            })
            .or_else(|| Some((element.attribute("id")?, &self.scope, element)));
        if is_canvas {
            self.check_canvas(element, id.map_or("", |(id, ..)| id))?;
        }

        let mut classes = Classes::default();
        for class in element.attribute("class").unwrap_or("").split_whitespace() {
            classes::apply(class, &mut classes, self.sheet())
                .map_err(|why| self.error(element, why))?;
        }
        for extra in extras {
            let lists = extra.attributes.iter().filter(|(name, _)| *name == "class");
            for class in lists.flat_map(|(_, list)| list.split_whitespace()) {
                classes::apply(class, &mut classes, &self.sheets[extra.scope.file.owner])
                    .map_err(|why| extra.scope.error(extra.tag.offset, why))?;
            }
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

        let key = match id {
            Some((id, scope, on)) => {
                if !self.ids.insert(id.to_string()) {
                    let hint = if scope.within.is_some() {
                        "; a component with an `id` inside can be used only once"
                    } else {
                        ""
                    };
                    let message = format!("the id `{id}` is used twice{hint}");
                    return Err(scope.error(on.offset, message));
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
        for (name, value) in &element.attributes {
            self.directive(element, (name, value), element.offset, here, shows_text)?;
        }
        for extra in extras {
            self.in_scope(extra.scope.clone(), |emitter| {
                extra.attributes.iter().try_for_each(|&attribute| {
                    emitter.directive(element, attribute, extra.tag.offset, here, shows_text)
                })
            })?;
        }
        for (position, child) in element.children.iter().enumerate() {
            let path = format!("{path}/{position}");
            self.element(child, Some(here), &path, inherited, &[])?;
        }
        self.module.nodes[here.0 as usize].end = NodeIdx(self.module.nodes.len() as u32);
        Ok(())
    }

    /// What a `<canvas>` needs. The app finds its canvas by `id`, so there must be
    /// one, and it must stand for a single place on screen.
    fn check_canvas(&self, element: &Element, id: &str) -> Result<(), CompileError> {
        let problem = if element
            .attribute("gpu")
            .is_some_and(|value| !value.is_empty())
        {
            "`gpu` takes no value"
        } else if id.is_empty() {
            "a <canvas> needs an `id`, which is how the app finds it"
        } else if !element.children.is_empty() || !element.text.is_empty() {
            "a <canvas> must be empty; the app draws what is in it"
        } else if self.loop_variables != 0 {
            // Only `x-for` brings in loop variables.
            "a <canvas> cannot be inside an `x-for`"
        } else {
            return Ok(());
        };
        Err(self.error(element, problem))
    }

    /// Checks the attributes on `element`, and those that component tags add to it.
    fn check_attributes(
        &self,
        element: &Element,
        extras: &[Extra<'a>],
    ) -> Result<(), CompileError> {
        for (name, value) in &element.attributes {
            check_attribute(element, name, value).map_err(|why| self.error(element, why))?;
        }
        let mut events: Vec<&str> = element.attributes.iter().map(|(n, _)| n.as_str()).collect();
        events.retain(|name| name.starts_with('@'));
        for extra in extras {
            for &(name, value) in &extra.attributes {
                let fail = |why: String| extra.scope.error(extra.tag.offset, why);
                check_attribute(element, name, value).map_err(fail)?;
                if events.contains(&name) {
                    let message = format!("the component's root already has `{name}`");
                    return Err(fail(message));
                }
                if name.starts_with('@') {
                    events.push(name);
                }
            }
        }
        Ok(())
    }

    /// A parser for the value of an attribute at byte `offset`, writing into the
    /// module.
    fn parser(&mut self, offset: usize, value: &str) -> Result<Parser<'_>, CompileError> {
        Parser::new(value, self.table, &self.scope.names, &mut self.module.exprs)
            .map_err(|why| self.scope.error(offset, why))
    }

    /// The binding or event that one attribute asks for. `offset` is where the tag
    /// it is written on begins, which is not `element` if a component's tag has it.
    fn directive(
        &mut self,
        element: &Element,
        (name, value): (&str, &str),
        offset: usize,
        node: NodeIdx,
        shows_text: bool,
    ) -> Result<(), CompileError> {
        // Every error from here names the attribute it came from.
        let scope = self.scope.clone();
        let fail = |why: String| scope.error(offset, format!("{name}=\"{value}\": {why}"));
        match name {
            "x-text" => {
                let (expr, ty) = self.parser(offset, value)?.whole().map_err(fail)?;
                if matches!(ty, Type::List(_) | Type::Struct(_)) {
                    return Err(fail(format!("{} cannot be shown as text", describe(&ty))));
                }
                self.bind(node, Target::Text, expr);
            }
            "x-show" => {
                let expr = self
                    .parser(offset, value)?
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
                    .parser(offset, value)?
                    .whole_of(&ty, "`x-model`")
                    .map_err(fail)?;
                if !matches!(self.module.exprs[expr.0 as usize], Expr::Path { .. }) {
                    return Err(fail("`x-model` needs a field to write to".into()));
                }
                self.bind(node, Target::Model, expr);
            }
            ":class" => {
                let entries = self.parser(offset, value)?.class_map().map_err(fail)?;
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
                let call = self.parser(offset, value)?.call().map_err(fail)?;
                self.on(node, event, call)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Makes `call` when `happened`. The event of a component stands for what its
    /// tag does with it, which may be to send an event of the component around it.
    fn on(&mut self, node: NodeIdx, happened: Event, call: Call) -> Result<(), CompileError> {
        let (event, value) = match call {
            Call::Action(action, arguments) => {
                self.module.events.push(EventBinding {
                    node,
                    event: happened,
                    action: Action::Call(ActionIdx(action as u32), arguments),
                });
                return Ok(());
            }
            Call::Event(event, value) => (event, value),
        };
        let handlers = Rc::clone(&self.scope.handlers);
        let Some(handler) = handlers.get(event.as_str()) else {
            return Ok(());
        };
        let mut scope = handler.scope.clone();
        scope.names.event = Some(value);
        self.in_scope(scope, |emitter| {
            let (name, value) = handler.attribute;
            let call = emitter.parser(handler.offset, value)?.call();
            let call = call.map_err(|why| {
                let message = format!("{name}=\"{value}\": {why}");
                emitter.scope.error(handler.offset, message)
            })?;
            emitter.on(node, happened, call)
        })
    }

    /// The class names that the markup being walked can use.
    fn sheet(&self) -> &'a Sheet {
        &self.sheets[self.scope.file.owner]
    }

    fn bind(&mut self, node: NodeIdx, target: Target, expr: cindra_ir::ExprIdx) {
        self.module.bindings.push(Binding { node, target, expr });
    }

    /// The style a `:class` entry lays over the element's own while it is on.
    fn patch(&mut self, list: &str, shows_text: bool) -> Result<StyleIdx, String> {
        let mut classes = Classes::default();
        for class in list.split_whitespace() {
            classes::apply(class, &mut classes, self.sheet())?;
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
        element: &'a Element,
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
            if !matches!(name.as_str(), "x-if" | "x-for" | ":key" | "slot") {
                return Err(self.error(element, format!("`{name}` cannot go on a <template>")));
            }
        }

        let outer = (self.loop_variables, self.scope.names.locals.len());
        let content = match (element.attribute("x-if"), element.attribute("x-for")) {
            (Some(condition), None) => {
                let cond = self
                    .parser(element.offset, condition)?
                    .whole_of(&Type::Bool, "`x-if`")
                    .map_err(|why| self.error(element, format!("x-if: {why}")))?;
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
            self.element(child, Some(here), &path, inherited, &[])?;
        }
        self.module.nodes[here.0 as usize].end = NodeIdx(self.module.nodes.len() as u32);
        self.loop_variables = outer.0;
        self.scope.names.locals.truncate(outer.1);
        Ok(())
    }

    /// `item in list` or `(item, i) in list`, with `:key`. Leaves the loop
    /// variables in force for the template's contents.
    fn for_clause(&mut self, element: &Element, clause: &str) -> Result<Content, CompileError> {
        let scope = self.scope.clone();
        let fail = |why: String| scope.error(element.offset, why);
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
        if self.loop_variables + 2 > MAX_LOCALS {
            return Err(fail("too many nested loops".into()));
        }

        let (list, ty) = self
            .parser(element.offset, list)?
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

        let item_local = self.loop_variable(item, *item_type);
        let position = Type::Int {
            signed: false,
            bits: 64,
        };
        let index = index.map(|name| self.loop_variable(name, position));

        let (key, key_type) = self
            .parser(element.offset, key)?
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

    /// Brings a loop variable into force. It is numbered after every other one there
    /// is here, including those that this scope cannot see.
    fn loop_variable(&mut self, name: &str, ty: Type) -> LocalIdx {
        let index = LocalIdx(self.loop_variables as u32);
        self.loop_variables += 1;
        self.scope.names.locals.push(Local {
            name: name.to_string(),
            index,
            ty,
        });
        index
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

/// Whether `name="value"` can go on `element`, or what to write instead.
fn check_attribute(element: &Element, name: &str, value: &str) -> Result<(), String> {
    let problem = match name {
        "x-text" if element.name == "canvas" => "`x-text` cannot go on a <canvas>".to_string(),
        "class" | "id" | "x-text" | "x-show" | "x-stick" | ":class" | "@click" | "slot" => {
            return Ok(());
        }
        "gpu" if element.name == "canvas" => return Ok(()),
        "x-model" if element.name == "input" => return Ok(()),
        "x-model" => "`x-model` goes on an <input>".to_string(),
        "@keydown.enter"
            if element.name == "input" && element.attribute("type") != Some("checkbox") =>
        {
            return Ok(());
        }
        "@keydown.enter" => "`@keydown.enter` goes on a text <input>".to_string(),
        n if n.starts_with("@keydown") => {
            format!("`{n}` is not supported yet; the only key is `@keydown.enter`")
        }
        "x-if" | "x-for" | ":key" => format!("`{name}` goes on a <template>"),
        n if n.starts_with("x-model.") || n.starts_with("@click.") => {
            format!("modifiers are not supported yet: `{n}`")
        }
        "type" if element.name == "button" && value == "button" => return Ok(()),
        "type" if element.name == "input" && (value == "text" || value == "checkbox") => {
            return Ok(());
        }
        "type" => format!("`type=\"{value}\"` is not supported"),
        "style" => "inline styles are not supported; use classes".to_string(),
        n if n.starts_with("x-") || n.starts_with(':') || n.starts_with('@') => {
            format!("`{n}` is not supported yet")
        }
        n => format!("unsupported attribute `{n}`"),
    };
    Err(problem)
}
