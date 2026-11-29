//! The top-level compiled UI.

use serde::{Deserialize, Serialize};

use super::node::IrNode;
use super::style::Style;
use crate::logic::{Binding, EventBinding, Expr};
use crate::schema::SchemaHash;

/// A compiled UI: flat tables whose entries refer to each other by index.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IrModule {
    /// Hash of the field table this module was compiled against.
    pub schema: SchemaHash,
    pub strings: Vec<String>,
    /// Parents before children; entry 0 is the root.
    pub nodes: Vec<IrNode>,
    pub styles: Vec<Style>,
    /// Children before parents.
    pub exprs: Vec<Expr>,
    pub bindings: Vec<Binding>,
    pub events: Vec<EventBinding>,
}
