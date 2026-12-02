//! A tiny app and its compiled module, written by hand.
//!
//! This stands in as a example for what `#[derive(UiState)]` and the HTML compiler will
//! produce, so the runtime can be run and tested before either exists. It is a
//! counter with a button that adds one, a button that opens a panel, a label
//! showing the count, and the panel itself.
//!
//! This will probably get removed in near future.

use cindra_ir::*;

use crate::state::{StateError, StateStep, UiState, Value};

/// The `id` of the root box.
pub const ROOT: &str = "root";
/// The `id` of the "add one" button.
pub const ADD_BUTTON: &str = "add";
/// The `id` of the button that opens the panel.
pub const OPEN_BUTTON: &str = "open";
/// The `id` of the panel, shown while `open` is true.
pub const PANEL: &str = "panel";
/// The `id` of the label that shows the count.
pub const LABEL: &str = "label";
/// The `id` of the `x-if` that holds the note, on while the panel is open.
pub const WHEN_OPEN: &str = "when-open";
/// The `id` of the note: a second copy of the count that exists only while the
/// panel is open.
pub const NOTE: &str = "note";

/// Colours the module gives the add button, to check against painted pixels.
pub const ADD_BASE: [u8; 3] = [0x25, 0x63, 0xeb];
/// The add button while the pointer is over it.
pub const ADD_HOVER: [u8; 3] = [0x3b, 0x82, 0xf6];
/// The add button once the panel is open, from the `:class` patch.
pub const ADD_OPEN: [u8; 3] = [0x16, 0xa3, 0x4a];

/// The app's data.
#[derive(Default)]
pub struct Counter {
    /// Field 0.
    pub count: i64,
    /// Field 1.
    pub open: bool,
    changed: Vec<FieldIdx>,
}

impl Counter {
    fn touch(&mut self, field: u32) {
        let field = FieldIdx(field);
        if !self.changed.contains(&field) {
            self.changed.push(field);
        }
    }
}

impl UiState for Counter {
    fn table() -> FieldTable {
        FieldTable {
            structs: vec![StructDef {
                name: "Counter".into(),
                fields: vec![
                    FieldDef {
                        name: "count".into(),
                        ty: Type::Int {
                            signed: true,
                            bits: 64,
                        },
                    },
                    FieldDef {
                        name: "open".into(),
                        ty: Type::Bool,
                    },
                ],
            }],
            actions: vec![
                ActionDef {
                    name: "add".into(),
                    params: vec![],
                },
                ActionDef {
                    name: "toggle_panel".into(),
                    params: vec![],
                },
            ],
        }
    }

    fn read(&self, field: FieldIdx, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        match (field.0, steps) {
            (0, []) => Ok(Value::Int(i128::from(self.count))),
            (1, []) => Ok(Value::Bool(self.open)),
            _ => Err(StateError::NoSuchField),
        }
    }

    fn call(&mut self, action: ActionIdx, args: &[Value<'static>]) -> Result<(), StateError> {
        if !args.is_empty() {
            return Err(StateError::BadArguments);
        }
        match action.0 {
            0 => {
                self.count += 1;
                self.touch(0);
            }
            1 => {
                self.open = !self.open;
                self.touch(1);
            }
            _ => return Err(StateError::NoSuchAction),
        }
        Ok(())
    }

    fn take_changed(&mut self) -> Vec<FieldIdx> {
        std::mem::take(&mut self.changed)
    }
}

fn element(id: &str, end: u32, style: u32, text: Option<u32>) -> IrNode {
    IrNode {
        key: NodeKey::from_id(id),
        parent: Some(NodeIdx(0)),
        end: NodeIdx(end),
        content: Content::Element {
            kind: NodeKind::Box,
            text: text.map(StrIdx),
        },
        style: StyleIdx(style),
    }
}

/// The module: a column with the add button, the open button, the panel and the
/// label, in that order. The buttons carry fixed text and the label shows the
/// count.
///
/// Positions: nodes 0 to 6 are the root, add, open, panel, label, the `x-if` and
/// the note inside it. Expression 0 reads `open` and expression 1 reads `count`.
pub fn module() -> IrModule {
    let read = |field| Expr::Path {
        root: Root::Field(FieldIdx(field)),
        steps: vec![],
    };
    let button = |width, background: [u8; 3], hover: [u8; 3]| Style {
        base: vec![
            Decl::Width(Length::Px(width)),
            Decl::Height(Length::Px(40.0)),
            Decl::FlexShrink(0.0),
            Decl::Padding(Side::Left, 14.0),
            Decl::Padding(Side::Top, 10.0),
            Decl::Background(Color(background)),
            Decl::Radius(8.0),
        ],
        variants: vec![(State::Hover, vec![Decl::Background(Color(hover))])],
    };

    IrModule {
        schema: Counter::table().schema_hash(),
        strings: vec!["Add one".into(), "Toggle panel".into()],
        nodes: vec![
            IrNode {
                key: NodeKey::from_id(ROOT),
                parent: None,
                end: NodeIdx(7),
                content: Content::Element {
                    kind: NodeKind::Box,
                    text: None,
                },
                style: StyleIdx(0),
            },
            element(ADD_BUTTON, 2, 1, Some(0)),
            element(OPEN_BUTTON, 3, 2, Some(1)),
            element(PANEL, 4, 3, None),
            element(LABEL, 5, 4, None),
            IrNode {
                key: NodeKey::from_id(WHEN_OPEN),
                parent: Some(NodeIdx(0)),
                end: NodeIdx(7),
                content: Content::If { cond: ExprIdx(0) },
                style: StyleIdx(0),
            },
            IrNode {
                key: NodeKey::from_id(NOTE),
                parent: Some(NodeIdx(5)),
                end: NodeIdx(7),
                content: Content::Element {
                    kind: NodeKind::Box,
                    text: None,
                },
                style: StyleIdx(6),
            },
        ],
        styles: vec![
            // 0: the root
            Style {
                base: vec![
                    Decl::FlexDirection(FlexDirection::Column),
                    // Children keep their own width instead of stretching.
                    Decl::AlignItems(Align::Start),
                    Decl::Padding(Side::Top, 20.0),
                    Decl::Padding(Side::Left, 20.0),
                    Decl::Gap(10.0),
                    Decl::Background(Color([0x0b, 0x0f, 0x14])),
                ],
                variants: vec![],
            },
            // 1: the add button
            button(120.0, ADD_BASE, ADD_HOVER),
            // 2: the open button
            button(120.0, [0xdc, 0x26, 0x26], [0xef, 0x44, 0x44]),
            // 3: the panel
            Style {
                base: vec![
                    Decl::Width(Length::Px(300.0)),
                    Decl::Height(Length::Px(100.0)),
                    Decl::FlexShrink(0.0),
                    Decl::Background(Color([0x16, 0x20, 0x2e])),
                ],
                variants: vec![],
            },
            // 4: the label, sized by its text
            Style {
                base: vec![Decl::FontSize(28.0), Decl::FlexShrink(0.0)],
                variants: vec![],
            },
            // 5: the add button's `:class` patch while the panel is open
            Style {
                base: vec![Decl::Background(Color(ADD_OPEN))],
                variants: vec![],
            },
            // 6: the note
            Style {
                base: vec![Decl::FontSize(20.0), Decl::FlexShrink(0.0)],
                variants: vec![],
            },
        ],
        exprs: vec![read(1), read(0)],
        bindings: vec![
            Binding {
                node: NodeIdx(3),
                target: Target::Show,
                expr: ExprIdx(0),
            },
            Binding {
                node: NodeIdx(4),
                target: Target::Text,
                expr: ExprIdx(1),
            },
            Binding {
                node: NodeIdx(1),
                target: Target::Class(StyleIdx(5)),
                expr: ExprIdx(0),
            },
            Binding {
                node: NodeIdx(6),
                target: Target::Text,
                expr: ExprIdx(1),
            },
        ],
        events: vec![
            EventBinding {
                node: NodeIdx(1),
                event: Event::Click,
                action: Action::Call(ActionIdx(0), vec![]),
            },
            EventBinding {
                node: NodeIdx(2),
                event: Event::Click,
                action: Action::Call(ActionIdx(1), vec![]),
            },
        ],
    }
}
