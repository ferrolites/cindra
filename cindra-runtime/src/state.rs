//! How the runtime reads and calls app data. `#[derive(UiState)]` implements it; see
//! [`reflect`](crate::reflect).

use std::borrow::Cow;
use std::fmt;

use cindra_ir::{ActionIdx, FieldIdx, FieldTable};

use crate::rich::RichText;

/// What an expression produces.
#[derive(Clone, Debug, PartialEq)]
pub enum Value<'a> {
    None,
    Bool(bool),
    /// Any integer type, wide enough for `u64` and `i64`.
    Int(i128),
    Float(f64),
    Str(Cow<'a, str>),
    /// Can be shown, and nothing else.
    Rich(Cow<'a, RichText>),
}

impl Value<'_> {
    /// A copy that no longer borrows from the app. Needed to hold an argument
    /// while the action that receives it changes the app.
    pub fn into_owned(self) -> Value<'static> {
        match self {
            Value::None => Value::None,
            Value::Bool(b) => Value::Bool(b),
            Value::Int(i) => Value::Int(i),
            Value::Float(f) => Value::Float(f),
            Value::Str(s) => Value::Str(Cow::Owned(s.into_owned())),
            Value::Rich(text) => Value::Rich(Cow::Owned(text.into_owned())),
        }
    }

    /// The kind of value, for error messages.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::None => "none",
            Value::Bool(_) => "bool",
            Value::Int(_) => "integer",
            Value::Float(_) => "float",
            Value::Str(_) => "text",
            Value::Rich(_) => "rich text",
        }
    }
}

/// How a value reads when shown as text. `None` shows as nothing.
impl fmt::Display for Value<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::None => Ok(()),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Str(s) => f.write_str(s),
            Value::Rich(text) => f.write_str(text.as_str()),
        }
    }
}

/// One move along a path through the app's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateStep {
    Field(FieldIdx),
    Index(usize),
}

/// Why the app could not answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    NoSuchField,
    OutOfRange,
    NoSuchAction,
    BadArguments,
}

/// What an app must offer the runtime.
pub trait UiState {
    /// Describes the app's data. Modules are checked against it.
    fn table() -> FieldTable
    where
        Self: Sized;

    /// Reads the value at `field`, then along `steps`.
    fn read(&self, field: FieldIdx, steps: &[StateStep]) -> Result<Value<'_>, StateError>;

    /// How many items the list at `field`, then along `steps`, holds.
    ///
    /// Apps with no lists need not write this.
    fn len(&self, _field: FieldIdx, _steps: &[StateStep]) -> Result<usize, StateError> {
        Err(StateError::NoSuchField)
    }

    /// Writes the value at `field`, then along `steps`, as `x-model` does when
    /// the user types. Report the field from [`take_changed`](Self::take_changed)
    /// as for any other change.
    ///
    /// Apps with no inputs need not write this.
    fn set(
        &mut self,
        _field: FieldIdx,
        _steps: &[StateStep],
        _value: Value<'static>,
    ) -> Result<(), StateError> {
        Err(StateError::NoSuchField)
    }

    /// Runs an action with its arguments.
    fn call(&mut self, action: ActionIdx, args: &[Value<'static>]) -> Result<(), StateError>;

    /// The top-level fields changed since the last call.
    fn take_changed(&mut self) -> Vec<FieldIdx>;

    /// A hash of a top-level field, compared after each action. `None` leaves change
    /// reporting to [`take_changed`](Self::take_changed).
    fn fingerprint(&self, _field: FieldIdx) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn into_owned_keeps_the_value() {
        let text = String::from("hi");
        let borrowed = Value::Str(Cow::Borrowed(text.as_str()));
        assert_eq!(borrowed.clone().into_owned(), borrowed);
        assert_eq!(Value::Int(3).into_owned(), Value::Int(3));
    }
}
