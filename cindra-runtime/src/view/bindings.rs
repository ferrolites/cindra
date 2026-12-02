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

use cindra_ir::{Content, FieldIdx, Target};

use super::eval::{EvalError, Key, RowScope, Scope, eval, key_of, list_of};
use super::mount::{Kind, Live};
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
                    Kind::For { .. } => self.sync_for(id, state, update, None),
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
    pub(super) fn sync_for<S: UiState>(
        &mut self,
        id: usize,
        state: &S,
        update: &mut Update,
        base: Option<usize>,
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

        let planned = {
            let scope = self.scope(Some(id));
            plan_rows(&self.module.exprs, state, &scope, list, key, item, index)
        };
        let (field, steps, keys) = match planned {
            Ok(planned) => planned,
            Err(error) => {
                update.errors.push(error);
                return;
            }
        };
        self.occ_mut(id).kind = Kind::For {
            list: Some((field, steps)),
        };

        // Which old row has which key, and where each stood.
        let old = std::mem::take(&mut self.occ_mut(id).children);
        let mut rows: HashMap<Key, usize> = HashMap::with_capacity(old.len());
        for &row in &old {
            if let Kind::Row { key, .. } = &self.occ(row).kind {
                rows.insert(key.clone(), row);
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
        for &row in &old {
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
        for (position, key) in keys.into_iter().enumerate() {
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
            (Target::Text, Ok(value)) => self.tree.set_text(node, &value.to_string()),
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
        let resolved = style::resolve(&layers);

        let tree_node = occ.tree.expect("only elements are restyled");
        self.tree.set_style(tree_node, resolved.layout);
        self.tree.set_paint(tree_node, resolved.paint);
        self.tree.set_text_style(tree_node, resolved.text);
    }
}

/// Where the list is and what key each of its items has.
fn plan_rows<S: UiState>(
    exprs: &[cindra_ir::Expr],
    state: &S,
    scope: &dyn Scope,
    list: cindra_ir::ExprIdx,
    key: cindra_ir::ExprIdx,
    item: cindra_ir::LocalIdx,
    index: Option<cindra_ir::LocalIdx>,
) -> Result<(FieldIdx, Vec<StateStep>, Vec<Key>), EvalError> {
    let (field, steps, len) = list_of(exprs, state, scope, list)?;
    let mut keys = Vec::with_capacity(len);
    let mut seen = HashSet::with_capacity(len);
    for row in 0..len {
        let row_scope = RowScope {
            item,
            index,
            field,
            list: &steps,
            row,
            outer: scope,
        };
        let key = key_of(exprs, state, &row_scope, key)?;
        if !seen.insert(key.clone()) {
            return Err(EvalError::DuplicateKey);
        }
        keys.push(key);
    }
    Ok((field, steps, keys))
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
