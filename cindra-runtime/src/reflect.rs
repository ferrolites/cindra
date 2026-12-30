//! Traits behind `#[derive(UiState)]` and `#[ui_actions]`.
//!
//! [`UiField`] is anything a field can hold. A type that is a [`UiStruct`] and has
//! [`UiActions`] implements [`UiState`].
//!
//! Changes are found by comparing a hash of each top-level field after an action.
//! Wrap long lists in [`Tracked`] so they are not hashed.

use std::any::TypeId;
use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};

use cindra_ir::{ActionDef, ActionIdx, FieldDef, FieldIdx, FieldTable, StructDef, StructIdx, Type};

use crate::rich::RichText;
use crate::state::{StateError, StateStep, UiState, Value};

/// Collects the structs of an app into a [`FieldTable`], the root first and each
/// other one when it is first met. The compiler walks the source in the same
/// order, so both arrive at the same table.
#[derive(Default)]
pub struct TableBuilder {
    structs: Vec<Option<StructDef>>,
    known: HashMap<TypeId, u32>,
}

impl TableBuilder {
    /// The type of a struct field, adding the struct to the table if new.
    pub fn structure<T: UiStruct>(&mut self) -> Type {
        let id = TypeId::of::<T>();
        if let Some(&at) = self.known.get(&id) {
            return Type::Struct(StructIdx(at));
        }
        let at = self.structs.len() as u32;
        // Its place is taken before its fields are read, so a struct that
        // contains itself through a list ends.
        self.known.insert(id, at);
        self.structs.push(None);
        let fields = T::fields(self);
        self.structs[at as usize] = Some(StructDef {
            name: T::NAME.to_string(),
            fields,
        });
        Type::Struct(StructIdx(at))
    }
}

/// Anything that can be a field of the app, or sit inside one.
pub trait UiField {
    /// How the field table describes it.
    fn ty(table: &mut TableBuilder) -> Type;

    /// The value at `steps` from here.
    fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError>;

    /// The length of the list at `steps` from here.
    fn len(&self, _steps: &[StateStep]) -> Result<usize, StateError> {
        Err(StateError::NoSuchField)
    }

    /// Writes the value at `steps` from here.
    fn set(&mut self, _steps: &[StateStep], _value: Value<'static>) -> Result<(), StateError> {
        Err(StateError::NoSuchField)
    }

    /// Feeds everything that can be read from here into `hasher`.
    fn fingerprint(&self, hasher: &mut DefaultHasher);
}

/// A struct with `#[derive(UiState)]`. Fields are numbered in the order written,
/// leaving out those marked `#[ui(skip)]`.
pub trait UiStruct: 'static {
    /// The Rust name of the struct.
    const NAME: &'static str;

    /// Describes the fields.
    fn fields(table: &mut TableBuilder) -> Vec<FieldDef>;

    /// Reads field `field`, then `steps`.
    fn read_field(&self, field: u32, steps: &[StateStep]) -> Result<Value<'_>, StateError>;

    /// The length of the list at field `field`, then `steps`.
    fn field_len(&self, field: u32, steps: &[StateStep]) -> Result<usize, StateError>;

    /// Writes at field `field`, then `steps`.
    fn set_field(
        &mut self,
        field: u32,
        steps: &[StateStep],
        value: Value<'static>,
    ) -> Result<(), StateError>;

    /// Feeds field `field` into `hasher`. False if there is no such field.
    fn field_fingerprint(&self, field: u32, hasher: &mut DefaultHasher) -> bool;
}

/// The methods of an `#[ui_actions]` block.
pub trait UiActions {
    /// Describes them, in the order written.
    fn actions(table: &mut TableBuilder) -> Vec<ActionDef>;

    /// Runs one.
    fn call_action(&mut self, action: u32, args: &[Value<'static>]) -> Result<(), StateError>;
}

impl<T: UiStruct + UiActions> UiState for T {
    fn table() -> FieldTable {
        let mut builder = TableBuilder::default();
        builder.structure::<T>();
        let actions = T::actions(&mut builder);
        FieldTable {
            structs: builder.structs.into_iter().flatten().collect(),
            actions,
        }
    }

    fn read(&self, field: FieldIdx, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        self.read_field(field.0, steps)
    }

    fn len(&self, field: FieldIdx, steps: &[StateStep]) -> Result<usize, StateError> {
        self.field_len(field.0, steps)
    }

    fn set(
        &mut self,
        field: FieldIdx,
        steps: &[StateStep],
        value: Value<'static>,
    ) -> Result<(), StateError> {
        self.set_field(field.0, steps, value)
    }

    fn call(&mut self, action: ActionIdx, args: &[Value<'static>]) -> Result<(), StateError> {
        self.call_action(action.0, args)
    }

    /// Nothing is recorded as it happens; changes are found by fingerprint.
    fn take_changed(&mut self) -> Vec<FieldIdx> {
        Vec::new()
    }

    fn fingerprint(&self, field: FieldIdx) -> Option<u64> {
        let mut hasher = DefaultHasher::new();
        self.field_fingerprint(field.0, &mut hasher)
            .then(|| hasher.finish())
    }
}

/// A value read from an action's argument.
pub trait FromValue: Sized {
    /// `BadArguments` if `value` is the wrong kind or out of range.
    fn from_value(value: &Value<'static>) -> Result<Self, StateError>;
}

macro_rules! integers {
    ($($int:ty: $signed:literal),*) => {$(
        impl UiField for $int {
            fn ty(_: &mut TableBuilder) -> Type {
                // `usize` is described by the widest size, so a table does not
                // differ between machines.
                let bits = if stringify!($int).ends_with("size") {
                    64
                } else {
                    <$int>::BITS as u8
                };
                Type::Int { signed: $signed, bits }
            }

            fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
                leaf(steps, Value::Int(*self as i128))
            }

            fn fingerprint(&self, hasher: &mut DefaultHasher) {
                self.hash(hasher);
            }
        }

        impl FromValue for $int {
            fn from_value(value: &Value<'static>) -> Result<Self, StateError> {
                match value {
                    Value::Int(n) => <$int>::try_from(*n).map_err(|_| StateError::BadArguments),
                    _ => Err(StateError::BadArguments),
                }
            }
        }
    )*};
}

integers!(
    u8: false, u16: false, u32: false, u64: false, usize: false,
    i8: true, i16: true, i32: true, i64: true, isize: true
);

/// The end of a path: there is nothing further to step into.
fn leaf<'a>(steps: &[StateStep], value: Value<'a>) -> Result<Value<'a>, StateError> {
    if steps.is_empty() {
        Ok(value)
    } else {
        Err(StateError::NoSuchField)
    }
}

macro_rules! floats {
    ($($float:ty),*) => {$(
        impl UiField for $float {
            fn ty(_: &mut TableBuilder) -> Type {
                Type::Float
            }

            fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
                leaf(steps, Value::Float(f64::from(*self)))
            }

            fn fingerprint(&self, hasher: &mut DefaultHasher) {
                self.to_bits().hash(hasher);
            }
        }

        impl FromValue for $float {
            fn from_value(value: &Value<'static>) -> Result<Self, StateError> {
                match value {
                    Value::Float(x) => Ok(*x as $float),
                    _ => Err(StateError::BadArguments),
                }
            }
        }
    )*};
}

floats!(f32, f64);

impl UiField for bool {
    fn ty(_: &mut TableBuilder) -> Type {
        Type::Bool
    }

    fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        leaf(steps, Value::Bool(*self))
    }

    /// A checkbox's `x-model` writes here.
    fn set(&mut self, steps: &[StateStep], value: Value<'static>) -> Result<(), StateError> {
        if !steps.is_empty() {
            return Err(StateError::NoSuchField);
        }
        *self = bool::from_value(&value)?;
        Ok(())
    }

    fn fingerprint(&self, hasher: &mut DefaultHasher) {
        self.hash(hasher);
    }
}

impl FromValue for bool {
    fn from_value(value: &Value<'static>) -> Result<Self, StateError> {
        match value {
            Value::Bool(b) => Ok(*b),
            _ => Err(StateError::BadArguments),
        }
    }
}

impl UiField for String {
    fn ty(_: &mut TableBuilder) -> Type {
        Type::Str
    }

    fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        leaf(steps, Value::Str(self.as_str().into()))
    }

    fn set(&mut self, steps: &[StateStep], value: Value<'static>) -> Result<(), StateError> {
        if !steps.is_empty() {
            return Err(StateError::NoSuchField);
        }
        *self = String::from_value(&value)?;
        Ok(())
    }

    fn fingerprint(&self, hasher: &mut DefaultHasher) {
        self.hash(hasher);
    }
}

/// Markup can show it but not write it.
impl UiField for RichText {
    fn ty(_: &mut TableBuilder) -> Type {
        Type::RichText
    }

    fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        leaf(steps, Value::Rich(Cow::Borrowed(self)))
    }

    fn fingerprint(&self, hasher: &mut DefaultHasher) {
        self.hash(hasher);
    }
}

impl FromValue for String {
    fn from_value(value: &Value<'static>) -> Result<Self, StateError> {
        match value {
            Value::Str(s) => Ok(s.to_string()),
            _ => Err(StateError::BadArguments),
        }
    }
}

impl<T: UiField> UiField for Option<T> {
    fn ty(table: &mut TableBuilder) -> Type {
        Type::Option(Box::new(T::ty(table)))
    }

    /// Anything under `None` reads as `None`.
    fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        match self {
            Some(inside) => inside.read(steps),
            None => Ok(Value::None),
        }
    }

    fn fingerprint(&self, hasher: &mut DefaultHasher) {
        self.is_some().hash(hasher);
        if let Some(inside) = self {
            inside.fingerprint(hasher);
        }
    }
}

impl<T: UiField> UiField for Vec<T> {
    fn ty(table: &mut TableBuilder) -> Type {
        Type::List(Box::new(T::ty(table)))
    }

    fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        match steps {
            [StateStep::Index(at), rest @ ..] => {
                self.get(*at).ok_or(StateError::OutOfRange)?.read(rest)
            }
            _ => Err(StateError::NoSuchField),
        }
    }

    fn len(&self, steps: &[StateStep]) -> Result<usize, StateError> {
        match steps {
            [] => Ok(self.len()),
            [StateStep::Index(at), rest @ ..] => {
                self.get(*at).ok_or(StateError::OutOfRange)?.len(rest)
            }
            _ => Err(StateError::NoSuchField),
        }
    }

    fn set(&mut self, steps: &[StateStep], value: Value<'static>) -> Result<(), StateError> {
        match steps {
            [StateStep::Index(at), rest @ ..] => self
                .get_mut(*at)
                .ok_or(StateError::OutOfRange)?
                .set(rest, value),
            _ => Err(StateError::NoSuchField),
        }
    }

    fn fingerprint(&self, hasher: &mut DefaultHasher) {
        self.len().hash(hasher);
        for item in self {
            item.fingerprint(hasher);
        }
    }
}

/// Each new or borrowed-to-change value gets a number no other has had.
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// Wraps a large field, usually a long list, so that changes to it are cheap to
/// notice.
///
/// After each event Cindra works out which fields changed. For a plain field it
/// reads the whole value, which is slow for thousands of items. `Tracked` records
/// that it was changed instead.
///
/// Use it like the value inside:
///
/// ```
/// use cindra_runtime::reflect::Tracked;
///
/// let mut todos: Tracked<Vec<String>> = Tracked::default();
/// todos.push("Write docs".into());
/// assert_eq!(todos.len(), 1);
///
/// // Replacing it all:
/// todos = Tracked::new(vec!["Ship".into()]);
/// assert_eq!(todos[0], "Ship");
/// ```
///
/// In HTML it is also the value inside: `x-for="todo in todos"`.
///
/// Any mutable borrow counts as a change, even if nothing is modified. Read with
/// `iter()` rather than `iter_mut()` when you are only looking.
#[derive(Clone, Debug)]
pub struct Tracked<T> {
    value: T,
    generation: u64,
}

impl<T> Tracked<T> {
    /// Wraps a value.
    pub fn new(value: T) -> Self {
        Self {
            value,
            generation: next_generation(),
        }
    }
}

impl<T: Default> Default for Tracked<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> From<T> for Tracked<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T> Deref for Tracked<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for Tracked<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.generation = next_generation();
        &mut self.value
    }
}

impl<T: UiField> UiField for Tracked<T> {
    fn ty(table: &mut TableBuilder) -> Type {
        T::ty(table)
    }

    fn read(&self, steps: &[StateStep]) -> Result<Value<'_>, StateError> {
        self.value.read(steps)
    }

    fn len(&self, steps: &[StateStep]) -> Result<usize, StateError> {
        self.value.len(steps)
    }

    fn set(&mut self, steps: &[StateStep], value: Value<'static>) -> Result<(), StateError> {
        self.generation = next_generation();
        self.value.set(steps, value)
    }

    fn fingerprint(&self, hasher: &mut DefaultHasher) {
        self.generation.hash(hasher);
    }
}
