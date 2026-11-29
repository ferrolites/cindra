//! A description of the app's state, as data. The compiler checks markup against
//! it, and the runtime uses it to check that a module matches the app.

use serde::{Deserialize, Serialize};

use crate::index::{EnumIdx, StructIdx};

/// The kind of value a field or parameter holds. Covers only what markup can
/// work with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Type {
    /// `bool`.
    Bool,
    /// Any integer type.
    Int {
        /// True for `i32` and friends, false for `u32` and friends.
        signed: bool,
        /// Width of the type, such as 32.
        bits: u8,
    },
    /// A floating-point number.
    Float,
    /// Text.
    Str,
    /// A value that may be absent.
    Option(Box<Type>),
    /// A list of one type.
    List(Box<Type>),
    /// A struct, described in [`FieldTable::structs`].
    Struct(StructIdx),
    /// An enum. Nothing describes enums yet.
    Enum(EnumIdx),
}

/// One struct in the app's state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructDef {
    /// Rust name of the struct.
    pub name: String,
    /// In declaration order; modules refer to fields by position.
    pub fields: Vec<FieldDef>,
}

/// One field that markup can read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDef {
    /// Name as written in markup.
    pub name: String,
    /// What the field holds.
    pub ty: Type,
}

/// One method that markup can call from an event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionDef {
    /// Name as written in markup.
    pub name: String,
    /// Argument types in order, not counting `self`.
    pub params: Vec<Type>,
}

/// Everything about the app's state that markup can refer to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldTable {
    /// Entry 0 is the root, the app struct itself.
    pub structs: Vec<StructDef>,
    /// Modules refer to actions by position.
    pub actions: Vec<ActionDef>,
}
