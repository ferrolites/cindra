//! A fingerprint of a [`FieldTable`].
//!
//! A module refers to fields and actions by position, so it is only safe to load
//! against a table with the same names, types and order. Comparing one number
//! checks all three.
//!
//! A FNV1A Hasher is hand-rolled cause rust std's hasher might change between rust versions that would break existing cindra IR tables between rust versions.
//! and also FNV1A is really simple to implement.

use serde::{Deserialize, Serialize};

use super::table::FieldTable;

/// Fingerprint of a [`FieldTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SchemaHash(pub u64);

impl FieldTable {
    /// A number that changes when the table's names, types or order change.
    pub fn schema_hash(&self) -> SchemaHash {
        let bytes = postcard::to_allocvec(self).expect("a table always encodes");
        SchemaHash(fnv1a(&bytes))
    }
}

/// 64-bit FNV-1a. Both constants come from the FNV standard.
pub(crate) const fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{ActionDef, FieldDef, StructDef, Type};

    fn field(name: &str, ty: Type) -> FieldDef {
        FieldDef {
            name: name.into(),
            ty,
        }
    }

    fn table(fields: Vec<FieldDef>) -> FieldTable {
        FieldTable {
            structs: vec![StructDef {
                name: "App".into(),
                fields,
            }],
            actions: vec![ActionDef {
                name: "select".into(),
                params: vec![Type::Int {
                    signed: false,
                    bits: 32,
                }],
            }],
        }
    }

    fn hash_of(fields: Vec<FieldDef>) -> SchemaHash {
        table(fields).schema_hash()
    }

    #[test]
    fn matches_published_fnv1a_value() {
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    /// If this fails, every compiled module stops loading. Change the expected
    /// value only on purpose.
    #[test]
    fn value_is_stable() {
        let hash = hash_of(vec![field("open", Type::Bool)]);
        assert_eq!(hash, SchemaHash(919_933_569_346_294_026));
    }

    #[test]
    fn names_types_and_order_all_count() {
        let base = hash_of(vec![field("a", Type::Bool), field("b", Type::Str)]);
        let renamed = hash_of(vec![field("a", Type::Bool), field("c", Type::Str)]);
        let retyped = hash_of(vec![field("a", Type::Bool), field("b", Type::Float)]);
        let reordered = hash_of(vec![field("b", Type::Str), field("a", Type::Bool)]);

        assert_ne!(base, renamed);
        assert_ne!(base, retyped);
        assert_ne!(base, reordered);
    }

    #[test]
    fn wrapped_types_differ() {
        let inner = Box::new(Type::Bool);
        let option = hash_of(vec![field("a", Type::Option(inner.clone()))]);
        let list = hash_of(vec![field("a", Type::List(inner))]);
        assert_ne!(option, list);
    }
}
