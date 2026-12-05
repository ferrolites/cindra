//! The right-click menu of a text input.
//!
//! The runtime draws it itself, as ordinary tree nodes on top of everything: a
//! panel placed at the pointer with one row per command. It needs no native menu
//! library, and it can be tested without a window like anything else.
//!
//! Copy, cut and paste need the operating system's clipboard, which the view
//! cannot reach. It asks for them with a [`ClipboardRequest`](super::ClipboardRequest)
//! in its [`Update`](super::Update).

use cindra_ir::{NodeKey, NodeKind};
use taffy::style_helpers::{auto, length};

use crate::ui::{NodeId, NodeSpec, PaintStyle, TextStyle, UiTree};

const WIDTH: f32 = 150.0;
const ROW: f32 = 26.0;
const EDGE: f32 = 4.0;

/// The key of the menu's panel, which no module node uses.
const MENU_ID: &str = "cindra-menu";

/// What a row of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Undo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

const COMMANDS: [(Command, &str); 5] = [
    (Command::Undo, "Undo"),
    (Command::Cut, "Cut"),
    (Command::Copy, "Copy"),
    (Command::Paste, "Paste"),
    (Command::SelectAll, "Select all"),
];

/// An open menu.
pub(super) struct Menu {
    panel: NodeId,
    rows: Vec<(NodeId, Command)>,
}

impl Menu {
    /// Puts a menu at (x, y), moved as needed to stay inside the window.
    pub fn open(tree: &mut UiTree, x: i32, y: i32) -> Menu {
        let (window_width, window_height) = tree.size();
        let height = ROW * COMMANDS.len() as f32 + EDGE * 2.0;
        let left = (x as f32).min(window_width as f32 - WIDTH).max(0.0);
        let top = (y as f32).min(window_height as f32 - height).max(0.0);

        let panel = tree.add(
            tree.root(),
            NodeSpec {
                key: NodeKey::from_id(MENU_ID),
                kind: NodeKind::Box,
                style: taffy::Style {
                    position: taffy::Position::Absolute,
                    inset: taffy::Rect {
                        left: length(left),
                        top: length(top),
                        right: auto(),
                        bottom: auto(),
                    },
                    size: taffy::Size {
                        width: length(WIDTH),
                        height: length(height),
                    },
                    flex_direction: taffy::FlexDirection::Column,
                    padding: taffy::Rect {
                        left: length(EDGE),
                        right: length(EDGE),
                        top: length(EDGE),
                        bottom: length(EDGE),
                    },
                    ..taffy::Style::default()
                },
                paint: PaintStyle::flat([0x27, 0x30, 0x3d], 8.0),
                // Takes the pointer, so nothing under the menu can be clicked.
                interactive: true,
                ..NodeSpec::default()
            },
        );

        let rows = COMMANDS
            .iter()
            .map(|&(command, label)| {
                let mut paint = PaintStyle::flat([0x27, 0x30, 0x3d], 4.0);
                paint.hover = [0x1d, 0x4e, 0x89];
                paint.active = paint.hover;
                let row = tree.add(
                    panel,
                    NodeSpec {
                        style: taffy::Style {
                            size: taffy::Size {
                                width: auto(),
                                height: length(ROW),
                            },
                            padding: taffy::Rect {
                                left: length(10.0),
                                right: length(0.0),
                                top: length(4.0),
                                bottom: length(0.0),
                            },
                            flex_shrink: 0.0,
                            ..taffy::Style::default()
                        },
                        paint,
                        interactive: true,
                        text: Some(label.to_string()),
                        text_style: TextStyle {
                            size: 14.0,
                            ..TextStyle::default()
                        },
                        ..NodeSpec::default()
                    },
                );
                (row, command)
            })
            .collect();

        Menu { panel, rows }
    }

    /// The box the rows sit in.
    pub fn panel(&self) -> NodeId {
        self.panel
    }

    /// Whether `id` is part of the menu.
    pub fn contains(&self, id: NodeId) -> bool {
        id == self.panel || self.rows.iter().any(|&(row, _)| row == id)
    }

    /// The command of the row `id`, if it is one.
    pub fn command(&self, id: NodeId) -> Option<Command> {
        self.rows
            .iter()
            .find(|&&(row, _)| row == id)
            .map(|&(_, command)| command)
    }

    /// Takes the menu's nodes out of the tree.
    pub fn close(self, tree: &mut UiTree) {
        for (row, _) in self.rows {
            tree.remove(row);
        }
        tree.remove(self.panel);
    }
}
