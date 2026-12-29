//! Checking that a decoded module makes sense before anything uses it.
//!
//! A module may come from disk, so nothing in it is trusted: every position must
//! point at something, the tree must be a tree, and no expression may be deep or
//! costly enough to stall the app. Once a module passes, the runtime can follow
//! its positions without checking again.
//!
//! Not checked yet: [`Step::Member`] (it needs the type at each step) and the
//! numbers inside styles. The field table is the app's own, so it is trusted.

use std::collections::HashSet;

use crate::*;

/// Most nodes, and most expressions, in one module.
const MAX_ENTRIES: usize = 65_536;
/// Deepest nesting of nodes; the runtime walks the tree recursively.
const MAX_NODE_DEPTH: usize = 128;
/// Deepest nesting of one expression.
const MAX_EXPR_DEPTH: u32 = 64;
/// Most steps one expression may take to evaluate.
const MAX_EXPR_COST: u32 = 1_024;
/// Loop variables are numbered below this, so a set of them fits in a `u64`.
const MAX_LOCALS: u32 = 64;

/// Why a module was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("invalid IR module: {self:?}")]
pub enum ValidateError {
    Schema,
    TooLarge,
    Tree(NodeIdx),
    DuplicateKey(NodeIdx),
    MissingStyle(StyleIdx),
    MissingString(StrIdx),
    MissingNode(NodeIdx),
    MissingExpr(ExprIdx),
    NotAnElement(NodeIdx),
    MissingAction(ActionIdx),
    ArgumentCount(ActionIdx),
    ExprOrder(ExprIdx),
    ExprTooComplex(ExprIdx),
    MissingField(FieldIdx),
    BadLocal(LocalIdx),
    LocalOutOfScope(ExprIdx),
    NotAnInput(NodeIdx),
    NotAssignable(ExprIdx),
    /// A canvas with contents or text, or inside a `For`.
    BadCanvas(NodeIdx),
}

/// A set of loop variables: bit `n` stands for `LocalIdx(n)`.
type Locals = u64;

impl IrModule {
    /// Checks the module against the app's field table. Never panics.
    pub fn validate(&self, table: &FieldTable) -> Result<(), ValidateError> {
        if self.schema != table.schema_hash() {
            return Err(ValidateError::Schema);
        }
        if self.nodes.len() > MAX_ENTRIES || self.exprs.len() > MAX_ENTRIES {
            return Err(ValidateError::TooLarge);
        }
        self.check_tree()?;
        let needs = self.check_exprs(table)?;
        let scopes = self.check_nodes(&needs)?;
        self.check_bindings(&needs, &scopes)?;
        self.check_events(table, &needs, &scopes)
    }

    /// Nodes are listed parents first, and each owns the range up to its `end`.
    fn check_tree(&self) -> Result<(), ValidateError> {
        let count = self.nodes.len();
        if count == 0 {
            return Err(ValidateError::Tree(NodeIdx(0)));
        }
        let mut keys = HashSet::new();
        // The nodes whose range we are inside, as (position, end).
        let mut open: Vec<(usize, usize)> = Vec::new();

        for (position, node) in self.nodes.iter().enumerate() {
            let here = NodeIdx(position as u32);
            while open.last().is_some_and(|&(_, end)| end <= position) {
                open.pop();
            }
            let parent = open.last().map(|&(p, _)| NodeIdx(p as u32));
            let limit = open.last().map_or(count, |&(_, end)| end);
            let end = node.end.0 as usize;

            // Only the root has no parent, and it must cover every node.
            let rooted = (position == 0) == parent.is_none();
            let covers = position != 0 || end == count;
            if !rooted || !covers || node.parent != parent || end <= position || end > limit {
                return Err(ValidateError::Tree(here));
            }
            if !keys.insert(node.key) {
                return Err(ValidateError::DuplicateKey(here));
            }
            open.push((position, end));
            if open.len() > MAX_NODE_DEPTH {
                return Err(ValidateError::Tree(here));
            }
        }
        Ok(())
    }

    /// One forward pass, which works because children come first. Returns the
    /// loop variables each expression needs.
    fn check_exprs(&self, table: &FieldTable) -> Result<Vec<Locals>, ValidateError> {
        let field_count = table.structs.first().map_or(0, |app| app.fields.len());
        let mut depths: Vec<u32> = Vec::new();
        let mut costs: Vec<u32> = Vec::new();
        let mut needs: Vec<Locals> = Vec::new();

        for (position, expr) in self.exprs.iter().enumerate() {
            let here = ExprIdx(position as u32);
            let mut children = Vec::new();
            let mut need: Locals = 0;
            match expr {
                Expr::Literal(_) => {}
                Expr::Not(value) => children.push(*value),
                Expr::Binary(_, left, right) => children.extend([*left, *right]),
                Expr::Path { root, steps } => {
                    match *root {
                        Root::Field(field) if (field.0 as usize) < field_count => {}
                        Root::Field(field) => return Err(ValidateError::MissingField(field)),
                        Root::Local(local) => need |= bit(local)?,
                    }
                    for step in steps {
                        if let Step::Index(index) = step {
                            children.push(*index);
                        }
                    }
                    // Long paths cost something even without an index.
                    if steps.len() > MAX_EXPR_DEPTH as usize {
                        return Err(ValidateError::ExprTooComplex(here));
                    }
                }
            }

            let mut depth = 1;
            let mut cost: u32 = 1;
            for child in children {
                let child = child.0 as usize;
                if child >= position {
                    return Err(ValidateError::ExprOrder(here));
                }
                depth = depth.max(depths[child] + 1);
                cost = cost.saturating_add(costs[child]);
                need |= needs[child];
            }
            if depth > MAX_EXPR_DEPTH || cost > MAX_EXPR_COST {
                return Err(ValidateError::ExprTooComplex(here));
            }
            depths.push(depth);
            costs.push(cost);
            needs.push(need);
        }
        Ok(needs)
    }

    /// Checks what each node refers to. Returns the loop variables available
    /// inside each node.
    fn check_nodes(&self, needs: &[Locals]) -> Result<Vec<Locals>, ValidateError> {
        let mut scopes: Vec<Locals> = Vec::new();
        for (position, node) in self.nodes.iter().enumerate() {
            self.check_style(node.style)?;
            // `check_tree` has shown that a parent comes earlier.
            let outer = node.parent.map_or(0, |p| scopes[p.0 as usize]);
            let mut inner = outer;
            match node.content {
                Content::Element { kind, text } => {
                    // Every `For` adds a loop variable, so a scope that has any
                    // is inside one.
                    let is_leaf = node.end.0 as usize == position + 1;
                    let is_canvas = matches!(kind, NodeKind::Canvas | NodeKind::GpuCanvas);
                    if is_canvas && (!is_leaf || text.is_some() || outer != 0) {
                        return Err(ValidateError::BadCanvas(NodeIdx(position as u32)));
                    }
                    if let Some(text) = text
                        && text.0 as usize >= self.strings.len()
                    {
                        return Err(ValidateError::MissingString(text));
                    }
                }
                Content::If { cond } => check_use(needs, cond, outer)?,
                Content::For {
                    list,
                    key,
                    item,
                    index,
                } => {
                    inner |= bit(item)?;
                    if let Some(index) = index {
                        inner |= bit(index)?;
                    }
                    // The list is found before the loop starts; the key is per
                    // row.
                    check_use(needs, list, outer)?;
                    check_use(needs, key, inner)?;
                }
            }
            scopes.push(inner);
        }
        Ok(scopes)
    }

    fn check_bindings(&self, needs: &[Locals], scopes: &[Locals]) -> Result<(), ValidateError> {
        for binding in &self.bindings {
            let scope = self.element_scope(binding.node, scopes)?;
            if let Target::Class(style) = binding.target {
                self.check_style(style)?;
            }
            check_use(needs, binding.expr, scope)?;
            if let Target::Model = binding.target {
                self.check_model(binding.node, binding.expr)?;
            }
            if let Target::Text = binding.target
                && self.is_canvas(binding.node)
            {
                return Err(ValidateError::BadCanvas(binding.node));
            }
        }
        Ok(())
    }

    fn is_canvas(&self, node: NodeIdx) -> bool {
        matches!(
            self.nodes[node.0 as usize].content,
            Content::Element {
                kind: NodeKind::Canvas | NodeKind::GpuCanvas,
                ..
            }
        )
    }

    /// Runs after the node and expression are known to exist.
    fn check_model(&self, node: NodeIdx, expr: ExprIdx) -> Result<(), ValidateError> {
        if !matches!(
            self.nodes[node.0 as usize].content,
            Content::Element {
                kind: NodeKind::TextInput | NodeKind::Checkbox,
                ..
            }
        ) {
            return Err(ValidateError::NotAnInput(node));
        }
        if !matches!(self.exprs[expr.0 as usize], Expr::Path { .. }) {
            return Err(ValidateError::NotAssignable(expr));
        }
        Ok(())
    }

    fn check_events(
        &self,
        table: &FieldTable,
        needs: &[Locals],
        scopes: &[Locals],
    ) -> Result<(), ValidateError> {
        for event in &self.events {
            let scope = self.element_scope(event.node, scopes)?;
            // Only a text input can have the keys.
            if event.event == Event::Enter
                && !matches!(
                    self.nodes[event.node.0 as usize].content,
                    Content::Element {
                        kind: NodeKind::TextInput,
                        ..
                    }
                )
            {
                return Err(ValidateError::NotAnInput(event.node));
            }
            let Action::Call(action, arguments) = &event.action;
            let Some(def) = table.actions.get(action.0 as usize) else {
                return Err(ValidateError::MissingAction(*action));
            };
            if arguments.len() != def.params.len() {
                return Err(ValidateError::ArgumentCount(*action));
            }
            for argument in arguments {
                check_use(needs, *argument, scope)?;
            }
        }
        Ok(())
    }

    fn check_style(&self, style: StyleIdx) -> Result<(), ValidateError> {
        if (style.0 as usize) < self.styles.len() {
            Ok(())
        } else {
            Err(ValidateError::MissingStyle(style))
        }
    }

    /// The loop variables available to a binding or event on `node`.
    fn element_scope(&self, node: NodeIdx, scopes: &[Locals]) -> Result<Locals, ValidateError> {
        match self.nodes.get(node.0 as usize).map(|n| &n.content) {
            None => Err(ValidateError::MissingNode(node)),
            Some(Content::Element { .. }) => Ok(scopes[node.0 as usize]),
            Some(_) => Err(ValidateError::NotAnElement(node)),
        }
    }
}

fn bit(local: LocalIdx) -> Result<Locals, ValidateError> {
    if local.0 < MAX_LOCALS {
        Ok(1 << local.0)
    } else {
        Err(ValidateError::BadLocal(local))
    }
}

/// `expr` must exist and use only the loop variables in `scope`.
fn check_use(needs: &[Locals], expr: ExprIdx, scope: Locals) -> Result<(), ValidateError> {
    let Some(&need) = needs.get(expr.0 as usize) else {
        return Err(ValidateError::MissingExpr(expr));
    };
    if need & !scope != 0 {
        return Err(ValidateError::LocalOutOfScope(expr));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> FieldTable {
        let field = |name: &str, ty| FieldDef {
            name: name.into(),
            ty,
        };
        FieldTable {
            structs: vec![StructDef {
                name: "App".into(),
                fields: vec![
                    field("open", Type::Bool),
                    field("names", Type::List(Box::new(Type::Str))),
                ],
            }],
            actions: vec![ActionDef {
                name: "select".into(),
                params: vec![Type::Str],
            }],
        }
    }

    fn node(key: u64, parent: Option<u32>, end: u32, content: Content) -> IrNode {
        IrNode {
            key: NodeKey(key),
            parent: parent.map(NodeIdx),
            end: NodeIdx(end),
            content,
            style: StyleIdx(0),
        }
    }

    fn element() -> Content {
        Content::Element {
            kind: NodeKind::Box,
            text: None,
        }
    }

    /// A root holding an `x-if`, which holds an `x-for` over `names`, whose row
    /// is an element with a binding and a click.
    fn module() -> IrModule {
        let field = |n| Expr::Path {
            root: Root::Field(FieldIdx(n)),
            steps: vec![],
        };
        let local = Expr::Path {
            root: Root::Local(LocalIdx(0)),
            steps: vec![],
        };
        let each = Content::For {
            list: ExprIdx(1),
            key: ExprIdx(2),
            item: LocalIdx(0),
            index: None,
        };
        IrModule {
            schema: table().schema_hash(),
            strings: vec![],
            nodes: vec![
                node(1, None, 4, element()),
                node(2, Some(0), 4, Content::If { cond: ExprIdx(0) }),
                node(3, Some(1), 4, each),
                node(4, Some(2), 4, element()),
            ],
            styles: vec![Style::default()],
            exprs: vec![field(0), field(1), local],
            bindings: vec![Binding {
                node: NodeIdx(3),
                target: Target::Text,
                expr: ExprIdx(2),
            }],
            events: vec![EventBinding {
                node: NodeIdx(3),
                event: Event::Click,
                action: Action::Call(ActionIdx(0), vec![ExprIdx(2)]),
            }],
        }
    }

    /// Breaks a good module with `change` and expects `error`.
    fn refused(change: impl FnOnce(&mut IrModule), error: ValidateError) {
        let mut module = module();
        change(&mut module);
        assert_eq!(module.validate(&table()), Err(error));
    }

    #[test]
    fn good_module_survives_encoding_and_validates() {
        let decoded = IrModule::decode(&module().encode()).expect("decode");
        assert_eq!(decoded, module());
        assert_eq!(decoded.validate(&table()), Ok(()));
    }

    #[test]
    fn wrong_schema_and_size() {
        refused(|m| m.schema = SchemaHash(1), ValidateError::Schema);
        refused(
            |m| m.exprs = vec![Expr::Not(ExprIdx(0)); MAX_ENTRIES + 1],
            ValidateError::TooLarge,
        );
    }

    #[test]
    fn missing_targets() {
        use ValidateError::*;
        let style = StyleIdx(9);
        refused(|m| m.nodes[3].style = style, MissingStyle(style));
        refused(
            |m| m.bindings[0].target = Target::Class(style),
            MissingStyle(style),
        );
        refused(
            |m| {
                m.nodes[3].content = Content::Element {
                    kind: NodeKind::Text,
                    text: Some(StrIdx(0)),
                }
            },
            MissingString(StrIdx(0)),
        );
        refused(|m| m.bindings[0].node = NodeIdx(9), MissingNode(NodeIdx(9)));
        refused(|m| m.bindings[0].expr = ExprIdx(9), MissingExpr(ExprIdx(9)));
        refused(|m| m.events[0].node = NodeIdx(2), NotAnElement(NodeIdx(2)));
        refused(|m| m.events[0].event = Event::Enter, NotAnInput(NodeIdx(3)));
    }

    #[test]
    fn a_canvas_is_an_empty_element_outside_any_loop() {
        let canvas = |text| Content::Element {
            kind: NodeKind::Canvas,
            text,
        };
        // A root with one element in it.
        let small = |m: &mut IrModule, content| {
            m.nodes = vec![node(1, None, 2, element()), node(2, Some(0), 2, content)];
            m.bindings.clear();
            m.events.clear();
        };
        let mut good = module();
        small(&mut good, canvas(None));
        assert_eq!(good.validate(&table()), Ok(()));

        let bad = |n| ValidateError::BadCanvas(NodeIdx(n));
        refused(|m| m.nodes[3].content = canvas(None), bad(3));
        refused(|m| m.nodes[0].content = canvas(None), bad(0));
        refused(
            |m| {
                m.strings.push("hi".into());
                small(m, canvas(Some(StrIdx(0))));
            },
            bad(1),
        );
        refused(
            |m| {
                small(m, canvas(None));
                m.bindings.push(Binding {
                    node: NodeIdx(1),
                    target: Target::Text,
                    expr: ExprIdx(0),
                });
            },
            bad(1),
        );
    }

    #[test]
    fn bad_actions() {
        let action = ActionIdx(0);
        refused(
            |m| m.events[0].action = Action::Call(ActionIdx(5), vec![]),
            ValidateError::MissingAction(ActionIdx(5)),
        );
        refused(
            |m| m.events[0].action = Action::Call(action, vec![]),
            ValidateError::ArgumentCount(action),
        );
    }

    #[test]
    fn malformed_trees() {
        let tree = |n| ValidateError::Tree(NodeIdx(n));
        refused(|m| m.nodes.clear(), tree(0));
        refused(|m| m.nodes[0].parent = Some(NodeIdx(0)), tree(0));
        refused(|m| m.nodes[0].end = NodeIdx(3), tree(0));
        refused(|m| m.nodes[2].parent = None, tree(2));
        refused(|m| m.nodes[2].parent = Some(NodeIdx(0)), tree(2));
        refused(|m| m.nodes[2].end = NodeIdx(2), tree(2));
        refused(|m| m.nodes[2].end = NodeIdx(9), tree(2));
        refused(
            |m| m.nodes[3].key = NodeKey(1),
            ValidateError::DuplicateKey(NodeIdx(3)),
        );
    }

    #[test]
    fn tree_too_deep() {
        let count = MAX_NODE_DEPTH as u32 + 1;
        refused(
            |m| {
                m.nodes = (0..count)
                    .map(|i| node(i.into(), i.checked_sub(1), count, element()))
                    .collect();
            },
            ValidateError::Tree(NodeIdx(count - 1)),
        );
    }

    #[test]
    fn bad_expressions() {
        use ValidateError::*;
        refused(
            |m| m.exprs[0] = Expr::Not(ExprIdx(0)),
            ExprOrder(ExprIdx(0)),
        );
        refused(
            |m| {
                m.exprs[0] = Expr::Path {
                    root: Root::Field(FieldIdx(7)),
                    steps: vec![],
                }
            },
            MissingField(FieldIdx(7)),
        );
        refused(
            |m| m.nodes[1].content = Content::If { cond: ExprIdx(2) },
            LocalOutOfScope(ExprIdx(2)),
        );
        refused(
            |m| {
                m.exprs[2] = Expr::Path {
                    root: Root::Local(LocalIdx(64)),
                    steps: vec![],
                }
            },
            BadLocal(LocalIdx(64)),
        );
    }

    #[test]
    fn expressions_too_deep_or_costly() {
        // A chain of `!` is only deep.
        refused(
            |m| {
                for i in m.exprs.len() as u32..100 {
                    m.exprs.push(Expr::Not(ExprIdx(i - 1)));
                }
            },
            ValidateError::ExprTooComplex(ExprIdx(66)),
        );
        // Using the previous entry twice doubles the cost each time.
        refused(
            |m| {
                for i in m.exprs.len() as u32..40 {
                    let previous = ExprIdx(i - 1);
                    m.exprs.push(Expr::Binary(BinOp::Plus, previous, previous));
                }
            },
            ValidateError::ExprTooComplex(ExprIdx(12)),
        );
    }
}
