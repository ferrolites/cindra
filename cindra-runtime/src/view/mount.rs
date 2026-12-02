//! Creating tree nodes from a module's nodes.
//!
//! The module lists its nodes parents first, so by the time a node is added its
//! parent already exists. Nothing here looks at the app's state: the tree comes
//! out with every node's own style and none of its bindings applied.

use std::collections::HashMap;

use cindra_ir::{Content, FieldIdx, IrModule, NodeIdx, NodeKey, Target};

use super::eval::fields_read;
use super::{MountError, style};
use crate::ui::{NodeId, NodeSpec, UiTree};

/// A module and the live tree built from it, with the links between them.
pub(super) struct Live {
    pub module: IrModule,
    pub tree: UiTree,
    /// The tree node for each module node, by position.
    pub ids: Vec<NodeId>,
    pub by_key: HashMap<NodeKey, NodeIdx>,
    /// For each node, the bindings that switch a `:class` on it.
    pub class_bindings: Vec<Vec<usize>>,
    /// For each binding, the top-level fields its expression reads.
    pub reads: Vec<Vec<FieldIdx>>,
    /// For each binding, whether its class is currently on.
    pub class_on: Vec<bool>,
}

/// Builds the tree for an already validated module.
pub(super) fn mount(module: IrModule, size: (u32, u32)) -> Result<Live, MountError> {
    let mut interactive = vec![false; module.nodes.len()];
    for event in &module.events {
        interactive[event.node.0 as usize] = true;
    }

    let mut text_bound = vec![false; module.nodes.len()];
    for binding in &module.bindings {
        if let Target::Text = binding.target {
            text_bound[binding.node.0 as usize] = true;
        }
    }

    let mut tree: Option<UiTree> = None;
    let mut ids: Vec<NodeId> = Vec::with_capacity(module.nodes.len());
    let mut by_key = HashMap::new();

    for (position, node) in module.nodes.iter().enumerate() {
        let (kind, text) = match node.content {
            Content::Element { kind, text } => (kind, text),
            Content::If { .. } => return Err(MountError::Unsupported("x-if")),
            Content::For { .. } => return Err(MountError::Unsupported("x-for")),
        };
        let resolved = style::resolve(&[&module.styles[node.style.0 as usize]]);
        let is_leaf = node.end.0 as usize == position + 1;
        let shows_text = text.is_some() || text_bound[position];
        if shows_text && !is_leaf {
            return Err(MountError::Unsupported("text on a node with children"));
        }
        let spec = NodeSpec {
            key: node.key,
            kind,
            style: resolved.layout,
            paint: resolved.paint,
            interactive: interactive[position],
            payload: position as u32,
            // A node whose text comes from a binding starts with empty text, so it
            // already has its style when the binding gives it something to show.
            text: text
                .map(|string| module.strings[string.0 as usize].clone())
                .or_else(|| text_bound[position].then(String::new)),
            text_style: resolved.text,
        };

        let id = match (&mut tree, node.parent) {
            (Some(tree), Some(parent)) => tree.add(ids[parent.0 as usize], spec),
            _ => {
                // The root: the first node, which validation showed has no parent.
                let created = UiTree::new(spec, size);
                let root = created.root();
                tree = Some(created);
                root
            }
        };
        ids.push(id);
        by_key.insert(node.key, NodeIdx(position as u32));
    }

    let mut class_bindings = vec![Vec::new(); module.nodes.len()];
    let mut reads = Vec::with_capacity(module.bindings.len());
    for (position, binding) in module.bindings.iter().enumerate() {
        if let Target::Class(_) = binding.target {
            class_bindings[binding.node.0 as usize].push(position);
        }
        let mut fields = Vec::new();
        fields_read(&module.exprs, binding.expr, &mut fields);
        reads.push(fields);
    }

    Ok(Live {
        tree: tree.expect("a validated module has a root"),
        ids,
        by_key,
        class_bindings,
        class_on: vec![false; module.bindings.len()],
        reads,
        module,
    })
}
