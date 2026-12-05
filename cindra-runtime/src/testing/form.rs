//! A form and its compiled module, written by hand: the fixture for `x-model`.
//!
//! A text input bound to `name`, a label echoing it, and one input for each tag,
//! so that writing from inside an `x-for` is covered too.

use cindra_ir::*;

use crate::state::{StateError, StateStep, UiState, Value};

/// The `id` of the input bound to `name`.
pub const NAME: &str = "name";
/// The `id` of the label that shows `name`.
pub const ECHO: &str = "echo";
/// The `id` of each tag's input.
pub const TAG: &str = "tag";

/// The app's data.
#[derive(Default)]
pub struct Form {
    /// Field 0.
    pub name: String,
    /// Field 1.
    pub tags: Vec<String>,
    changed: Vec<FieldIdx>,
}

impl Form {
    /// A form with these tags and no name.
    pub fn with_tags(tags: &[&str]) -> Self {
        Self {
            tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
            ..Self::default()
        }
    }

    /// Changes the name from the app's side.
    pub fn rename(&mut self, name: &str) {
        self.name = name.to_string();
        self.changed.push(FieldIdx(0));
    }
}

impl UiState for Form {
    fn table() -> FieldTable {
        let field = |name: &str, ty| FieldDef {
            name: name.into(),
            ty,
        };
        FieldTable {
            structs: vec![StructDef {
                name: "Form".into(),
                fields: vec![
                    field("name", Type::Str),
                    field("tags", Type::List(Box::new(Type::Str))),
                ],
            }],
            actions: vec![],
        }
    }

    fn read(&self, field: FieldIdx, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        match (field.0, steps) {
            (0, []) => Ok(Value::Str(self.name.as_str().into())),
            (1, [StateStep::Index(at)]) => self
                .tags
                .get(*at)
                .map(|tag| Value::Str(tag.as_str().into()))
                .ok_or(StateError::OutOfRange),
            _ => Err(StateError::NoSuchField),
        }
    }

    fn len(&self, field: FieldIdx, steps: &[StateStep]) -> Result<usize, StateError> {
        match (field.0, steps) {
            (1, []) => Ok(self.tags.len()),
            _ => Err(StateError::NoSuchField),
        }
    }

    fn set(
        &mut self,
        field: FieldIdx,
        steps: &[StateStep],
        value: Value<'static>,
    ) -> Result<(), StateError> {
        let Value::Str(text) = value else {
            return Err(StateError::BadArguments);
        };
        let place = match (field.0, steps) {
            (0, []) => &mut self.name,
            (1, [StateStep::Index(at)]) => self.tags.get_mut(*at).ok_or(StateError::OutOfRange)?,
            _ => return Err(StateError::NoSuchField),
        };
        *place = text.into_owned();
        self.changed.push(field);
        Ok(())
    }

    fn call(&mut self, _: ActionIdx, _: &[Value<'static>]) -> Result<(), StateError> {
        Err(StateError::NoSuchAction)
    }

    fn take_changed(&mut self) -> Vec<FieldIdx> {
        std::mem::take(&mut self.changed)
    }
}

fn node(id: &str, parent: u32, end: u32, content: Content, style: u32) -> IrNode {
    IrNode {
        key: NodeKey::from_id(id),
        parent: Some(NodeIdx(parent)),
        end: NodeIdx(end),
        content,
        style: StyleIdx(style),
    }
}

fn element(kind: NodeKind) -> Content {
    Content::Element { kind, text: None }
}

/// The module.
///
/// Positions: 0 root, 1 name input, 2 echo, 3 the `x-for`, 4 a tag input.
pub fn module() -> IrModule {
    let path = |root| Expr::Path {
        root,
        steps: vec![],
    };
    IrModule {
        schema: Form::table().schema_hash(),
        strings: vec![],
        nodes: vec![
            IrNode {
                key: NodeKey::from_id("root"),
                parent: None,
                end: NodeIdx(5),
                content: element(NodeKind::Box),
                style: StyleIdx(0),
            },
            node(NAME, 0, 2, element(NodeKind::TextInput), 1),
            node(ECHO, 0, 3, element(NodeKind::Box), 2),
            node(
                "tags",
                0,
                5,
                Content::For {
                    list: ExprIdx(1),
                    key: ExprIdx(2),
                    item: LocalIdx(0),
                    index: Some(LocalIdx(1)),
                },
                0,
            ),
            node(TAG, 3, 5, element(NodeKind::TextInput), 1),
        ],
        styles: vec![
            // 0: the root, a column
            Style {
                base: vec![
                    Decl::FlexDirection(FlexDirection::Column),
                    Decl::AlignItems(Align::Start),
                    Decl::Padding(Side::Top, 16.0),
                    Decl::Padding(Side::Left, 16.0),
                    Decl::Gap(8.0),
                    Decl::Background(Color([0x0b, 0x0f, 0x14])),
                ],
                variants: vec![],
            },
            // 1: an input
            Style {
                base: vec![
                    Decl::Width(Length::Px(240.0)),
                    Decl::Height(Length::Px(32.0)),
                    Decl::FlexShrink(0.0),
                    Decl::Padding(Side::Left, 8.0),
                    Decl::Padding(Side::Right, 8.0),
                    Decl::Padding(Side::Top, 6.0),
                    Decl::Background(Color([0x1f, 0x29, 0x37])),
                    Decl::Radius(6.0),
                ],
                variants: vec![],
            },
            // 2: the echo
            Style {
                base: vec![Decl::FontSize(20.0), Decl::FlexShrink(0.0)],
                variants: vec![],
            },
        ],
        exprs: vec![
            path(Root::Field(FieldIdx(0))),
            path(Root::Field(FieldIdx(1))),
            path(Root::Local(LocalIdx(1))),
            path(Root::Local(LocalIdx(0))),
        ],
        bindings: vec![
            Binding {
                node: NodeIdx(1),
                target: Target::Model,
                expr: ExprIdx(0),
            },
            Binding {
                node: NodeIdx(2),
                target: Target::Text,
                expr: ExprIdx(0),
            },
            Binding {
                node: NodeIdx(4),
                target: Target::Model,
                expr: ExprIdx(3),
            },
        ],
        events: vec![],
    }
}
