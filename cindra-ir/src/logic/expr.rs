//! Expressions written in markup, such as `!open` or `users[i].name`.
//!
//! An expression holds no value. It is a set of directions for finding one while
//! the app runs. All of a module's expressions live in one list and refer to each
//! other by position, with children before their parents.

use serde::{Deserialize, Serialize};

use crate::{ExprIdx, FieldIdx, LocalIdx};

/// One entry in `IrModule::exprs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Expr {
    Literal(Literal),
    Path { root: Root, steps: Vec<Step> },
    Not(ExprIdx),
    Binary(BinOp, ExprIdx, ExprIdx),
}

/// A constant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Literal {
    Bool(bool),
    String(String),
    Num(i64),
}

/// Where a path starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Root {
    Field(FieldIdx),
    Local(LocalIdx),
}

/// One move further along a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Member(FieldIdx),
    Index(ExprIdx),
}

/// The operators the markup grammar allows between two values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinOp {
    And,
    Or,
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Plus,
}
