//! Turning an [`IrModule`] into bytes and back.
//!
//! The layout is a 4-byte magic, a 2-byte little-endian version, then the module
//! in `postcard` form. `postcard` does not describe its own contents, so the
//! header is what lets an old or unrelated file be refused instead of misread.
//!
//! Decoding checks the format only. It does not check that the module's indices
//! make sense.

use std::fmt;

use crate::IrModule;

/// Marks a file as Cindra IR.
const MAGIC: [u8; 4] = *b"CNDR";

/// Bump this whenever a change to the IR types changes the bytes.
const VERSION: u16 = 0;

/// Why some bytes could not be decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The bytes do not start with the magic, or are too short to have a header.
    NotIr,
    /// Written by a different format version; the value is the one found.
    Version(u16),
    /// The header is fine but the module is cut short or damaged.
    Corrupt,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotIr => write!(f, "not a Cindra IR file"),
            Self::Version(found) => {
                write!(f, "IR version {found}, but this build reads {VERSION}")
            }
            Self::Corrupt => write!(f, "the IR data is damaged or incomplete"),
        }
    }
}

impl std::error::Error for DecodeError {}

impl IrModule {
    /// The module as bytes, header included.
    pub fn encode(&self) -> Vec<u8> {
        let body = postcard::to_allocvec(self).expect("a module always encodes");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&body);
        bytes
    }

    /// Reads what [`IrModule::encode`] wrote. Never panics on bad input.
    pub fn decode(bytes: &[u8]) -> Result<IrModule, DecodeError> {
        let Some(rest) = bytes.strip_prefix(&MAGIC) else {
            return Err(DecodeError::NotIr);
        };
        let Some((version, body)) = rest.split_first_chunk::<2>() else {
            return Err(DecodeError::NotIr);
        };
        let version = u16::from_le_bytes(*version);
        if version != VERSION {
            return Err(DecodeError::Version(version));
        }

        match postcard::take_from_bytes(body) {
            // Leftover bytes mean this is not what `encode` wrote.
            Ok((module, [])) => Ok(module),
            _ => Err(DecodeError::Corrupt),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    /// One of each kind of logic entry. The indices are not meant to be valid.
    fn module() -> IrModule {
        IrModule {
            schema: SchemaHash(7),
            strings: vec!["hello".into()],
            nodes: vec![IrNode {
                key: NodeKey(1),
                parent: None,
                end: NodeIdx(1),
                content: Content::Element {
                    kind: NodeKind::Box,
                    text: Some(StrIdx(0)),
                },
                style: StyleIdx(0),
            }],
            styles: vec![Style::default()],
            exprs: vec![
                Expr::Literal(Literal::Num(0)),
                Expr::Path {
                    root: Root::Field(FieldIdx(2)),
                    steps: vec![Step::Index(ExprIdx(0)), Step::Member(FieldIdx(0))],
                },
                Expr::Binary(BinOp::Eq, ExprIdx(0), ExprIdx(1)),
                Expr::Not(ExprIdx(2)),
            ],
            bindings: vec![Binding {
                node: NodeIdx(0),
                target: Target::Class(StyleIdx(0)),
                expr: ExprIdx(3),
            }],
            events: vec![EventBinding {
                node: NodeIdx(0),
                event: Event::Click,
                action: Action::Call(ActionIdx(0), vec![ExprIdx(1)]),
            }],
        }
    }

    #[test]
    fn round_trip() {
        let module = module();
        assert_eq!(IrModule::decode(&module.encode()), Ok(module));
    }

    #[test]
    fn refuses_other_files() {
        for bytes in [&b""[..], b"CND", b"<html></html>", b"CNDR\0"] {
            assert_eq!(IrModule::decode(bytes), Err(DecodeError::NotIr));
        }
    }

    #[test]
    fn refuses_other_versions() {
        let mut bytes = module().encode();
        bytes[4] = 9;
        assert_eq!(IrModule::decode(&bytes), Err(DecodeError::Version(9)));
    }

    #[test]
    fn refuses_every_truncation_and_trailing_bytes() {
        let mut bytes = module().encode();
        for length in 6..bytes.len() {
            let result = IrModule::decode(&bytes[..length]);
            assert_eq!(result, Err(DecodeError::Corrupt), "length {length}");
        }
        bytes.push(0);
        assert_eq!(IrModule::decode(&bytes), Err(DecodeError::Corrupt));
    }
}
