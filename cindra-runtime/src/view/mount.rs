//! Creating and removing tree nodes for a module.
//!
//! The module is a template. A node in it can appear on screen no times (inside
//! an `x-if` that is false), once, or many times (inside an `x-for`). Each
//! appearance is an **occurrence**, [`Occ`], and the live structure is a tree of
//! them that mirrors the module's nesting:
//!
//! | Module node | Occurrence | Has a tree node |
//! | --- | --- | --- |
//! | element | one per place it appears | yes |
//! | `x-if` | one per place it appears | no, holds its contents while true |
//! | `x-for` | one per place it appears | no, holds one row per list item |
//! | (a row of an `x-for`) | one per item | no, holds the row's contents |
//!
//! Only elements become [`UiTree`] nodes; the rest are bookkeeping, so an `x-if`
//! or `x-for` leaves no trace in the tree except the nodes it holds. Where a new
//! element goes among its tree siblings comes from [`Occ::elems`], the number of
//! tree nodes an occurrence contributes to the node above it.
//!
//! This file creates and removes occurrences. `bindings` decides when.

use std::collections::HashMap;

use cindra_ir::{Content, FieldIdx, IrModule, LocalIdx, NodeIdx, NodeKey, NodeKind, Target};
use taffy::style_helpers::length;

use super::eval::{Local, Scope, fields_read};
use super::{MountError, Update, style};
use crate::state::{StateStep, UiState};
use crate::ui::{NodeId, NodeSpec, UiTree};

/// What an occurrence is, beyond the module node it came from.
pub(super) enum Kind {
    /// An element: it owns a tree node.
    Element,
    /// An `x-if`: whether its contents are mounted now.
    If { on: bool },
    /// An `x-for`: where its list lives in the app's data, once known.
    For {
        list: Option<(FieldIdx, Vec<StateStep>)>,
        /// Set when the `x-for` sits directly in a scroll container, so that only
        /// the rows near the viewport exist.
        virt: Option<Virt>,
    },
    /// An empty box that stands in for the rows of a virtual `x-for` that are not
    /// mounted, so the container's contents stay as long as the whole list.
    Spacer,
    /// One row of an `x-for`. Its parent is that `x-for`.
    Row {
        /// Position in the list.
        index: usize,
        /// What tells this row from the others.
        key: super::eval::Key,
    },
}

/// Which rows of a virtual `x-for` exist, and what is known about their size.
#[derive(Clone, Debug, Default)]
pub(super) struct Virt {
    /// The first row that is mounted.
    pub first: usize,
    /// One past the last row that is mounted. 0 until the first sync.
    pub last: usize,
    /// How far apart rows start: a row's height plus the gap. 0 until measured.
    pub pitch: f32,
    /// The gap the container puts between rows.
    pub gap: f32,
    /// The spacers above the first mounted row and below the last.
    pub top: Option<usize>,
    pub bottom: Option<usize>,
}

/// One appearance of a module node.
pub(super) struct Occ {
    /// The module node it came from.
    pub node: usize,
    /// The occurrence of the module node's parent that holds this one.
    pub parent: Option<usize>,
    pub kind: Kind,
    /// The tree node, for an element.
    pub tree: Option<NodeId>,
    /// What this holds, in document order.
    pub children: Vec<usize>,
    /// For anything but an element: how many tree nodes it holds directly under
    /// the same tree parent, counting through other `x-if`s and `x-for`s.
    pub elems: u32,
    /// For each `:class` binding on the node, whether it is on here.
    pub class_on: Vec<bool>,
    /// The update it was created in, so that update does not run its bindings
    /// twice.
    pub born: u64,
    /// Its position in `Live::by_node`.
    slot: usize,
}

/// A module and the live tree built from it, with the links between them.
pub(super) struct Live {
    pub module: IrModule,
    pub tree: UiTree,
    occs: Vec<Option<Occ>>,
    free: Vec<usize>,
    /// The live occurrences of each module node.
    pub by_node: Vec<Vec<usize>>,
    pub by_key: HashMap<NodeKey, NodeIdx>,
    /// For each node, every binding on it.
    pub node_bindings: Vec<Vec<usize>>,
    /// For each node, its `:class` bindings. A node's occurrences keep one flag
    /// for each, in this order.
    pub class_bindings: Vec<Vec<usize>>,
    /// For each binding, the top-level fields that make it run again.
    pub reads: Vec<Vec<FieldIdx>>,
    /// For each `x-if` and `x-for`, the fields that make it run again.
    pub tmpl_reads: Vec<Vec<FieldIdx>>,
    interactive: Vec<bool>,
    text_bound: Vec<bool>,
    /// Counts updates, to tell what was created in this one.
    pub tick: u64,
}

/// Where the loop variables around an occurrence point, found by walking up from
/// it to the rows that hold it.
pub(super) struct OccScope<'a> {
    live: &'a Live,
    at: Option<usize>,
}

impl Scope for OccScope<'_> {
    fn local(&self, local: LocalIdx) -> Option<Local> {
        let mut current = self.at;
        while let Some(id) = current {
            let occ = self.live.occ(id);
            if let Kind::Row { index, .. } = occ.kind {
                let Content::For {
                    item,
                    index: number,
                    ..
                } = self.live.module.nodes[occ.node].content
                else {
                    return None;
                };
                if local == item {
                    let Kind::For {
                        list: Some((field, steps)),
                        ..
                    } = &self.live.occ(occ.parent?).kind
                    else {
                        return None;
                    };
                    let mut steps = steps.clone();
                    steps.push(StateStep::Index(index));
                    return Some(Local::Item {
                        field: *field,
                        steps,
                    });
                }
                if Some(local) == number {
                    return Some(Local::Index(index));
                }
            }
            current = occ.parent;
        }
        None
    }
}

impl Live {
    /// Checks what this runtime cannot show, then makes the root. Nothing else is
    /// created until [`populate`](Self::populate).
    pub fn new(module: IrModule, size: (u32, u32)) -> Result<Live, MountError> {
        let count = module.nodes.len();
        let mut interactive = vec![false; count];
        for event in &module.events {
            interactive[event.node.0 as usize] = true;
        }
        let mut text_bound = vec![false; count];
        for binding in &module.bindings {
            if let Target::Text | Target::Model = binding.target {
                text_bound[binding.node.0 as usize] = true;
            }
        }

        // Everything that can be refused is refused before any node is made, so a
        // module that fails never leaves a half-built tree.
        for (position, node) in module.nodes.iter().enumerate() {
            match node.content {
                Content::Element { text, .. } => {
                    let is_leaf = node.end.0 as usize == position + 1;
                    if (text.is_some() || text_bound[position]) && !is_leaf {
                        return Err(MountError::Unsupported("text on a node with children"));
                    }
                }
                Content::If { .. } if position == 0 => {
                    return Err(MountError::Unsupported("x-if on the root"));
                }
                Content::For { .. } if position == 0 => {
                    return Err(MountError::Unsupported("x-for on the root"));
                }
                Content::If { .. } | Content::For { .. } => {}
            }
        }

        let by_key = module
            .nodes
            .iter()
            .enumerate()
            .map(|(position, node)| (node.key, NodeIdx(position as u32)))
            .collect();

        let mut node_bindings = vec![Vec::new(); count];
        let mut class_bindings = vec![Vec::new(); count];
        for (position, binding) in module.bindings.iter().enumerate() {
            node_bindings[binding.node.0 as usize].push(position);
            if let Target::Class(_) = binding.target {
                class_bindings[binding.node.0 as usize].push(position);
            }
        }

        // The fields of every `x-for` around a node. A row reads the app through
        // its list, so a change to the list can change anything inside a row.
        let list_fields = |node: usize| {
            let mut fields = Vec::new();
            let mut above = module.nodes[node].parent;
            while let Some(parent) = above {
                let parent = parent.0 as usize;
                if let Content::For { list, .. } = module.nodes[parent].content {
                    fields_read(&module.exprs, list, &mut fields);
                }
                above = module.nodes[parent].parent;
            }
            fields
        };

        let reads = module
            .bindings
            .iter()
            .map(|binding| {
                let mut fields = list_fields(binding.node.0 as usize);
                fields_read(&module.exprs, binding.expr, &mut fields);
                fields
            })
            .collect();

        let tmpl_reads = (0..count)
            .map(|position| {
                let mut fields = list_fields(position);
                match module.nodes[position].content {
                    Content::If { cond } => fields_read(&module.exprs, cond, &mut fields),
                    Content::For { list, key, .. } => {
                        fields_read(&module.exprs, list, &mut fields);
                        fields_read(&module.exprs, key, &mut fields);
                    }
                    Content::Element { .. } => fields.clear(),
                }
                fields
            })
            .collect();

        let mut root_spec = spec(&module, &interactive, &text_bound, 0, false);
        root_spec.payload = 0;
        let tree = UiTree::new(root_spec, size);
        let root = Occ {
            node: 0,
            parent: None,
            kind: Kind::Element,
            tree: Some(tree.root()),
            children: Vec::new(),
            elems: 0,
            class_on: vec![false; class_bindings[0].len()],
            born: 0,
            slot: 0,
        };
        let mut by_node = vec![Vec::new(); count];
        by_node[0].push(0);

        Ok(Live {
            tree,
            occs: vec![Some(root)],
            free: Vec::new(),
            by_node,
            by_key,
            node_bindings,
            class_bindings,
            reads,
            tmpl_reads,
            interactive,
            text_bound,
            tick: 0,
            module,
        })
    }

    /// Creates everything the app's state says is on screen, and runs the
    /// bindings once.
    pub fn populate<S: UiState>(&mut self, state: &S, update: &mut Update) {
        self.run_node_bindings(0, state, update);
        self.mount_children(0, state, update, 0);
    }

    pub fn occ(&self, id: usize) -> &Occ {
        self.occs[id].as_ref().expect("a live occurrence")
    }

    pub fn occ_mut(&mut self, id: usize) -> &mut Occ {
        self.occs[id].as_mut().expect("a live occurrence")
    }

    /// The occurrence `id`, if it is still there and still for module node `node`.
    /// A slot can be reused, so a stored id is checked before it is trusted.
    pub fn alive(&self, id: usize, node: usize) -> bool {
        self.occs
            .get(id)
            .and_then(Option::as_ref)
            .is_some_and(|occ| occ.node == node)
    }

    /// The loop variables in force at an occurrence.
    pub fn scope(&self, at: Option<usize>) -> OccScope<'_> {
        OccScope { live: self, at }
    }

    /// The tree node of the first place a module node appears.
    pub fn first_tree(&self, node: usize) -> Option<NodeId> {
        let id = *self.by_node.get(node)?.first()?;
        self.occ(id).tree
    }

    /// The tree nodes of every place a module node appears, in no set order.
    pub fn trees(&self, node: usize) -> Vec<NodeId> {
        self.by_node[node]
            .iter()
            .filter_map(|&id| self.occ(id).tree)
            .collect()
    }

    /// Creates what is under `parent` in the module, in order, starting at tree
    /// position `base` under the nearest element.
    pub fn mount_children<S: UiState>(
        &mut self,
        parent: usize,
        state: &S,
        update: &mut Update,
        base: usize,
    ) {
        let node = self.occ(parent).node;
        let end = self.module.nodes[node].end.0 as usize;
        let mut at = base;
        let mut child = node + 1;
        while child < end {
            let id = self.mount_node(child, parent, state, update, at);
            at += self.contribution(id);
            child = self.module.nodes[child].end.0 as usize;
        }
    }

    /// Creates one occurrence of a module node under `parent`.
    fn mount_node<S: UiState>(
        &mut self,
        position: usize,
        parent: usize,
        state: &S,
        update: &mut Update,
        base: usize,
    ) -> usize {
        match self.module.nodes[position].content {
            Content::Element { .. } => {
                let id = self.alloc(position, parent, Kind::Element);
                let tree_parent = self.tree_parent(parent);
                let parent_scrolls = self.tree.node(tree_parent).kind == NodeKind::Scroll;
                let mut spec = spec(
                    &self.module,
                    &self.interactive,
                    &self.text_bound,
                    position,
                    parent_scrolls,
                );
                spec.payload = id as u32;
                let node = self.tree.insert(tree_parent, base, spec);
                self.occ_mut(id).tree = Some(node);
                self.bump(Some(parent), 1);
                self.run_node_bindings(id, state, update);
                self.mount_children(id, state, update, 0);
                id
            }
            Content::If { .. } => {
                let id = self.alloc(position, parent, Kind::If { on: false });
                self.sync_if(id, state, update, Some(base));
                id
            }
            Content::For { .. } => {
                // Rows are only made for what is on screen when the list is
                // directly inside a scroll container.
                let tree_parent = self.tree_parent(parent);
                let virt =
                    (self.tree.node(tree_parent).kind == NodeKind::Scroll).then(Virt::default);
                let id = self.alloc(position, parent, Kind::For { list: None, virt });
                self.sync_for(id, state, update, Some(base), true);
                id
            }
        }
    }

    /// Makes a row of an `x-for` and everything in it.
    pub fn mount_row<S: UiState>(
        &mut self,
        parent: usize,
        index: usize,
        key: super::eval::Key,
        state: &S,
        update: &mut Update,
        base: usize,
    ) -> usize {
        let node = self.occ(parent).node;
        // A row is not a place a module node appears, so it is not listed with them.
        let id = self.alloc_with(node, parent, Kind::Row { index, key }, false);
        self.mount_children(id, state, update, base);
        id
    }

    /// Makes a spacer under a virtual `x-for`, at tree position `at`.
    pub fn mount_spacer(&mut self, parent: usize, at: usize) -> usize {
        let node = self.occ(parent).node;
        let id = self.alloc_with(node, parent, Kind::Spacer, false);
        let tree_parent = self.tree_parent(parent);
        let tree_node = self.tree.insert(tree_parent, at, NodeSpec::default());
        self.occ_mut(id).tree = Some(tree_node);
        self.bump(Some(parent), 1);
        id
    }

    /// Gives a spacer the height of the rows it stands for. `top` is whether it
    /// sits above the rows. Its margin takes back the gap on the side facing the
    /// rows, so the rows land where they would with every one mounted.
    pub fn size_spacer(&mut self, spacer: usize, height: f32, gap: f32, top: bool) {
        let Some(node) = self.occ(spacer).tree else {
            return;
        };
        let mut style = taffy::Style {
            size: taffy::Size {
                width: length(0.0),
                height: length(height),
            },
            flex_shrink: 0.0,
            ..taffy::Style::default()
        };
        if top {
            style.margin.bottom = length(-gap);
        } else {
            style.margin.top = length(-gap);
        }
        self.tree.set_style(node, style);
    }

    fn alloc(&mut self, node: usize, parent: usize, kind: Kind) -> usize {
        self.alloc_with(node, parent, kind, true)
    }

    /// `listed` is whether it counts as an appearance of the module node. A
    /// spacer does not.
    fn alloc_with(&mut self, node: usize, parent: usize, kind: Kind, listed: bool) -> usize {
        let slot = if listed {
            self.by_node[node].len()
        } else {
            usize::MAX
        };
        let occ = Occ {
            node,
            parent: Some(parent),
            kind,
            tree: None,
            children: Vec::new(),
            elems: 0,
            class_on: vec![false; self.class_bindings[node].len()],
            born: self.tick,
            slot,
        };
        let id = match self.free.pop() {
            Some(id) => {
                self.occs[id] = Some(occ);
                id
            }
            None => {
                self.occs.push(Some(occ));
                self.occs.len() - 1
            }
        };
        if listed {
            self.by_node[node].push(id);
        }
        self.occ_mut(parent).children.push(id);
        id
    }

    /// The tree node that nodes created under `from` go under.
    pub fn tree_parent(&self, from: usize) -> NodeId {
        let mut current = from;
        loop {
            let occ = self.occ(current);
            if let Some(node) = occ.tree {
                return node;
            }
            current = occ.parent.expect("the root is an element");
        }
    }

    /// How many tree nodes an occurrence adds under its tree parent.
    pub fn contribution(&self, id: usize) -> usize {
        let occ = self.occ(id);
        if occ.tree.is_some() {
            1
        } else {
            occ.elems as usize
        }
    }

    /// Adds `delta` to `elems` of the occurrences from `from` up to the nearest
    /// element, which absorbs it: what is inside an element is not its sibling's
    /// business.
    pub fn bump(&mut self, from: Option<usize>, delta: i64) {
        let mut current = from;
        while let Some(id) = current {
            let occ = self.occ_mut(id);
            if occ.tree.is_some() {
                break;
            }
            occ.elems = (i64::from(occ.elems) + delta) as u32;
            current = occ.parent;
        }
    }

    /// Where an occurrence's first tree node goes: how many tree nodes come before
    /// it under the same tree parent.
    pub fn elems_before(&self, id: usize) -> usize {
        let mut total = 0;
        let mut current = id;
        while let Some(parent) = self.occ(current).parent {
            for &sibling in &self.occ(parent).children {
                if sibling == current {
                    break;
                }
                total += self.contribution(sibling);
            }
            if self.occ(parent).tree.is_some() {
                break;
            }
            current = parent;
        }
        total
    }

    /// Removes an occurrence and everything in it. The caller takes it out of its
    /// parent's `children`.
    pub fn detach(&mut self, id: usize) {
        let delta = self.contribution(id) as i64;
        let parent = self.occ(id).parent;
        self.destroy(id);
        self.bump(parent, -delta);
    }

    /// Frees an occurrence and its tree nodes, children first, because the tree
    /// only removes nodes that have none.
    fn destroy(&mut self, id: usize) {
        let children = std::mem::take(&mut self.occ_mut(id).children);
        for child in children.into_iter().rev() {
            self.destroy(child);
        }
        let occ = self.occs[id].take().expect("a live occurrence");
        self.free.push(id);
        if let Some(node) = occ.tree {
            self.tree.remove(node);
        }
        if occ.slot != usize::MAX {
            let list = &mut self.by_node[occ.node];
            list.swap_remove(occ.slot);
            if let Some(&moved) = list.get(occ.slot) {
                self.occ_mut(moved).slot = occ.slot;
            }
        }
    }
}

/// What the tree needs to create the element at `position`.
fn spec(
    module: &IrModule,
    interactive: &[bool],
    text_bound: &[bool],
    position: usize,
    parent_scrolls: bool,
) -> NodeSpec {
    let node = &module.nodes[position];
    let Content::Element { kind, text } = node.content else {
        unreachable!("only elements become tree nodes");
    };
    let mut resolved = style::resolve(&[&module.styles[node.style.0 as usize]]);
    style::place(kind, parent_scrolls, &mut resolved.layout);
    NodeSpec {
        key: node.key,
        kind,
        style: resolved.layout,
        paint: resolved.paint,
        // An input takes the pointer even with nothing bound to a click.
        interactive: interactive[position] || kind == NodeKind::TextInput,
        payload: 0,
        // A node whose text comes from a binding starts with empty text, so it
        // already has its style when the binding gives it something to show.
        text: text
            .map(|string| module.strings[string.0 as usize].clone())
            .or_else(|| (text_bound[position] || kind == NodeKind::TextInput).then(String::new)),
        text_style: resolved.text,
    }
}
