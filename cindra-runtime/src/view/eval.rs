//! Working out an expression's value.
//!
//! One recursive function from an expression and the app's current state to a
//! [`Value`]. It doesn't decide when to run or what to do with the result.
//!
//! Anything that can go wrong at run time, such as adding text to a number, is
//! an [`EvalError`]; nothing here panics. Depth is bounded because the module was
//! validated.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;

use cindra_ir::{BinOp, Expr, ExprIdx, FieldIdx, Literal, Root, Step};

use crate::state::{StateError, StateStep, UiState, Value};

/// Why an expression had no value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalError {
    /// An operand was the wrong kind of value for the operator.
    Type {
        /// What the operator needed.
        expected: &'static str,
        /// What it got.
        found: &'static str,
    },
    /// Arithmetic went past the integer range.
    Overflow,
    /// Uses something not implemented yet.
    Unsupported(&'static str),
    /// An expression position that does not exist.
    BadIndex,
    /// The app could not answer.
    State(StateError),
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Type { expected, found } => write!(f, "expected {expected}, found {found}"),
            Self::Overflow => write!(f, "number too large"),
            Self::Unsupported(what) => write!(f, "{what} is not supported yet"),
            Self::BadIndex => write!(f, "expression refers to a missing entry"),
            Self::State(error) => write!(f, "the app could not answer: {error:?}"),
        }
    }
}

impl std::error::Error for EvalError {}

/// The value of expression `at`, read from `state`.
pub fn eval<'a, S: UiState>(
    exprs: &[Expr],
    state: &'a S,
    at: ExprIdx,
) -> Result<Value<'a>, EvalError> {
    let expr = exprs.get(at.0 as usize).ok_or(EvalError::BadIndex)?;
    match expr {
        Expr::Literal(literal) => Ok(literal_value(literal)),
        Expr::Path { root, steps } => eval_path(exprs, state, *root, steps),
        Expr::Not(operand) => Ok(Value::Bool(!eval_bool(exprs, state, *operand)?)),
        Expr::Binary(op, left, right) => eval_binary(exprs, state, *op, *left, *right),
    }
}

fn literal_value<'a>(literal: &Literal) -> Value<'a> {
    match literal {
        Literal::Bool(b) => Value::Bool(*b),
        Literal::String(s) => Value::Str(Cow::Owned(s.clone())),
        Literal::Num(n) => Value::Int(i128::from(*n)),
    }
}

fn eval_path<'a, S: UiState>(
    exprs: &[Expr],
    state: &'a S,
    root: Root,
    steps: &[Step],
) -> Result<Value<'a>, EvalError> {
    let Root::Field(field) = root else {
        return Err(EvalError::Unsupported("loop variables"));
    };
    let mut path = Vec::with_capacity(steps.len());
    for step in steps {
        path.push(match step {
            Step::Member(member) => StateStep::Field(*member),
            Step::Index(index) => {
                let value = eval(exprs, state, *index)?;
                let Value::Int(position) = value else {
                    return Err(type_error("integer", &value));
                };
                let position = usize::try_from(position)
                    .map_err(|_| EvalError::State(StateError::OutOfRange))?;
                StateStep::Index(position)
            }
        });
    }
    state.read(field, &path).map_err(EvalError::State)
}

fn eval_bool<S: UiState>(exprs: &[Expr], state: &S, at: ExprIdx) -> Result<bool, EvalError> {
    match eval(exprs, state, at)? {
        Value::Bool(b) => Ok(b),
        other => Err(type_error("bool", &other)),
    }
}

fn eval_binary<'a, S: UiState>(
    exprs: &[Expr],
    state: &'a S,
    op: BinOp,
    left: ExprIdx,
    right: ExprIdx,
) -> Result<Value<'a>, EvalError> {
    // `&&` and `||` only evaluate the right side when the left does not settle it.
    match op {
        BinOp::And => {
            let value = eval_bool(exprs, state, left)? && eval_bool(exprs, state, right)?;
            return Ok(Value::Bool(value));
        }
        BinOp::Or => {
            let value = eval_bool(exprs, state, left)? || eval_bool(exprs, state, right)?;
            return Ok(Value::Bool(value));
        }
        _ => {}
    }

    let left = eval(exprs, state, left)?;
    let right = eval(exprs, state, right)?;
    match op {
        BinOp::Eq => Ok(Value::Bool(equal(&left, &right)?)),
        BinOp::NotEq => Ok(Value::Bool(!equal(&left, &right)?)),
        BinOp::Lt => Ok(Value::Bool(compare(&left, &right)? == Some(Ordering::Less))),
        BinOp::LtEq => Ok(Value::Bool(matches!(
            compare(&left, &right)?,
            Some(Ordering::Less | Ordering::Equal)
        ))),
        BinOp::Gt => Ok(Value::Bool(
            compare(&left, &right)? == Some(Ordering::Greater),
        )),
        BinOp::GtEq => Ok(Value::Bool(matches!(
            compare(&left, &right)?,
            Some(Ordering::Greater | Ordering::Equal)
        ))),
        BinOp::Plus => add(left, right),
        BinOp::And | BinOp::Or => unreachable!("handled above"),
    }
}

/// `None` is never equal to anything, itself included.
fn equal(left: &Value, right: &Value) -> Result<bool, EvalError> {
    match (left, right) {
        (Value::None, _) | (_, Value::None) => Ok(false),
        (Value::Bool(a), Value::Bool(b)) => Ok(a == b),
        (Value::Int(a), Value::Int(b)) => Ok(a == b),
        (Value::Float(a), Value::Float(b)) => Ok(a == b),
        (Value::Str(a), Value::Str(b)) => Ok(a == b),
        _ => Err(type_error(left.kind(), right)),
    }
}

/// `None` inside the result means the two cannot be ordered, as with `NaN`.
fn compare(left: &Value, right: &Value) -> Result<Option<Ordering>, EvalError> {
    match (left, right) {
        (Value::Int(a), Value::Int(b)) => Ok(Some(a.cmp(b))),
        (Value::Float(a), Value::Float(b)) => Ok(a.partial_cmp(b)),
        (Value::Str(a), Value::Str(b)) => Ok(Some(a.cmp(b))),
        (Value::Int(_) | Value::Float(_) | Value::Str(_), _) => Err(type_error(left.kind(), right)),
        _ => Err(type_error("integer, float or text", left)),
    }
}

fn add<'a>(left: Value<'a>, right: Value<'a>) -> Result<Value<'a>, EvalError> {
    match (&left, &right) {
        (Value::Int(a), Value::Int(b)) => {
            a.checked_add(*b).map(Value::Int).ok_or(EvalError::Overflow)
        }
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
        (Value::Str(a), Value::Str(b)) => Ok(Value::Str(Cow::Owned(format!("{a}{b}")))),
        (Value::Int(_) | Value::Float(_) | Value::Str(_), _) => {
            Err(type_error(left.kind(), &right))
        }
        _ => Err(type_error("integer, float or text", &left)),
    }
}

fn type_error(expected: &'static str, found: &Value) -> EvalError {
    EvalError::Type {
        expected,
        found: found.kind(),
    }
}

/// The top-level fields that expression `at` reads, added to `out`.
///
/// A binding re-runs only when one of these changes.
pub fn fields_read(exprs: &[Expr], at: ExprIdx, out: &mut Vec<FieldIdx>) {
    let Some(expr) = exprs.get(at.0 as usize) else {
        return;
    };
    match expr {
        Expr::Literal(_) => {}
        Expr::Not(operand) => fields_read(exprs, *operand, out),
        Expr::Binary(_, left, right) => {
            fields_read(exprs, *left, out);
            fields_read(exprs, *right, out);
        }
        Expr::Path { root, steps } => {
            if let Root::Field(field) = root
                && !out.contains(field)
            {
                out.push(*field);
            }
            for step in steps {
                if let Step::Index(index) = step {
                    fields_read(exprs, *index, out);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use cindra_ir::{ActionIdx, FieldTable};

    use super::*;

    /// A state with `n: 7`, `name: "ada"`, `on: true`, `none: None` and
    /// `list: [10, 20]`, as fields 0 to 4.
    struct Fixture;

    impl UiState for Fixture {
        fn table() -> FieldTable {
            FieldTable {
                structs: vec![],
                actions: vec![],
            }
        }

        fn read(&self, field: FieldIdx, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
            match (field.0, steps) {
                (0, []) => Ok(Value::Int(7)),
                (1, []) => Ok(Value::Str(Cow::Borrowed("ada"))),
                (2, []) => Ok(Value::Bool(true)),
                (3, []) => Ok(Value::None),
                (4, [StateStep::Index(i)]) => [10_i128, 20]
                    .get(*i)
                    .map(|n| Value::Int(*n))
                    .ok_or(StateError::OutOfRange),
                _ => Err(StateError::NoSuchField),
            }
        }

        fn call(&mut self, _: ActionIdx, _: &[Value<'static>]) -> Result<(), StateError> {
            Err(StateError::NoSuchAction)
        }

        fn take_changed(&mut self) -> Vec<FieldIdx> {
            vec![]
        }
    }

    fn field(n: u32) -> Expr {
        Expr::Path {
            root: Root::Field(FieldIdx(n)),
            steps: vec![],
        }
    }

    fn num(n: i64) -> Expr {
        Expr::Literal(Literal::Num(n))
    }

    fn text(s: &str) -> Expr {
        Expr::Literal(Literal::String(s.into()))
    }

    fn at(n: u32) -> ExprIdx {
        ExprIdx(n)
    }

    /// Evaluates the last expression of `exprs`.
    fn run(exprs: Vec<Expr>) -> Result<Value<'static>, EvalError> {
        let last = at(exprs.len() as u32 - 1);
        eval(&exprs, &Fixture, last).map(Value::into_owned)
    }

    fn binary(op: BinOp, left: Expr, right: Expr) -> Vec<Expr> {
        vec![left, right, Expr::Binary(op, at(0), at(1))]
    }

    #[test]
    fn reads_fields_and_literals() {
        assert_eq!(run(vec![field(0)]), Ok(Value::Int(7)));
        assert_eq!(run(vec![text("x")]), Ok(Value::Str("x".into())));
        assert_eq!(
            run(vec![Expr::Literal(Literal::Bool(false))]),
            Ok(Value::Bool(false))
        );
    }

    #[test]
    fn indexes_into_lists_with_an_expression() {
        // `list[position]`, where entry 0 gives the position.
        let item = |position: Expr| {
            vec![
                position,
                Expr::Path {
                    root: Root::Field(FieldIdx(4)),
                    steps: vec![Step::Index(at(0))],
                },
            ]
        };
        let out_of_range = Err(EvalError::State(StateError::OutOfRange));

        assert_eq!(run(item(num(1))), Ok(Value::Int(20)));
        assert_eq!(run(item(num(5))), out_of_range);
        assert_eq!(run(item(num(-1))), out_of_range);
        assert!(run(item(text("one"))).is_err());
    }

    #[test]
    fn not_needs_a_bool() {
        assert_eq!(
            run(vec![field(2), Expr::Not(at(0))]),
            Ok(Value::Bool(false))
        );
        assert_eq!(
            run(vec![field(0), Expr::Not(at(0))]),
            Err(EvalError::Type {
                expected: "bool",
                found: "integer"
            })
        );
    }

    #[test]
    fn and_or_skip_the_right_side() {
        // The right side is a type error, so evaluating it would fail.
        let bad = field(0);
        let false_literal = Expr::Literal(Literal::Bool(false));
        let and = binary(BinOp::And, false_literal.clone(), bad.clone());
        assert_eq!(run(and), Ok(Value::Bool(false)));
        let or = binary(BinOp::Or, field(2), bad.clone());
        assert_eq!(run(or), Ok(Value::Bool(true)));
        // When the left side does not settle it, the right side runs.
        let and = binary(BinOp::And, field(2), bad);
        assert!(run(and).is_err());
    }

    #[test]
    fn equality_and_none() {
        assert_eq!(
            run(binary(BinOp::Eq, field(0), num(7))),
            Ok(Value::Bool(true))
        );
        assert_eq!(
            run(binary(BinOp::NotEq, field(0), num(7))),
            Ok(Value::Bool(false))
        );
        assert_eq!(
            run(binary(BinOp::Eq, field(1), text("ada"))),
            Ok(Value::Bool(true))
        );
        // None equals nothing, and so differs from everything.
        assert_eq!(
            run(binary(BinOp::Eq, field(3), num(7))),
            Ok(Value::Bool(false))
        );
        assert_eq!(
            run(binary(BinOp::Eq, field(3), field(3))),
            Ok(Value::Bool(false))
        );
        assert_eq!(
            run(binary(BinOp::NotEq, field(3), num(7))),
            Ok(Value::Bool(true))
        );
        // Different kinds are an error, not false.
        assert!(run(binary(BinOp::Eq, field(0), text("7"))).is_err());
    }

    #[test]
    fn ordering() {
        let check = |op, a, b| run(binary(op, num(a), num(b)));
        assert_eq!(check(BinOp::Lt, 1, 2), Ok(Value::Bool(true)));
        assert_eq!(check(BinOp::Lt, 2, 2), Ok(Value::Bool(false)));
        assert_eq!(check(BinOp::LtEq, 2, 2), Ok(Value::Bool(true)));
        assert_eq!(check(BinOp::Gt, 3, 2), Ok(Value::Bool(true)));
        assert_eq!(check(BinOp::GtEq, 1, 2), Ok(Value::Bool(false)));
        assert_eq!(
            run(binary(BinOp::Lt, text("a"), text("b"))),
            Ok(Value::Bool(true))
        );
    }

    #[test]
    fn plus_adds_numbers_and_joins_text() {
        assert_eq!(
            run(binary(BinOp::Plus, field(0), num(1))),
            Ok(Value::Int(8))
        );
        assert_eq!(
            run(binary(BinOp::Plus, field(1), text("!"))),
            Ok(Value::Str("ada!".into()))
        );
        assert!(run(binary(BinOp::Plus, field(1), num(1))).is_err());
        assert_eq!(
            run(binary(BinOp::Plus, num(i64::MAX), num(1))),
            Ok(Value::Int(i128::from(i64::MAX) + 1)),
            "values are wider than literals, so this still fits"
        );
    }

    #[test]
    fn loop_variables_are_not_supported_yet() {
        let local = Expr::Path {
            root: Root::Local(cindra_ir::LocalIdx(0)),
            steps: vec![],
        };
        assert_eq!(
            run(vec![local]),
            Err(EvalError::Unsupported("loop variables"))
        );
    }

    #[test]
    fn missing_expression_is_an_error() {
        assert_eq!(eval(&[], &Fixture, at(0)), Err(EvalError::BadIndex));
    }

    #[test]
    fn collects_the_fields_an_expression_reads() {
        let exprs = vec![
            field(2),
            field(0),
            Expr::Binary(BinOp::Eq, at(0), at(1)),
            Expr::Path {
                root: Root::Field(FieldIdx(4)),
                steps: vec![Step::Index(at(1))],
            },
            Expr::Binary(BinOp::And, at(2), at(3)),
        ];
        let mut out = Vec::new();
        fields_read(&exprs, at(4), &mut out);
        out.sort_by_key(|f| f.0);
        assert_eq!(out, vec![FieldIdx(0), FieldIdx(2), FieldIdx(4)]);
    }
}
