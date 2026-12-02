//! Keeping the tree in step with the state.
//!
//! A binding names one value on one node and the expression that gives it. When
//! a field changes, only the bindings that read that field run again.
//!
//! For now every binding is checked against the changed fields on each update.
//! That is fine for a few hundred bindings; an index from field to bindings
//! replaces the scan when it stops being.

use cindra_ir::Target;

use super::eval::{EvalError, eval};
use super::{Update, View, style};
use crate::state::{UiState, Value};

impl<S: UiState> View<S> {
    /// Runs every binding once, as after mounting.
    pub(super) fn run_all_bindings(&mut self, update: &mut Update) {
        for binding in 0..self.live.module.bindings.len() {
            self.run_binding(binding, update);
        }
    }

    /// Runs the bindings that read a field the app says has changed.
    pub(super) fn run_changed_bindings(&mut self, update: &mut Update) {
        let changed = self.state.take_changed();
        if changed.is_empty() {
            return;
        }
        for binding in 0..self.live.module.bindings.len() {
            if self.live.reads[binding].iter().any(|f| changed.contains(f)) {
                self.run_binding(binding, update);
            }
        }
    }

    fn run_binding(&mut self, binding: usize, update: &mut Update) {
        let Some(&bound) = self.live.module.bindings.get(binding) else {
            return;
        };
        let node = bound.node.0 as usize;
        update.work.bindings_run += 1;

        // Owned, so the app is no longer borrowed once the tree changes.
        let value = eval(&self.live.module.exprs, &self.state, bound.expr).map(Value::into_owned);
        let id = self.live.ids[node];

        match (bound.target, value) {
            (_, Err(error)) => update.errors.push(error),
            (Target::Text, Ok(value)) => self.live.tree.set_text(id, &value.to_string()),
            (Target::Show, Ok(value)) => match as_bool(&value) {
                Ok(visible) => self.live.tree.set_visible(id, visible),
                Err(error) => update.errors.push(error),
            },
            (Target::Class(_), Ok(value)) => match as_bool(&value) {
                Ok(on) if on != self.live.class_on[binding] => {
                    self.live.class_on[binding] = on;
                    self.restyle(node);
                }
                Ok(_) => {}
                Err(error) => update.errors.push(error),
            },
        }
    }

    /// Works out a node's style again: its own, then each class that is on.
    fn restyle(&mut self, node: usize) {
        let live = &mut self.live;
        let mut layers = vec![&live.module.styles[live.module.nodes[node].style.0 as usize]];
        for &binding in &live.class_bindings[node] {
            if let Target::Class(class) = live.module.bindings[binding].target
                && live.class_on[binding]
            {
                layers.push(&live.module.styles[class.0 as usize]);
            }
        }
        let resolved = style::resolve(&layers);

        let id = live.ids[node];
        live.tree.set_style(id, resolved.layout);
        live.tree.set_paint(id, resolved.paint);
        live.tree.set_text_style(id, resolved.text);
    }
}

fn as_bool(value: &Value) -> Result<bool, EvalError> {
    match value {
        Value::Bool(b) => Ok(*b),
        other => Err(EvalError::Type {
            expected: "bool",
            found: other.kind(),
        }),
    }
}
