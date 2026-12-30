//! Parses and type-checks expressions.
//!
//! Loosest first: `||`, `&&`, `== !=`, `< <= > >=`, `+`, `!`, then literals, paths
//! and parentheses.

use std::rc::Rc;

use cindra_ir::{BinOp, Expr, ExprIdx, FieldIdx, FieldTable, Literal, LocalIdx, Root, Step, Type};

use crate::component::closest;

/// Most pieces one expression may have. It bounds how deep the parser and the
/// runtime have to go.
const MAX_TOKENS: usize = 60;

/// A loop variable in force.
#[derive(Clone, Debug)]
pub(crate) struct Local {
    pub name: String,
    pub index: LocalIdx,
    pub ty: Type,
}

/// A prop inside its component. Its name stands for the expression it was given.
#[derive(Clone, Debug)]
pub(crate) struct Prop {
    pub name: String,
    pub expr: ExprIdx,
    pub ty: Type,
}

/// What a name can mean where an expression is written.
#[derive(Clone, Debug, Default)]
pub(crate) struct Names {
    pub locals: Vec<Local>,
    /// In a component, its props. They are all it sees: the app's fields and
    /// actions are for the screen, where this is `None`.
    pub props: Option<Rc<Vec<Prop>>>,
    /// In a component, the events it declares.
    pub events: Rc<Vec<String>>,
    /// Where an event of a component is handled, what `$event` stands for: a value,
    /// or nothing if the component sends none.
    pub event: Option<Option<(ExprIdx, Type)>>,
}

/// What an event attribute asks for.
pub(crate) enum Call {
    /// One of the app's actions, by position.
    Action(usize, Vec<ExprIdx>),
    /// An event that the component declares, with the value it sends.
    Event(String, Option<(ExprIdx, Type)>),
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Number(i64),
    Text(String),
    Symbol(&'static str),
}

/// The name of the value that a component's event carries.
const EVENT: &str = "$event";

/// Two-character symbols first, so `<=` is not read as `<` then `=`.
const SYMBOLS: [&str; 20] = [
    "&&", "||", "==", "!=", "<=", ">=", "<", ">", "+", "!", "(", ")", "[", "]", ".", ",", "?", ":",
    "{", "}",
];

fn tokens(source: &str) -> Result<Vec<Token>, String> {
    let mut found = Vec::new();
    let mut rest = source.trim_start();
    while let Some(first) = rest.chars().next() {
        let used = if rest.starts_with(EVENT) {
            found.push(Token::Name(EVENT.to_string()));
            EVENT.len()
        } else if first.is_ascii_alphabetic() || first == '_' {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            found.push(Token::Name(rest[..end].to_string()));
            end
        } else if first.is_ascii_digit() {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            let number = rest[..end]
                .parse()
                .map_err(|_| format!("the number {} is too big", &rest[..end]))?;
            found.push(Token::Number(number));
            end
        } else if first == '\'' || first == '"' {
            let end = rest[1..]
                .find(first)
                .ok_or_else(|| "text is missing its closing quote".to_string())?;
            found.push(Token::Text(rest[1..=end].to_string()));
            end + 2
        } else {
            let symbol = SYMBOLS
                .iter()
                .find(|symbol| rest.starts_with(**symbol))
                .ok_or_else(|| match first {
                    '=' => "assignment is not allowed; call a method of the app".to_string(),
                    '-' | '*' | '/' | '%' => {
                        format!("`{first}` is not supported; compute it in a method of the app")
                    }
                    _ => format!("unexpected `{first}`"),
                })?;
            found.push(Token::Symbol(symbol));
            symbol.len()
        };
        rest = rest[used..].trim_start();
        if found.len() > MAX_TOKENS {
            return Err("this expression is too long; move it into a method of the app".into());
        }
    }
    Ok(found)
}

/// What a type is called in an error.
pub(crate) fn describe(ty: &Type) -> &'static str {
    match ty {
        Type::Bool => "bool",
        Type::Int { .. } => "an integer",
        Type::Float => "a float",
        Type::Str => "text",
        Type::Option(_) => "an option",
        Type::List(_) => "a list",
        Type::Struct(_) => "a struct",
        Type::Enum(_) => "an enum",
        Type::RichText => "rich text",
    }
}

fn integer() -> Type {
    Type::Int {
        signed: true,
        bits: 64,
    }
}

/// What an option holds. Only `==` and `!=` may look inside one: anywhere else a
/// `None` would fail while the app runs.
fn plain(ty: &Type) -> &Type {
    match ty {
        Type::Option(inner) => plain(inner),
        other => other,
    }
}

fn same_kind(a: &Type, b: &Type) -> bool {
    matches!(
        (a, b),
        (Type::Bool, Type::Bool)
            | (Type::Int { .. }, Type::Int { .. })
            | (Type::Float, Type::Float)
            | (Type::Str, Type::Str)
    )
}

/// Parses the expressions and calls of one attribute.
pub(crate) struct Parser<'a> {
    table: &'a FieldTable,
    names: &'a Names,
    exprs: &'a mut Vec<Expr>,
    tokens: Vec<Token>,
    at: usize,
}

type Parsed = Result<(ExprIdx, Type), String>;

impl<'a> Parser<'a> {
    pub fn new(
        source: &str,
        table: &'a FieldTable,
        names: &'a Names,
        exprs: &'a mut Vec<Expr>,
    ) -> Result<Self, String> {
        Ok(Self {
            table,
            names,
            exprs,
            tokens: tokens(source)?,
            at: 0,
        })
    }

    /// The whole of what is left, as one expression.
    pub fn whole(&mut self) -> Parsed {
        let parsed = self.or()?;
        self.end()?;
        Ok(parsed)
    }

    /// The whole of what is left, which must be of the same kind as `want`.
    pub fn whole_of(&mut self, want: &Type, what: &str) -> Result<ExprIdx, String> {
        let (expr, ty) = self.whole()?;
        if same_kind(&ty, want) {
            Ok(expr)
        } else {
            Err(format!(
                "{what} needs {}, found {}",
                describe(want),
                describe(&ty)
            ))
        }
    }

    /// `name(a, b)`: a call of one of the app's actions or, in a component, one of
    /// its own events.
    pub fn call(&mut self) -> Result<Call, String> {
        let Some(Token::Name(name)) = self.next() else {
            return Err("expected a call such as `save()`".into());
        };
        if !self.eat("(") {
            return Err(format!("write `{name}()` to call it"));
        }
        if self.names.props.is_some() {
            return self.event(name);
        }
        let table = self.table;
        let Some(action) = table.actions.iter().position(|a| a.name == name) else {
            let hint = if name == "toggle" || name == "set" {
                "; the built-in actions are not supported yet"
            } else {
                ""
            };
            return Err(format!("the app has no action `{name}`{hint}"));
        };
        let params = &table.actions[action].params;
        let mut arguments = Vec::new();
        if !self.eat(")") {
            loop {
                let (expr, ty) = self.or()?;
                if let Some(want) = params.get(arguments.len())
                    && !same_kind(&ty, want)
                {
                    return Err(format!(
                        "argument {} of `{name}` is {}, found {}",
                        arguments.len() + 1,
                        describe(want),
                        describe(&ty)
                    ));
                }
                arguments.push(expr);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        self.end()?;
        if arguments.len() != params.len() {
            return Err(format!(
                "`{name}` takes {} arguments, found {}",
                params.len(),
                arguments.len()
            ));
        }
        Ok(Call::Action(action, arguments))
    }

    /// The rest of `name(value)` in a component, after the `(`.
    fn event(&mut self, name: String) -> Result<Call, String> {
        if !self.names.events.contains(&name) {
            let hint = match closest(&name, self.names.events.iter()) {
                Some(other) => format!("did you mean `{other}`?"),
                None => format!(
                    "a component cannot see the app's actions, so declare `@{name}` in \
                     <props> and handle it on the component's tag"
                ),
            };
            return Err(format!("this component has no event `{name}`; {hint}"));
        }
        let value = if self.eat(")") {
            None
        } else {
            let value = self.or()?;
            if self.eat(",") {
                return Err(format!("an event carries one value, so `{name}` takes one"));
            }
            self.expect(")")?;
            Some(value)
        };
        self.end()?;
        Ok(Call::Event(name, value))
    }

    /// The `{ 'classes': condition, ... }` form of `:class`.
    pub fn class_map(&mut self) -> Result<Vec<(String, ExprIdx)>, String> {
        let shape = "write `:class` as `{ 'class-name': condition }`";
        if !self.eat("{") {
            return Err(shape.into());
        }
        let mut entries = Vec::new();
        while !self.eat("}") {
            let Some(Token::Text(classes)) = self.next() else {
                return Err(shape.into());
            };
            self.expect(":")?;
            let (condition, ty) = self.or()?;
            if !same_kind(&ty, &Type::Bool) {
                return Err(format!("the condition for `{classes}` is not a bool"));
            }
            entries.push((classes, condition));
            if !self.eat(",") {
                self.expect("}")?;
                break;
            }
        }
        self.end()?;
        Ok(entries)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    fn eat(&mut self, symbol: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Symbol(s)) if *s == symbol);
        if found {
            self.at += 1;
        }
        found
    }

    fn expect(&mut self, symbol: &str) -> Result<(), String> {
        if self.eat(symbol) {
            Ok(())
        } else {
            Err(format!("expected `{symbol}`"))
        }
    }

    fn end(&mut self) -> Result<(), String> {
        match self.tokens.get(self.at) {
            None => Ok(()),
            Some(Token::Symbol("?")) => Err("`? :` is not supported yet".into()),
            Some(Token::Symbol("(")) => {
                Err("methods cannot be called from an expression yet".into())
            }
            Some(_) => Err("unexpected text after the expression".into()),
        }
    }

    fn push(&mut self, expr: Expr) -> ExprIdx {
        self.exprs.push(expr);
        ExprIdx(self.exprs.len() as u32 - 1)
    }

    fn or(&mut self) -> Parsed {
        let mut left = self.and()?;
        while self.eat("||") {
            let right = self.and()?;
            left = self.logic(BinOp::Or, "||", left, right)?;
        }
        Ok(left)
    }

    fn and(&mut self) -> Parsed {
        let mut left = self.equality()?;
        while self.eat("&&") {
            let right = self.equality()?;
            left = self.logic(BinOp::And, "&&", left, right)?;
        }
        Ok(left)
    }

    fn logic(
        &mut self,
        op: BinOp,
        name: &str,
        left: (ExprIdx, Type),
        right: (ExprIdx, Type),
    ) -> Parsed {
        for ty in [&left.1, &right.1] {
            if *ty != Type::Bool {
                return Err(format!("`{name}` needs bool, found {}", describe(ty)));
            }
        }
        Ok((self.push(Expr::Binary(op, left.0, right.0)), Type::Bool))
    }

    fn equality(&mut self) -> Parsed {
        let mut left = self.relation()?;
        loop {
            let op = if self.eat("==") {
                BinOp::Eq
            } else if self.eat("!=") {
                BinOp::NotEq
            } else {
                return Ok(left);
            };
            let right = self.relation()?;
            if !same_kind(plain(&left.1), plain(&right.1)) {
                return Err(format!(
                    "cannot compare {} with {}",
                    describe(&left.1),
                    describe(&right.1)
                ));
            }
            left = (self.push(Expr::Binary(op, left.0, right.0)), Type::Bool);
        }
    }

    fn relation(&mut self) -> Parsed {
        let mut left = self.sum()?;
        loop {
            let op = if self.eat("<=") {
                BinOp::LtEq
            } else if self.eat(">=") {
                BinOp::GtEq
            } else if self.eat("<") {
                BinOp::Lt
            } else if self.eat(">") {
                BinOp::Gt
            } else {
                return Ok(left);
            };
            let right = self.sum()?;
            if !same_kind(&left.1, &right.1) || left.1 == Type::Bool {
                return Err(format!(
                    "cannot order {} and {}",
                    describe(&left.1),
                    describe(&right.1)
                ));
            }
            left = (self.push(Expr::Binary(op, left.0, right.0)), Type::Bool);
        }
    }

    fn sum(&mut self) -> Parsed {
        let mut left = self.unary()?;
        while self.eat("+") {
            let right = self.unary()?;
            let addable = matches!(left.1, Type::Int { .. } | Type::Float | Type::Str);
            if !addable || !same_kind(&left.1, &right.1) {
                return Err(format!(
                    "cannot add {} and {}",
                    describe(&left.1),
                    describe(&right.1)
                ));
            }
            left = (
                self.push(Expr::Binary(BinOp::Plus, left.0, right.0)),
                left.1,
            );
        }
        Ok(left)
    }

    fn unary(&mut self) -> Parsed {
        if !self.eat("!") {
            return self.primary();
        }
        let (operand, ty) = self.unary()?;
        if ty != Type::Bool {
            return Err(format!("`!` needs bool, found {}", describe(&ty)));
        }
        Ok((self.push(Expr::Not(operand)), Type::Bool))
    }

    fn primary(&mut self) -> Parsed {
        let literal = |parser: &mut Self, value, ty| Ok((parser.push(Expr::Literal(value)), ty));
        match self.next() {
            Some(Token::Number(n)) => literal(self, Literal::Num(n), integer()),
            Some(Token::Text(text)) => literal(self, Literal::String(text), Type::Str),
            Some(Token::Name(name)) if name == "true" || name == "false" => {
                literal(self, Literal::Bool(name == "true"), Type::Bool)
            }
            Some(Token::Name(name)) => self.path(&name),
            Some(Token::Symbol("(")) => {
                let inside = self.or()?;
                self.expect(")")?;
                Ok(inside)
            }
            _ => Err("expected a value".into()),
        }
    }

    /// What `$event` stands for.
    fn event_value(&self) -> Result<&'a (ExprIdx, Type), String> {
        match &self.names.event {
            Some(Some(value)) => Ok(value),
            Some(None) => Err("the component sends this event without a value".into()),
            None => Err(
                "`$event` is what a component's event carries, so it works only on a \
                 component's tag, as in `@copy=\"save($event)\"`"
                    .into(),
            ),
        }
    }

    /// The prop called `name`.
    fn prop(&self, name: &str, props: &'a [Prop]) -> Result<&'a Prop, String> {
        if let Some(prop) = props.iter().find(|prop| prop.name == name) {
            return Ok(prop);
        }
        let app = self.table.structs.first();
        let hint = if let Some(other) = closest(name, props.iter().map(|prop| &prop.name)) {
            format!("; did you mean `{other}`?")
        } else if app.is_some_and(|app| app.fields.iter().any(|field| field.name == name)) {
            "; a component cannot see the app's fields, so pass it as a prop".to_string()
        } else {
            String::new()
        };
        Err(format!("there is no prop `{name}`{hint}"))
    }

    /// A path starting at a loop variable, a prop or a field of the app.
    fn path(&mut self, name: &str) -> Parsed {
        let table = self.table;
        let mut steps = Vec::new();
        let local = self.names.locals.iter().rev().find(|l| l.name == name);
        // A prop and `$event` stand for an expression that is already there.
        let given = match (local, &self.names.props) {
            _ if name == EVENT => {
                let (expr, ty) = self.event_value()?;
                Some((*expr, ty))
            }
            (None, Some(props)) => {
                let prop = self.prop(name, props)?;
                Some((prop.expr, &prop.ty))
            }
            _ => None,
        };
        let (root, mut ty) = match (local, given) {
            (Some(local), _) => (Root::Local(local.index), local.ty.clone()),
            (None, Some((expr, ty))) => {
                // A path goes on from where the prop's own path ends. Anything else
                // is a plain value, with nothing inside to reach.
                let Expr::Path { root, steps: start } = &self.exprs[expr.0 as usize] else {
                    if self.eat(".") || self.eat("[") {
                        let what = describe(ty);
                        return Err(format!("`{name}` is {what}, with nothing inside it"));
                    }
                    return Ok((expr, ty.clone()));
                };
                steps.extend(start.iter().copied());
                (*root, ty.clone())
            }
            (None, None) => {
                let app = table.structs.first();
                let found = app.and_then(|app| {
                    let at = app.fields.iter().position(|f| f.name == name)?;
                    Some((at, app.fields[at].ty.clone()))
                });
                let (at, ty) = found.ok_or_else(|| format!("the app has no field `{name}`"))?;
                (Root::Field(FieldIdx(at as u32)), ty)
            }
        };

        loop {
            if self.eat(".") {
                let Some(Token::Name(member)) = self.next() else {
                    return Err("expected a name after `.`".into());
                };
                let Type::Struct(of) = ty else {
                    let hint = if member == "length" {
                        "; `.length` is not supported yet"
                    } else {
                        ""
                    };
                    return Err(format!("{} has no `.{member}`{hint}", describe(&ty)));
                };
                let found = table.structs.get(of.0 as usize).and_then(|def| {
                    let at = def.fields.iter().position(|f| f.name == member)?;
                    Some((at, def.fields[at].ty.clone()))
                });
                let (at, next) = found.ok_or_else(|| format!("there is no field `{member}`"))?;
                steps.push(Step::Member(FieldIdx(at as u32)));
                ty = next;
            } else if self.eat("[") {
                let Type::List(item) = ty else {
                    return Err(format!("{} cannot be indexed", describe(&ty)));
                };
                let (index, index_type) = self.or()?;
                if !matches!(index_type, Type::Int { .. }) {
                    return Err("a list index is an integer".into());
                }
                self.expect("]")?;
                steps.push(Step::Index(index));
                ty = *item;
            } else {
                return Ok((self.push(Expr::Path { root, steps }), ty));
            }
        }
    }
}
