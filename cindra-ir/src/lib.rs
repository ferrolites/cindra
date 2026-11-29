//! Flat IR types shared by the compiler and the runtime.
//!
//! [`tree`] and [`schema`] exist so far. Logic, encoding and validation come
//! later.

pub mod index;
pub mod logic;
pub mod schema;
pub mod tree;

pub use index::*;
pub use logic::{Binding, EventBinding, Expr};
pub use schema::*;
pub use tree::*;
