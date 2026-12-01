//! Index types: how one part of the IR points at another.
//!
//! The IR stores things in lists, so a reference is a position in a list. Each
//! list has its own type, so the compiler stops you from using a style position
//! where a node position is expected.

use serde::{Deserialize, Serialize};

// All index types are a `u32` with the same derives, so this macro writes them.
// `index!(NodeIdx)` becomes `#[derive(..)] pub struct NodeIdx(pub u32);`
macro_rules! index {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub struct $name(pub u32);
    )*};
}

index! {
    /// Position in `IrModule::nodes`.
    NodeIdx,
    /// Position in `IrModule::exprs`.
    ExprIdx,
    /// Position in `IrModule::styles`.
    StyleIdx,
    /// Position in `IrModule::strings`.
    StrIdx,
    /// A loop variable, such as `user` in `x-for="user in users"`.
    LocalIdx,
    /// Position of an enum in the field table.
    EnumIdx,
    /// Position of a struct in the field table.
    StructIdx,
    /// Position of a field within one struct's `fields`.
    FieldIdx,
    /// Position in `FieldTable::actions`.
    ActionIdx,
}
