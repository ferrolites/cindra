//! A list app and its compiled module, written by hand.
//!
//! The counter has no lists, so this is the fixture for `x-for`: a column with an
//! "Add person" button and one row for each person. A row shows the person's
//! number and name, a remove button, and a star while the person is selected.
//! It stands in for what the derive and the HTML compiler will produce, and it is
//! also what the stress test runs at large sizes.
//! This will probably get removed in near future...

use cindra_ir::*;

use crate::state::{StateError, StateStep, UiState, Value};

/// The `id` of the "Add person" button.
pub const ADD: &str = "add";
/// The `id` of the `x-for`.
pub const PEOPLE: &str = "people";
/// The `id` of a row.
pub const ROW: &str = "row";
/// The `id` of the label with the person's name.
pub const NAME: &str = "name";
/// The `id` of the label with the row's number.
pub const NUMBER: &str = "number";
/// The `id` of a row's remove button.
pub const REMOVE: &str = "remove";
/// The `id` of the `x-if` holding the star.
pub const WHEN_SELECTED: &str = "when-selected";
/// The `id` of the star, shown on the selected row only.
pub const STAR: &str = "star";

/// The `id` of the scroll container that [`scrolling_module`] puts the rows in.
pub const LIST: &str = "list";

/// The row's background when it is not selected.
pub const ROW_BASE: [u8; 3] = [0x16, 0x20, 0x2e];
/// The row's background while selected.
pub const ROW_SELECTED: [u8; 3] = [0x1e, 0x3a, 0x5f];

/// One entry in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// What tells people apart. Field 0.
    pub id: u64,
    /// Field 1.
    pub name: String,
}

/// The app's data.
#[derive(Default)]
pub struct Roster {
    /// Field 0.
    pub people: Vec<Person>,
    /// The id of the selected person, or 0 for nobody. Field 1.
    pub selected: u64,
    next_id: u64,
    changed: Vec<FieldIdx>,
}

impl Roster {
    /// An app with `count` people, with ids 1 to `count`.
    pub fn with_people(count: u64) -> Self {
        let people = (1..=count)
            .map(|id| Person {
                id,
                name: format!("Person {id}"),
            })
            .collect();
        Self {
            people,
            selected: 0,
            next_id: count + 1,
            changed: Vec::new(),
        }
    }

    fn touch(&mut self, field: u32) {
        let field = FieldIdx(field);
        if !self.changed.contains(&field) {
            self.changed.push(field);
        }
    }

    /// Adds one person at the end. Action 0.
    pub fn add(&mut self) {
        let id = self.next_id;
        self.next_id += 1;
        self.people.push(Person {
            id,
            name: format!("Person {id}"),
        });
        self.touch(0);
    }

    /// Selects a person. Action 1.
    pub fn select(&mut self, id: u64) {
        self.selected = id;
        self.touch(1);
    }

    /// Removes a person. Action 2.
    pub fn remove(&mut self, id: u64) {
        self.people.retain(|person| person.id != id);
        self.touch(0);
    }

    /// Changes one person's id, as an app might by mistake. Not an action.
    pub fn set_id(&mut self, row: usize, id: u64) {
        self.people[row].id = id;
        self.touch(0);
    }

    /// Turns the list around. Action 3.
    pub fn reverse(&mut self) {
        self.people.reverse();
        self.touch(0);
    }
}

fn unsigned() -> Type {
    Type::Int {
        signed: false,
        bits: 64,
    }
}

impl UiState for Roster {
    fn table() -> FieldTable {
        let field = |name: &str, ty| FieldDef {
            name: name.into(),
            ty,
        };
        let action = |name: &str, params| ActionDef {
            name: name.into(),
            params,
        };
        FieldTable {
            structs: vec![
                StructDef {
                    name: "Roster".into(),
                    fields: vec![
                        field("people", Type::List(Box::new(Type::Struct(StructIdx(1))))),
                        field("selected", unsigned()),
                    ],
                },
                StructDef {
                    name: "Person".into(),
                    fields: vec![field("id", unsigned()), field("name", Type::Str)],
                },
            ],
            actions: vec![
                action("add", vec![]),
                action("select", vec![unsigned()]),
                action("remove", vec![unsigned()]),
                action("reverse", vec![]),
            ],
        }
    }

    fn read(&self, field: FieldIdx, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        match (field.0, steps) {
            (0, [StateStep::Index(row), StateStep::Field(member)]) => {
                let person = self.people.get(*row).ok_or(StateError::OutOfRange)?;
                match member.0 {
                    0 => Ok(Value::Int(i128::from(person.id))),
                    1 => Ok(Value::Str(person.name.as_str().into())),
                    _ => Err(StateError::NoSuchField),
                }
            }
            (1, []) => Ok(Value::Int(i128::from(self.selected))),
            _ => Err(StateError::NoSuchField),
        }
    }

    fn len(&self, field: FieldIdx, steps: &[StateStep]) -> Result<usize, StateError> {
        match (field.0, steps) {
            (0, []) => Ok(self.people.len()),
            _ => Err(StateError::NoSuchField),
        }
    }

    fn call(&mut self, action: ActionIdx, args: &[Value<'static>]) -> Result<(), StateError> {
        let id = || match args {
            [Value::Int(id)] => u64::try_from(*id).map_err(|_| StateError::BadArguments),
            _ => Err(StateError::BadArguments),
        };
        match action.0 {
            0 => self.add(),
            1 => self.select(id()?),
            2 => self.remove(id()?),
            3 => self.reverse(),
            _ => return Err(StateError::NoSuchAction),
        }
        Ok(())
    }

    fn take_changed(&mut self) -> Vec<FieldIdx> {
        std::mem::take(&mut self.changed)
    }
}

/// A node that is a child of `parent`, ending at `end`.
fn node(id: &str, parent: u32, end: u32, content: Content, style: u32) -> IrNode {
    IrNode {
        key: NodeKey::from_id(id),
        parent: Some(NodeIdx(parent)),
        end: NodeIdx(end),
        content,
        style: StyleIdx(style),
    }
}

fn element(text: Option<u32>) -> Content {
    Content::Element {
        kind: NodeKind::Box,
        text: text.map(StrIdx),
    }
}

/// The module.
///
/// Positions: 0 root, 1 add button, 2 the `x-for`, 3 a row, 4 name, 5 number,
/// 6 remove button, 7 the `x-if` for the star, 8 the star.
///
/// Expressions: 0 `person.id`, 1 `person.name`, 2 `people`, 3 `selected`,
/// 4 `selected == person.id`, 5 the row number, 6 the literal 1, 7 number + 1.
pub fn module() -> IrModule {
    let local = |local, steps| Expr::Path {
        root: Root::Local(LocalIdx(local)),
        steps,
    };
    let field = |field| Expr::Path {
        root: Root::Field(FieldIdx(field)),
        steps: vec![],
    };
    let sized = |width, height, decls: Vec<Decl>| {
        let mut base = vec![
            Decl::Width(Length::Px(width)),
            Decl::Height(Length::Px(height)),
            Decl::FlexShrink(0.0),
        ];
        base.extend(decls);
        Style {
            base,
            variants: vec![],
        }
    };

    IrModule {
        schema: Roster::table().schema_hash(),
        strings: vec!["Add person".into(), "x".into(), "*".into()],
        nodes: vec![
            IrNode {
                key: NodeKey::from_id("root"),
                parent: None,
                end: NodeIdx(9),
                content: element(None),
                style: StyleIdx(0),
            },
            node(ADD, 0, 2, element(Some(0)), 1),
            node(
                PEOPLE,
                0,
                9,
                Content::For {
                    list: ExprIdx(2),
                    key: ExprIdx(0),
                    item: LocalIdx(0),
                    index: Some(LocalIdx(1)),
                },
                0,
            ),
            node(ROW, 2, 9, element(None), 2),
            node(NAME, 3, 5, element(None), 3),
            node(NUMBER, 3, 6, element(None), 4),
            node(REMOVE, 3, 7, element(Some(1)), 5),
            node(WHEN_SELECTED, 3, 9, Content::If { cond: ExprIdx(4) }, 0),
            node(STAR, 7, 9, element(Some(2)), 4),
        ],
        styles: vec![
            // 0: the root, a column
            Style {
                base: vec![
                    Decl::FlexDirection(FlexDirection::Column),
                    Decl::AlignItems(Align::Start),
                    Decl::Padding(Side::Top, 10.0),
                    Decl::Padding(Side::Left, 10.0),
                    Decl::Gap(4.0),
                    Decl::Background(Color([0x0b, 0x0f, 0x14])),
                ],
                variants: vec![],
            },
            // 1: the add button
            sized(
                140.0,
                32.0,
                vec![
                    Decl::Padding(Side::Left, 10.0),
                    Decl::Padding(Side::Top, 6.0),
                    Decl::Background(Color([0x25, 0x63, 0xeb])),
                    Decl::Radius(6.0),
                ],
            ),
            // 2: a row
            sized(
                400.0,
                28.0,
                vec![
                    Decl::Padding(Side::Left, 8.0),
                    Decl::Padding(Side::Top, 5.0),
                    Decl::Gap(8.0),
                    Decl::Background(Color(ROW_BASE)),
                ],
            ),
            // 3: the name
            sized(160.0, 18.0, vec![]),
            // 4: the number and the star
            sized(30.0, 18.0, vec![]),
            // 5: the remove button
            sized(
                24.0,
                18.0,
                vec![
                    Decl::Padding(Side::Left, 7.0),
                    Decl::Background(Color([0xdc, 0x26, 0x26])),
                ],
            ),
            // 6: a row while selected
            Style {
                base: vec![Decl::Background(Color(ROW_SELECTED))],
                variants: vec![],
            },
        ],
        exprs: vec![
            local(0, vec![Step::Member(FieldIdx(0))]),
            local(0, vec![Step::Member(FieldIdx(1))]),
            field(0),
            field(1),
            Expr::Binary(BinOp::Eq, ExprIdx(3), ExprIdx(0)),
            local(1, vec![]),
            Expr::Literal(Literal::Num(1)),
            Expr::Binary(BinOp::Plus, ExprIdx(5), ExprIdx(6)),
        ],
        bindings: vec![
            Binding {
                node: NodeIdx(3),
                target: Target::Class(StyleIdx(6)),
                expr: ExprIdx(4),
            },
            Binding {
                node: NodeIdx(4),
                target: Target::Text,
                expr: ExprIdx(1),
            },
            Binding {
                node: NodeIdx(5),
                target: Target::Text,
                expr: ExprIdx(7),
            },
        ],
        events: vec![
            EventBinding {
                node: NodeIdx(1),
                event: Event::Click,
                action: Action::Call(ActionIdx(0), vec![]),
            },
            EventBinding {
                node: NodeIdx(3),
                event: Event::Click,
                action: Action::Call(ActionIdx(1), vec![ExprIdx(0)]),
            },
            EventBinding {
                node: NodeIdx(6),
                event: Event::Click,
                action: Action::Call(ActionIdx(2), vec![ExprIdx(0)]),
            },
        ],
    }
}

/// [`module()`] with the rows inside a scroll container `viewport` pixels tall, so
/// only the rows near the top and bottom of what is showing exist.
///
/// The container is node 2, and everything that was at 2 or later moves down one.
pub fn scrolling_module(viewport: f32) -> IrModule {
    let mut module = module();
    let shift = |at: NodeIdx| if at.0 >= 2 { NodeIdx(at.0 + 1) } else { at };

    for node in &mut module.nodes {
        // An end of 2 is the end of the add button, which stays before the list.
        if node.end.0 > 2 {
            node.end = NodeIdx(node.end.0 + 1);
        }
        node.parent = node.parent.map(shift);
    }
    for binding in &mut module.bindings {
        binding.node = shift(binding.node);
    }
    for event in &mut module.events {
        event.node = shift(event.node);
    }

    // The `x-for` was a child of the root and now sits inside the container.
    module.nodes[2].parent = Some(NodeIdx(2));
    let style = StyleIdx(module.styles.len() as u32);
    module.nodes.insert(
        2,
        IrNode {
            key: NodeKey::from_id(LIST),
            parent: Some(NodeIdx(0)),
            end: NodeIdx(10),
            content: Content::Element {
                kind: NodeKind::Scroll,
                text: None,
            },
            style,
        },
    );
    module.styles.push(Style {
        base: vec![
            Decl::FlexDirection(FlexDirection::Column),
            Decl::Width(Length::Px(420.0)),
            Decl::Height(Length::Px(viewport)),
            Decl::FlexShrink(0.0),
            Decl::Gap(4.0),
            Decl::Background(Color([0x10, 0x16, 0x1e])),
        ],
        variants: vec![],
    });
    module
}
