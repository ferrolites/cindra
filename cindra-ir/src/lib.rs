//! Flat IR types shared by the compiler and the runtime.
//!
//! [`tree`], [`schema`] and [`logic`] hold the types. Encoding and validation come
//! later.

pub mod index;
pub mod logic;
pub mod schema;
pub mod tree;

pub use index::*;
pub use logic::*;
pub use schema::*;
pub use tree::*;
