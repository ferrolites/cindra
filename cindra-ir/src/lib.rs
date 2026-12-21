//! Flat IR types shared by the compiler and the runtime. Apps use the `cindra`
//! crate instead.
//!
//! [`tree`], [`schema`] and [`logic`] hold the types. [`io`] encodes and validates
//! them.

pub mod index;
pub mod io;
pub mod logic;
pub mod schema;
pub mod tree;

pub use index::*;
pub use io::*;
pub use logic::*;
pub use schema::*;
pub use tree::*;
