//! What is on screen: the module, its nodes and their styles.

pub mod module;
pub mod node;
pub mod style;

pub use module::IrModule;
pub use node::{Content, IrNode, NodeKey, NodeKind};
pub use style::{
    Align, Color, Decl, Display, Distribute, FlexDirection, Length, Side, State, Style,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExprIdx, LocalIdx, NodeIdx, SchemaHash, StyleIdx};

    fn node(key: u64, parent: Option<u32>, end: u32, content: Content) -> IrNode {
        IrNode {
            key: NodeKey(key),
            parent: parent.map(NodeIdx),
            end: NodeIdx(end),
            content,
            style: StyleIdx(0),
        }
    }

    #[test]
    fn module_with_templates_survives_postcard() {
        let element = Content::Element {
            kind: NodeKind::Box,
            text: None,
        };
        let each = Content::For {
            list: ExprIdx(0),
            key: ExprIdx(1),
            item: LocalIdx(0),
            index: None,
        };
        let module = IrModule {
            schema: SchemaHash(7),
            strings: vec!["hi".into()],
            nodes: vec![
                node(1, None, 4, element.clone()),
                node(2, Some(0), 4, Content::If { cond: ExprIdx(2) }),
                node(3, Some(1), 4, each),
                node(4, Some(2), 4, element),
            ],
            styles: vec![Style {
                base: vec![Decl::Width(Length::Percent(100.0))],
                variants: vec![(State::Hover, vec![Decl::Background(Color([1, 2, 3]))])],
            }],
            exprs: Vec::new(),
            bindings: Vec::new(),
            events: Vec::new(),
        };
        let bytes = postcard::to_allocvec(&module).expect("encode");
        let back: IrModule = postcard::from_bytes(&bytes).expect("decode");
        assert_eq!(back, module);
    }
}
