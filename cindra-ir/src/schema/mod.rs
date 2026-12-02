//! The shape of the app state, and the fingerprint of that shape.

mod hash;
mod table;

pub use hash::SchemaHash;
pub(crate) use hash::fnv1a;
pub use table::*;
