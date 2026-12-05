//! Keeping the tree in step with the state.
//!
//! A binding names one value on one node and the expression that gives it. When
//! a field changes, only the bindings that read that field run again, on every
//! place the node appears.
//!
//! An `x-if` condition and an `x-for` list work the same way, except that what
//! they set is whether a subtree exists, and which rows it has. They run first,
//! so a subtree about to disappear is not updated and one that appears starts out
//! right.
//!
//! For now every binding is checked against the changed fields on each update.
//! That is fine for a few hundred bindings; an index from field to bindings
//! replaces the scan when it stops being.

use std::collections::{HashMap, HashSet};

use cindra_ir::{Content, FieldIdx, NodeKind, Target};

use super::eval::{EvalError, Key, RowScope, Scope, eval, key_of, list_of};
use super::mount::{Kind, Live, Virt};
use super::{Update, style};
use crate::state::{StateStep, UiState, Value};

impl Live {
    /// Runs every binding on one occurrence of a node.
    pub(super) fn run_node_bindings<S: UiState>(
        &mut self,
        id: usize,
        state: &S,
        update: &mut Update,
    ) {
        let node = self.occ(id).node;
        for index in 0..self.node_bindings[node].len() {
            self.apply(self.node_bindings[node][index], id, state, update);
        }
    }

    /// Runs what depends on the fields in `changed`.
    pub(super) fn react<S: UiState>(
        &mut self,
        state: &S,
        changed: &[FieldIdx],
        update: &mut Update,
    ) {
        if changed.is_empty() {
            return;
        }
        self.tick += 1;
        let tick = self.tick;
        let hit = |reads: &[FieldIdx]| reads.iter().any(|field| changed.contains(field));

        for node in 0..self.module.nodes.len() {
            if !hit(&self.tmpl_reads[node]) {
                continue;
            }
            for id in self.by_node[node].clone() {
                // An earlier step may have removed it, or made it just now.
                if !self.alive(id, node) || self.occ(id).born == tick {
                    continue;
                }
                match self.occ(id).kind {
                    Kind::If { .. } => self.sync_if(id, state, update, None),
                    Kind::For { .. } => self.sync_for(id, state, update, None, true),
                    _ => {}
                }
            }
        }

        for binding in 0..self.module.bindings.len() {
            if !hit(&self.reads[binding]) {
                continue;
            }
            let node = self.module.bindings[binding].node.0 as usize;
            for id in self.by_node[node].clone() {
                if self.alive(id, node) && self.occ(id).born != tick {
                    self.apply(binding, id, state, update);
                }
            }
        }
    }

    /// Works out an `x-if`'s condition and mounts or unmounts its contents to
    /// match. `base` is where the contents go under the tree parent, if the
    /// caller knows it.
    pub(super) fn sync_if<S: UiState>(
        &mut self,
        id: usize,
        state: &S,
        update: &mut Update,
        base: Option<usize>,
    ) {
        let node = self.occ(id).node;
        let Content::If { cond } = self.module.nodes[node].content else {
            return;
        };
        update.work.bindings_run += 1;

        let value = {
            let scope = self.scope(Some(id));
            eval(&self.module.exprs, state, &scope, cond).map(Value::into_owned)
        };
        let on = match value.and_then(|value| as_bool(&value)) {
            Ok(on) => on,
            Err(error) => {
                update.errors.push(error);
                return;
            }
        };

        let Kind::If { on: was } = self.occ(id).kind else {
            return;
        };
        if on == was {
            return;
        }
        self.occ_mut(id).kind = Kind::If { on };

        if on {
            let base = base.unwrap_or_else(|| self.elems_before(id));
            self.mount_children(id, state, update, base);
        } else {
            for child in std::mem::take(&mut self.occ_mut(id).children) {
                self.detach(child);
            }
        }
    }

    /// Makes an `x-for` hold one row for each item the list has now.
    ///
    /// Rows are matched to items by key. A row whose key is still in the list is
    /// kept, so its nodes live on, and only new keys make rows and gone keys
    /// remove them. If the surviving rows changed order, they are all made again,
    /// since the tree cannot move a node yet.
    ///
    /// In a scroll container only the rows in the current window are made (see
    /// [`virtual_sync`](Self::virtual_sync)). `full` says the list itself may have
    /// changed, so every key is worked out and checked; when only the window
    /// moved, just the keys of the rows in it are.
    pub(super) fn sync_for<S: UiState>(
        &mut self,
        id: usize,
        state: &S,
        update: &mut Update,
        base: Option<usize>,
        full: bool,
    ) {
        let node = self.occ(id).node;
        let Content::For {
            list,
            key,
            item,
            index,
        } = self.module.nodes[node].content
        else {
            return;
        };
        update.work.bindings_run += 1;

        let mut virt = match &mut self.occ_mut(id).kind {
            Kind::For { virt, .. } => virt.take(),
            _ => return,
        };

        let planned = {
            let scope = self.scope(Some(id));
            plan_rows(
                &self.module.exprs,
                state,
                &scope,
                (list, key, item, index),
                virt.as_ref(),
                full,
            )
        };
        let Planned {
            field,
            steps,
            len,
            first,
            keys,
        } = match planned {
            Ok(planned) => planned,
            Err(error) => {
                update.errors.push(error);
                if let Kind::For { virt: slot, .. } = &mut self.occ_mut(id).kind {
                    *slot = virt;
                }
                return;
            }
        };
        if let Some(virt) = &mut virt {
            virt.first = first;
            virt.last = first + keys.len();
        }
        // Rows being made read the list through this, so it is set before they are.
        if let Kind::For { list, .. } = &mut self.occ_mut(id).kind {
            *list = Some((field, steps.clone()));
        }

        // Which old row has which key, and where each stood. The spacers stay.
        let old = std::mem::take(&mut self.occ_mut(id).children);
        let mut rows: HashMap<Key, usize> = HashMap::with_capacity(old.len());
        let mut old_rows = Vec::with_capacity(old.len());
        for &row in &old {
            if let Kind::Row { key, .. } = &self.occ(row).kind {
                rows.insert(key.clone(), row);
                old_rows.push(row);
            }
        }

        // Rows that stay must keep their order, or the tree would be out of step.
        let mut last = None;
        let mut in_order = true;
        for key in &keys {
            if let Some(&row) = rows.get(key)
                && let Kind::Row { index, .. } = self.occ(row).kind
            {
                if last.is_some_and(|last| index < last) {
                    in_order = false;
                }
                last = Some(index);
            }
        }

        let wanted: HashSet<&Key> = keys.iter().collect();
        for &row in &old_rows {
            let Kind::Row { key, .. } = &self.occ(row).kind else {
                continue;
            };
            if !in_order || !wanted.contains(key) {
                self.detach(row);
            }
        }
        if !in_order {
            rows.clear();
        }

        let mut at = base.unwrap_or_else(|| self.elems_before(id));
        let mut spacers = virt.as_ref().map(|virt| (virt.top, virt.bottom));
        if let Some((top, _)) = &mut spacers {
            let spacer = match top.take() {
                Some(spacer) => {
                    self.occ_mut(id).children.push(spacer);
                    spacer
                }
                None => self.mount_spacer(id, at),
            };
            *top = Some(spacer);
            at += 1;
        }

        for (offset, key) in keys.into_iter().enumerate() {
            let position = first + offset;
            let row = match rows.remove(&key) {
                Some(row) => {
                    if let Kind::Row { index, .. } = &mut self.occ_mut(row).kind {
                        *index = position;
                    }
                    self.occ_mut(id).children.push(row);
                    row
                }
                None => self.mount_row(id, position, key, state, update, at),
            };
            at += self.contribution(row);
        }

        if let Some((_, bottom)) = &mut spacers {
            let spacer = match bottom.take() {
                Some(spacer) => {
                    self.occ_mut(id).children.push(spacer);
                    spacer
                }
                None => self.mount_spacer(id, at),
            };
            *bottom = Some(spacer);
        }

        if let (Some(virt), Some((Some(top), Some(bottom)))) = (&mut virt, spacers) {
            virt.top = Some(top);
            virt.bottom = Some(bottom);
            let (above, below) = (
                first as f32 * virt.pitch,
                (len - virt.last) as f32 * virt.pitch,
            );
            let gap = virt.gap;
            self.size_spacer(top, above, gap, true);
            self.size_spacer(bottom, below, gap, false);
        }
        self.occ_mut(id).kind = Kind::For {
            list: Some((field, steps)),
            virt,
        };
    }

    /// Moves the window of every virtual `x-for` to what its container now shows,
    /// after a layout has said where things are. Returns whether anything moved,
    /// in which case the tree needs laying out again.
    ///
    /// The rows are assumed to be one height. Their spacing is measured from the
    /// rows that are mounted: it is how far the last one is from the first,
    /// divided by how many steps that is.
    pub(super) fn virtual_sync<S: UiState>(&mut self, state: &S, update: &mut Update) -> bool {
        let mut moved = false;
        for node in 0..self.module.nodes.len() {
            if !matches!(self.module.nodes[node].content, Content::For { .. }) {
                continue;
            }
            for id in self.by_node[node].clone() {
                if self.alive(id, node) {
                    moved |= self.virtual_sync_one(id, state, update);
                }
            }
        }
        moved
    }

    fn virtual_sync_one<S: UiState>(&mut self, id: usize, state: &S, update: &mut Update) -> bool {
        let Kind::For {
            virt: Some(virt),
            list: Some(_),
        } = &self.occ(id).kind
        else {
            return false;
        };
        let virt = virt.clone();
        let (Some(top), Some(_)) = (virt.top, virt.bottom) else {
            return false;
        };

        let container = self.tree_parent(id);
        let (viewport, offset, view_top) = {
            let node = self.tree.node(container);
            (node.abs_rect.height(), node.scroll, node.abs_rect.y0)
        };
        let Some(top_node) = self.occ(top).tree else {
            return false;
        };

        // Measure the rows that are mounted.
        let mut mounted = Vec::new();
        for &child in &self.occ(id).children {
            if matches!(self.occ(child).kind, Kind::Row { .. })
                && let Some(node) = self.first_tree_of(child)
            {
                mounted.push(self.tree.node(node).abs_rect);
            }
        }
        let (Some(first_row), Some(last_row)) = (mounted.first(), mounted.last()) else {
            return false;
        };
        let height = first_row.height() as f32;
        let (pitch, gap) = if mounted.len() > 1 {
            let pitch = (last_row.y0 - first_row.y0) as f32 / (mounted.len() - 1) as f32;
            (pitch, (pitch - height).max(0.0))
        } else {
            (height, 0.0)
        };
        if pitch < 1.0 {
            return false;
        }

        // Where the list starts, in the container's own coordinates.
        let origin = (self.tree.node(top_node).abs_rect.y0 - view_top + offset) as f32;
        let len = {
            let Kind::For {
                list: Some((field, steps)),
                ..
            } = &self.occ(id).kind
            else {
                return false;
            };
            match state.len(*field, steps) {
                Ok(len) => len,
                Err(_) => return false,
            }
        };

        let seen_first = ((offset as f32 - origin) / pitch).floor().max(0.0) as usize;
        let seen_last = (((offset + viewport) as f32 - origin) / pitch)
            .ceil()
            .max(0.0) as usize;
        let want_first = seen_first.saturating_sub(OVERSCAN).min(len);
        let want_last = (seen_last + OVERSCAN).clamp(want_first, len);

        let same = want_first == virt.first
            && want_last == virt.last
            && (pitch - virt.pitch).abs() < 0.01
            && (gap - virt.gap).abs() < 0.01;
        if same {
            return false;
        }
        if let Kind::For {
            virt: Some(stored), ..
        } = &mut self.occ_mut(id).kind
        {
            stored.first = want_first;
            stored.last = want_last;
            stored.pitch = pitch;
            stored.gap = gap;
        }
        self.sync_for(id, state, update, None, false);
        true
    }

    /// The first tree node at or under an occurrence.
    fn first_tree_of(&self, id: usize) -> Option<crate::ui::NodeId> {
        let occ = self.occ(id);
        occ.tree.or_else(|| {
            occ.children
                .iter()
                .find_map(|&child| self.first_tree_of(child))
        })
    }

    /// Works out one binding for one occurrence and applies it to its node.
    fn apply<S: UiState>(&mut self, binding: usize, id: usize, state: &S, update: &mut Update) {
        let bound = self.module.bindings[binding];
        let Some(node) = self.occ(id).tree else {
            return;
        };
        update.work.bindings_run += 1;

        // Owned, so the app is no longer borrowed once the tree changes.
        let value = {
            let scope = self.scope(Some(id));
            eval(&self.module.exprs, state, &scope, bound.expr).map(Value::into_owned)
        };

        match (bound.target, value) {
            (_, Err(error)) => update.errors.push(error),
            // For an input this does nothing when it already shows the value, as
            // it does after the user typed it, so the caret stays put.
            (Target::Text | Target::Model, Ok(value)) => {
                self.tree.set_text(node, &value.to_string());
            }
            (Target::Show, Ok(value)) => match as_bool(&value) {
                Ok(visible) => self.tree.set_visible(node, visible),
                Err(error) => update.errors.push(error),
            },
            (Target::Class(_), Ok(value)) => match as_bool(&value) {
                Ok(on) => {
                    let slot = self.class_bindings[bound.node.0 as usize]
                        .iter()
                        .position(|&b| b == binding)
                        .expect("a class binding is listed on its node");
                    if on != self.occ(id).class_on[slot] {
                        self.occ_mut(id).class_on[slot] = on;
                        self.restyle(id);
                    }
                }
                Err(error) => update.errors.push(error),
            },
        }
    }

    /// Works out an element's style again: its own, then each class that is on.
    fn restyle(&mut self, id: usize) {
        let occ = self.occ(id);
        let node = occ.node;
        let mut layers = vec![&self.module.styles[self.module.nodes[node].style.0 as usize]];
        for (slot, &binding) in self.class_bindings[node].iter().enumerate() {
            if let Target::Class(class) = self.module.bindings[binding].target
                && occ.class_on[slot]
            {
                layers.push(&self.module.styles[class.0 as usize]);
            }
        }
        let mut resolved = style::resolve(&layers);

        let tree_node = occ.tree.expect("only elements are restyled");
        let parent_scrolls = self
            .tree
            .node(tree_node)
            .parent
            .is_some_and(|parent| self.tree.node(parent).kind == NodeKind::Scroll);
        style::place(
            self.tree.node(tree_node).kind,
            parent_scrolls,
            &mut resolved.layout,
        );
        self.tree.set_style(tree_node, resolved.layout);
        self.tree.set_paint(tree_node, resolved.paint);
        self.tree.set_text_style(tree_node, resolved.text);
    }
}

/// Rows kept above and below the ones in view, so a short scroll shows rows that
/// are already there.
const OVERSCAN: usize = 3;

/// Rows made before the container has shown how many fit.
const FIRST_ROWS: usize = 30;

/// What [`plan_rows`] found out about a list.
struct Planned {
    field: FieldIdx,
    /// Where the list is in the app's data.
    steps: Vec<StateStep>,
    /// How many items it holds.
    len: usize,
    /// The position of the first row to mount.
    first: usize,
    /// The keys of the rows to mount, from `first`.
    keys: Vec<Key>,
}

/// Where the list is, how long it is, and the keys of the rows to mount.
///
/// Without a window that is every row. With one, it is the rows in the window;
/// `full` then says whether to work out (and check) the key of every other row
/// as well, which is only needed when the list itself may have changed.
fn plan_rows<S: UiState>(
    exprs: &[cindra_ir::Expr],
    state: &S,
    scope: &dyn Scope,
    template: (
        cindra_ir::ExprIdx,
        cindra_ir::ExprIdx,
        cindra_ir::LocalIdx,
        Option<cindra_ir::LocalIdx>,
    ),
    window: Option<&Virt>,
    full: bool,
) -> Result<Planned, EvalError> {
    let (list, key, item, index) = template;
    let (field, steps, len) = list_of(exprs, state, scope, list)?;

    let (first, last) = match window {
        None => (0, len),
        Some(virt) if virt.last == 0 || virt.first >= len => (0, len.min(FIRST_ROWS)),
        Some(virt) => (virt.first, virt.last.clamp(virt.first, len)),
    };
    let key_of_row = |row: usize| {
        let row_scope = RowScope {
            item,
            index,
            field,
            list: &steps,
            row,
            outer: scope,
        };
        key_of(exprs, state, &row_scope, key)
    };

    let mut keys = Vec::with_capacity(last - first);
    if full {
        let mut seen = HashSet::with_capacity(len);
        for row in 0..len {
            let key = key_of_row(row)?;
            if !seen.insert(key.clone()) {
                return Err(EvalError::DuplicateKey);
            }
            if (first..last).contains(&row) {
                keys.push(key);
            }
        }
    } else {
        for row in first..last {
            keys.push(key_of_row(row)?);
        }
    }
    Ok(Planned {
        field,
        steps,
        len,
        first,
        keys,
    })
}

pub(super) fn as_bool(value: &Value) -> Result<bool, EvalError> {
    match value {
        Value::Bool(b) => Ok(*b),
        other => Err(EvalError::Type {
            expected: "bool",
            found: other.kind(),
        }),
    }
}
