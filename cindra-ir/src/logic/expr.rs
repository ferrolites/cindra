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
    /// A value typed directly into markup.
    Literal(Literal),
    /// A value read from the app's state or a loop variable.
    Path {
        /// Where to start.
        root: Root,
        /// The moves to make from there, in order.
        steps: Vec<Step>,
    },
    /// `!value`.
    Not(ExprIdx),
    /// An operator between two values: left, then right.
    Binary(BinOp, ExprIdx, ExprIdx),
}

/// A constant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Literal {
    /// `true` or `false`.
    Bool(bool),
    /// Quoted text.
    String(String),
    /// A whole number.
    Num(i64),
}

/// Where a path starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Root {
    /// A field of the app struct, such as `users`.
    Field(FieldIdx),
    /// A loop variable, such as `user` inside `x-for="user in users"`.
    Local(LocalIdx),
}

/// One move further along a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// `.name`: a field of the struct reached so far.
    Member(FieldIdx),
    /// `[i]`: an item of the list reached so far. The expression gives the
    /// position.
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
