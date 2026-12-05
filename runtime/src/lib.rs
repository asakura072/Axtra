#[path = "../../src/abi.rs"]
mod abi;
mod array;
mod bounded_decimal;
mod cli;
#[cfg(all(any(windows, target_os = "linux", target_os = "macos"), not(feature = "interpreter")))]
mod dll;
mod fixed;
mod fixed_math;
mod gui;
#[cfg(feature = "interpreter")]
pub mod interpreter;
mod literal;
mod mathematics;
mod math_domains;
#[cfg(feature = "interpreter")]
use math_domains::*;
mod number;
mod output;
#[cfg(not(feature = "interpreter"))]
#[path = "../../src/pattern_entries.rs"]
mod pattern_entries;
mod pointer;
mod random;
#[path = "../../src/random_seed.rs"]
mod random_seed;
mod standard;
mod text;
mod width_decimal;
#[cfg(windows)]
mod windows_loader;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod system;
#[cfg(windows)]
mod windows_console;

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;

use num_bigint::BigInt;
use num_traits::{One, ToPrimitive, Zero};

use abi::*;
use fixed::Fixed;
use number::{Number, Ratio};

type Handle = u64;
type FaultResult<T> = Result<T, Fault>;
type ArrayParts<'a> = (&'a Rc<Vec<Handle>>, Option<usize>, Handle);
const FALSE_HANDLE: Handle = u64::MAX - 1;
const TRUE_HANDLE: Handle = u64::MAX;

enum MathOperation {
    Unary(fn(f64) -> f64),
    Binary(fn(f64, f64) -> f64),
}

// Link the formatter where a math value is constructed. The generic output
// path only needs this pointer, even when it is formatting a mixed array.
#[derive(Clone)]
struct Displayable<T> {
    value: T,
    display: fn(&T) -> String,
}

impl<T> Displayable<T> {
    fn new(value: T, display: fn(&T) -> String) -> Self {
        Self { value, display }
    }

    fn text(&self) -> String {
        (self.display)(&self.value)
    }
}

#[derive(Clone)]
enum Value {
    Number(Number),
    BoundedDecimal(bounded_decimal::Decimal),
    WidthDecimal(width_decimal::Decimal),
    Symbolic(Displayable<mathematics::Symbolic>),
    MathCondition(Displayable<symplex::prelude::BoolEx>),
    MathSet(Displayable<symplex::prelude::SetEx>),
    Distribution(Displayable<symplex::stats::Distribution>),
    Gui(usize),
    Text(Rc<str>),
    Bool(bool),
    Pointer(usize),
    Char(char),
    Cli(Rc<cli::ParsedArgs>),
    Random(Rc<std::cell::RefCell<random::Stream>>),
    Weights(Rc<random::Weights>),
    Pattern(Rc<text::Pattern>),
    Array {
        values: Rc<Vec<Handle>>,
        bound: Option<usize>,
        zero: Handle,
    },
    Object {
        kind: Rc<str>,
        fields: Rc<Vec<(Rc<str>, Handle)>>,
    },
    Enum {
        kind: Rc<str>,
        value: Handle,
    },
}

struct Fault {
    kind: &'static str,
    message: String,
}

impl Fault {
    fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl From<String> for Fault {
    fn from(message: String) -> Self {
        let kind = match message.as_str() {
            "division by zero" => "DivisionByZero",
            "integer overflow" | "fixed decimal overflow" => "OverflowError",
            _ => "ValueError",
        };
        Self { kind, message }
    }
}

struct Booleans {
    false_value: Value,
    true_value: Value,
}

impl Default for Booleans {
    fn default() -> Self {
        Self {
            false_value: Value::Bool(false),
            true_value: Value::Bool(true),
        }
    }
}

#[derive(Default)]
struct State {
    values: Vec<Option<Value>>,
    roots: Vec<Vec<Handle>>,
    depth: usize,
    regions: pointer::Regions,
    pending: Option<Fault>,
    symbolic_context: std::cell::RefCell<Option<symplex::prelude::Context>>,
    gui: Option<Box<dyn std::any::Any>>,
    input: VecDeque<String>,
    process_args: cli::ProcessArgs,
    cli_schemas: Option<std::collections::HashMap<(usize, usize), Rc<cli::Schema>>>,
    byte_cache: std::cell::RefCell<Option<standard::ByteCache>>,
    booleans: Booleans,
    default_random: Option<random::Stream>,
}

struct RuntimeCell(std::cell::UnsafeCell<Option<State>>);

// The main thread owns this state. Spawned workers use independent states.
unsafe impl Sync for RuntimeCell {}

static RUNTIME: RuntimeCell = RuntimeCell(std::cell::UnsafeCell::new(None));

#[inline(always)]
fn runtime() -> &'static mut State {
    let worker = standard::worker_state();
    // The main state belongs to the main thread. Each worker registers its
    // own state before running any generated Axtra instructions.
    unsafe {
        if let Some(state) = worker.as_mut() {
            return state;
        }
        let slot = &mut *RUNTIME.0.get();
        if slot.is_none() {
            *slot = Some(State::default());
        }
        slot.as_mut().expect("runtime state is initialized")
    }
}

impl State {
    fn exact_integer(&self, id: Handle) -> FaultResult<&BigInt> {
        match self.value(id) {
            Some(Value::Number(Number::Exact(value, INTEGER))) => Ok(&value.num),
            _ => Err(Fault::new("ValueError", "expected an Integer")),
        }
    }

    fn allocate_integer(&mut self, value: BigInt) -> Handle {
        self.allocate(Value::Number(Number::Exact(Ratio::int(value), INTEGER)))
    }

    fn native_real(&self, id: Handle) -> FaultResult<(f64, u32)> {
        match self.value(id) {
            Some(Value::Number(Number::Float(value, ty))) if native_real(*ty) => Ok((*value, *ty)),
            _ => Err(Fault::new("ValueError", "expected a native real")),
        }
    }

    fn fixed(&self, id: Handle) -> FaultResult<Fixed> {
        match self.value(id) {
            Some(Value::Number(Number::Fixed(n))) => Ok(*n),
            _ => Err(Fault::new("ValueError", "expected a fixed-width integer")),
        }
    }

    fn allocate(&mut self, value: Value) -> Handle {
        if let Value::Bool(flag) = value {
            return if flag { TRUE_HANDLE } else { FALSE_HANDLE };
        }
        self.values.push(Some(value));
        self.values.len() as Handle
    }

    fn value(&self, id: Handle) -> Option<&Value> {
        match id {
            0 => return None,
            FALSE_HANDLE => return Some(&self.booleans.false_value),
            TRUE_HANDLE => return Some(&self.booleans.true_value),
            _ => {}
        }
        self.values.get(id as usize - 1)?.as_ref()
    }

    fn free_array(&mut self, id: Handle) -> FaultResult<Handle> {
        if id == 0 {
            return Ok(0);
        }
        let entry = self.values.get_mut((id - 1) as usize);
        let Some(entry) = entry else {
            return Err(Fault::new("ValueError", "free expects a live array"));
        };
        let Some(Value::Array { values, .. }) = entry.as_ref() else {
            return Err(Fault::new("ValueError", "free expects a live array"));
        };
        let cache = self.byte_cache.get_mut();
        if cache.as_ref().is_some_and(|cache| cache.has_storage(values)) {
            *cache = None;
        }
        *entry = None;
        Ok(0)
    }

    fn number(&self, id: Handle) -> FaultResult<Number> {
        match self.value(id) {
            Some(Value::Number(n)) => Ok(n.clone()),
            Some(Value::Bool(b)) => Ok(Number::Exact(Ratio::int(u8::from(*b)), I32)),
            Some(Value::Char(c)) => Ok(Number::Exact(Ratio::int(*c as u32), U8 + 2)),
            Some(Value::Enum { value, .. }) => self.number(*value),
            _ => Err(Fault::new("ValueError", "expected a number")),
        }
    }

    fn word(&self, id: Handle) -> FaultResult<Cow<'_, str>> {
        match self.value(id) {
            Some(Value::Text(t)) => Ok(Cow::Borrowed(t)),
            Some(Value::Char(c)) => Ok(Cow::Owned(c.to_string())),
            None => Ok(Cow::Borrowed("")),
            _ => Err(Fault::new("ValueError", "expected a string")),
        }
    }

    fn truth(&self, id: Handle) -> bool {
        match self.value(id) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => {
                n.compare(&Number::Exact(Ratio::int(0), I32)) != Some(Ordering::Equal)
            }
            Some(Value::BoundedDecimal(value)) => !value.is_zero(),
            Some(Value::WidthDecimal(value)) => !value.coefficient.is_zero(),
            Some(Value::Char(c)) => *c != '\0',
            Some(Value::Text(t)) => !t.is_empty(),
            Some(Value::Array { values, .. }) => !values.is_empty(),
            Some(_) => true,
            None => false,
        }
    }

    fn compare(&self, a: Handle, b: Handle) -> Option<Ordering> {
        match (self.value(a), self.value(b)) {
            (Some(Value::Number(a)), Some(Value::Number(b))) => a.compare(b),
            (Some(Value::BoundedDecimal(a)), Some(Value::BoundedDecimal(b))) => Some(a.compare(*b)),
            (Some(Value::WidthDecimal(a)), Some(Value::WidthDecimal(b))) => Some(a.compare(b)),
            (Some(Value::Enum { kind: x, value: a }), Some(Value::Enum { kind: y, value: b }))
                if x == y =>
            {
                self.compare(*a, *b)
            }
            _ => self.compare_scalar(a, b),
        }
    }

    fn compare_scalar(&self, a: Handle, b: Handle) -> Option<Ordering> {
        match (self.value(a), self.value(b)) {
            (Some(Value::Text(a)), Some(Value::Text(b))) => Some(a.cmp(b)),
            (Some(Value::Char(a)), Some(Value::Char(b))) => Some(a.cmp(b)),
            (Some(Value::Bool(a)), Some(Value::Bool(b))) => Some(a.cmp(b)),
            _ => None,
        }
    }

    fn compare_fixed(&self, a: Handle, b: Handle) -> Option<Ordering> {
        let (a, b) = (self.fixed(a).ok()?, self.fixed(b).ok()?);
        let negative = |n: Fixed| n.signed() && (n.bits as i128) < 0;
        Some(
            negative(b)
                .cmp(&negative(a))
                .then_with(|| a.bits.cmp(&b.bits)),
        )
    }

    fn comparison(&mut self, op: &str, order: Option<Ordering>, both_present: bool) -> Handle {
        let result = match op {
            "==" => order == Some(Ordering::Equal),
            "!=" => both_present && order != Some(Ordering::Equal),
            "<" => order == Some(Ordering::Less),
            "<=" => matches!(order, Some(Ordering::Less | Ordering::Equal)),
            ">" => order == Some(Ordering::Greater),
            _ => matches!(order, Some(Ordering::Greater | Ordering::Equal)),
        };
        self.allocate(Value::Bool(result))
    }

    fn boolean(&self, id: Handle) -> bool {
        matches!(self.value(id), Some(Value::Bool(true)))
    }

    fn display(&self, id: Handle, spec: &str) -> FaultResult<String> {
        let value = self.value(id);
        let debug = spec == "?";
        if let Some(text) = display_scalar(value, debug) {
            return Ok(text);
        }
        let places = format_places(spec);
        let text = match value.unwrap() {
            Value::Number(n) => n.display(places),
            Value::BoundedDecimal(n) => n.display(places),
            Value::WidthDecimal(n) => n.display(places),
            Value::Symbolic(expression) => expression.text(),
            Value::MathCondition(condition) => condition.text(),
            Value::MathSet(set) => set.text(),
            Value::Distribution(distribution) => distribution.text(),
            Value::Gui(_) => "<Component>".into(),
            Value::Array { values, .. } => {
                self.display_array(values, |state, value| state.display(value, "?"))?
            }
            Value::Object { fields, .. } if debug => {
                let mut output = Vec::new();
                for (name, id) in fields.iter() {
                    output.push(format!("{name}: {}", self.display(*id, "?")?));
                }
                if output.is_empty() {
                    "{}".into()
                } else {
                    format!("{{ {} }}", output.join(", "))
                }
            }
            Value::Object { .. } => {
                return Err(Fault::new("ValueError", "a struct needs :? or to_str()"));
            }
            Value::Enum { value, .. } => self.display(*value, "")?,
            Value::Random(_) => "<Rng>".into(),
            Value::Weights(_) => "<WeightedSampler>".into(),
            Value::Pattern(_) => "<Pattern>".into(),
            Value::Cli(_) => {
                return Err(Fault::new(
                    "ValueError",
                    "format the fields of a parsed argument result",
                ));
            }
            _ => unreachable!("scalar already formatted"),
        };
        Ok(text)
    }

    fn literal(&mut self, text: &str, context: u64) -> FaultResult<Handle> {
        let (ty, prec) = number::context(context);
        let value = match ty {
            STR => Value::Text(text.into()),
            BOOL => Value::Bool(
                literal::boolean_text(text)
                    .ok_or_else(|| Fault::new("ValueError", "expected true or false"))?,
            ),
            CHAR => {
                let mut chars = text.chars();
                let c = chars
                    .next()
                    .filter(|_| chars.next().is_none())
                    .ok_or_else(|| Fault::new("ValueError", "expected one character"))?;
                Value::Char(c)
            }
            ty if bounded_decimal(ty) && parameter_width(ty).is_some() => Value::WidthDecimal(
                width_decimal::Decimal::literal(text, ty).map_err(str::to_owned)?,
            ),
            ty if bounded_decimal(ty) => Value::BoundedDecimal(
                bounded_decimal::Decimal::literal(text, ty).map_err(str::to_owned)?
            ),
            _ => Value::Number(number::read_number(text, ty, prec)?),
        };
        Ok(self.allocate(value))
    }

    fn cast(&mut self, a: Handle, context: u64) -> FaultResult<Handle> {
        if a == 0 {
            return Ok(0);
        }
        let (ty, prec) = number::context(context);
        if ty == ANY {
            return Ok(a);
        }
        let value = self.value(a).unwrap();
        if bounded_decimal(ty) || matches!(value, Value::BoundedDecimal(_) | Value::WidthDecimal(_)) && numeric(ty) {
            return self.cast_bounded_decimal(a, context);
        }
        if ty == STR {
            if matches!(value, Value::Text(_)) {
                return Ok(a);
            }
            return Ok(self.allocate(Value::Text(self.display(a, "")?.into())));
        }
        if let Value::Text(text) = value {
            return self.literal(&text.clone(), context);
        }
        if ty == BOOL {
            return Ok(self.allocate(Value::Bool(self.truth(a))));
        }
        if ty == CHAR {
            if matches!(value, Value::Char(_)) {
                return Ok(a);
            }
            let c = self
                .number(a)?
                .integer()?
                .to_u32()
                .and_then(char::from_u32)
                .ok_or_else(|| Fault::new("ValueError", "value is not a Unicode scalar"))?;
            return Ok(self.allocate(Value::Char(c)));
        }
        if ty == INTEGER && let Value::Number(Number::Exact(ratio, _)) = value {
            let integer = ratio.trunc();
            return Ok(self.allocate_integer(integer));
        }
        Ok(self.allocate(Value::Number(number::cast(self.number(a)?, ty, prec)?)))
    }

    fn binary(&mut self, op: &str, a: Handle, b: Handle, context: u64) -> FaultResult<Handle> {
        if matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=") {
            return Ok(self.comparison(op, self.compare(a, b), a != 0 && b != 0));
        }
        let (ty, prec) = number::context(context);
        if a == 0 || b == 0 {
            return Ok(0);
        }
        let value = match (self.value(a), self.value(b)) {
            (Some(Value::Number(a)), Some(Value::Number(b))) => number::binary(op, a, b, ty, prec),
            _ => number::binary(op, &self.number(a)?, &self.number(b)?, ty, prec),
        }?;
        Ok(self.allocate(Value::Number(value)))
    }

    fn bounded_decimal(&self, id: Handle) -> FaultResult<bounded_decimal::Decimal> {
        if let Some(Value::BoundedDecimal(value)) = self.value(id) {
            Ok(*value)
        } else {
            Err(Fault::new("ValueError", "expected a fixed decimal"))
        }
    }

    fn cast_bounded_decimal(&mut self, id: Handle, context: u64) -> FaultResult<Handle> {
        use bounded_decimal::Decimal;
        if id == 0 {
            return Ok(0);
        }
        let (ty, precision) = number::context(context);
        let value = self.value(id).ok_or_else(|| Fault::new("ValueError", "invalid decimal operand"))?;
        if bounded_decimal(ty) && parameter_width(ty).is_some() {
            use width_decimal::Decimal;
            let decimal = match value {
                Value::WidthDecimal(value) => Decimal::new(value.coefficient.clone(), value.scale, ty),
                Value::BoundedDecimal(value) => {
                    let (coefficient, scale) = value.parts();
                    Decimal::new(coefficient.into(), scale, ty)
                }
                Value::Number(value) if integer_width(value.ty()).is_some() => {
                    Decimal::new(value.integer()?, 0, ty)
                }
                Value::Text(text) => Decimal::literal(text, ty),
                _ => return Err(Fault::new("ValueError", "expected a fixed decimal, integer or base-ten string")),
            }.map_err(str::to_owned)?;
            return Ok(self.allocate(Value::WidthDecimal(decimal)));
        }
        if bounded_decimal(ty) {
            let decimal = match value {
                Value::BoundedDecimal(value) => value.convert(ty),
                Value::Number(Number::Fixed(value)) => {
                    let coefficient = if value.signed() {
                        value.bits as i128
                    } else {
                        i128::try_from(value.bits).map_err(|_| "fixed decimal overflow".to_owned())?
                    };
                    Decimal::from_integer(coefficient, ty)
                }
                Value::Text(text) => Decimal::literal(text, ty),
                Value::WidthDecimal(value) => value.coefficient.to_i128()
                    .ok_or("fixed decimal overflow")
                    .and_then(|coefficient| Decimal::from_parts(coefficient, value.scale, ty)),
                Value::Number(value) if integer_width(value.ty()).is_some() => value.integer()?
                    .to_i128().ok_or("fixed decimal overflow")
                    .and_then(|coefficient| Decimal::from_integer(coefficient, ty)),
                _ => return Err(Fault::new("ValueError", "expected a fixed decimal, integer or base-ten string")),
            }.map_err(str::to_owned)?;
            return Ok(self.allocate(Value::BoundedDecimal(decimal)));
        }

        if let Value::WidthDecimal(value) = value {
            let value = if ty == STR {
                Value::Text(value.display(None).into())
            } else {
                Value::Number(number::coerce(value.ratio(), ty, precision)?)
            };
            return Ok(self.allocate(value));
        }

        let decimal = self.bounded_decimal(id)?;
        let value = match ty {
            STR => Value::Text(decimal.display(None).into()),
            R32 => Value::Number(Number::Float(f64::from(decimal.display(None).parse::<f32>().unwrap()), R32)),
            R64 => Value::Number(Number::Float(decimal.display(None).parse::<f64>().unwrap(), R64)),
            ty if fixed_integer(ty) => Value::Number(Number::Fixed(Fixed::new(decimal.trunc() as u128, ty))),
            _ => Value::Number(number::read_number(&decimal.display(None), ty, precision)?),
        };
        Ok(self.allocate(value))
    }

    fn index(&self, id: Handle) -> FaultResult<usize> {
        self.number(id)?
            .integer()?
            .to_usize()
            .ok_or_else(|| Fault::new("IndexError", "array index is out of range"))
    }

    fn fixed_index(&self, id: Handle) -> FaultResult<usize> {
        usize::try_from(self.fixed(id)?.bits)
            .map_err(|_| Fault::new("IndexError", "array index is out of range"))
    }

    fn display_fixed(&self, id: Handle) -> FaultResult<String> {
        if id == 0 {
            Ok("null".into())
        } else {
            Ok(self.fixed(id)?.display())
        }
    }

    #[inline(never)]
    fn own_value(&mut self, value: Handle) -> Handle {
        enum Copy {
            Array(Option<usize>, Handle, Vec<Handle>),
            Object(Rc<str>, Vec<(Rc<str>, Handle)>),
            Enum(Rc<str>, Handle),
        }
        let copy = match self.value(value) {
            Some(Value::Array {
                values,
                bound,
                zero,
            }) => Copy::Array(*bound, *zero, values.to_vec()),
            Some(Value::Object { kind, fields }) => Copy::Object(kind.clone(), fields.to_vec()),
            Some(Value::Enum { kind, value }) => Copy::Enum(kind.clone(), *value),
            _ => return value,
        };
        match copy {
            Copy::Array(bound, zero, items) => {
                let values: Vec<Handle> = items.into_iter().map(|v| self.own_value(v)).collect();
                self.allocate(Value::Array {
                    values: Rc::new(values),
                    bound,
                    zero,
                })
            }
            Copy::Object(kind, fields) => {
                let fields: Vec<(Rc<str>, Handle)> = fields
                    .into_iter()
                    .map(|(key, value)| (key, self.own_value(value)))
                    .collect();
                self.allocate(Value::Object {
                    kind,
                    fields: Rc::new(fields),
                })
            }
            Copy::Enum(kind, value) => {
                let value = self.own_value(value);
                self.allocate(Value::Enum { kind, value })
            }
        }
    }

    fn copy_array_fill(&mut self, zero: Handle, count: usize) -> Option<Vec<Handle>> {
        if count != 0
            && matches!(
                self.value(zero),
                Some(Value::Array { .. } | Value::Object { .. } | Value::Enum { .. })
            )
        {
            Some((0..count).map(|_| self.own_value(zero)).collect())
        } else {
            None
        }
    }

    #[inline(never)]
    fn field_handle(&self, id: Handle, name: &str) -> Option<Handle> {
        match self.value(id) {
            Some(Value::Object { fields, .. }) => fields
                .iter()
                .find(|(key, _)| key.as_ref() == name)
                .map(|(_, value)| *value),
            _ => None,
        }
    }

    /// Stores one element without copying the backing store. The reference
    /// count of the store decides whether the update happens in place; a
    /// shared store is cloned once, then updated in place from then on.
    #[inline(never)]
    fn store_element(&mut self, array: Handle, at: usize, value: Handle) -> FaultResult<Handle> {
        let Some(index) = array.checked_sub(1).map(|i| i as usize) else {
            return Err(Fault::new("ValueError", "expected an array"));
        };
        let (bound, zero, current, length) = match self.values.get(index).and_then(Option::as_ref) {
            Some(Value::Array { values, bound, zero }) => {
                (*bound, *zero, values.get(at).copied(), values.len())
            }
            _ => return Err(Fault::new("ValueError", "expected an array")),
        };
        if let Some(bound) = bound
            && at >= bound
        {
            return Err(Fault::new("IndexError", "array index is out of range"));
        }
        if current == Some(value) {
            return Ok(array);
        }
        let value = self.own_value(value);
        let padding = self.copy_array_fill(zero, at.saturating_sub(length));
        let Some(Value::Array { values, zero, .. }) =
            self.values.get_mut(index).and_then(Option::as_mut)
        else {
            return Err(Fault::new("ValueError", "expected an array"));
        };
        let zero = *zero;
        let values = Rc::make_mut(values);
        if let Some(padding) = padding {
            values.extend(padding);
            values.push(value);
            return Ok(array);
        }
        if at >= values.len() {
            values.resize(at + 1, zero);
        }
        values[at] = value;
        Ok(array)
    }

    #[inline(never)]
    fn display_array(
        &self,
        values: &[Handle],
        display: fn(&Self, Handle) -> FaultResult<String>,
    ) -> FaultResult<String> {
        let mut text = String::from("[");
        for (i, &value) in values.iter().enumerate() {
            if i != 0 {
                text.push_str(", ");
            }
            text.push_str(&display(self, value)?);
        }
        text.push(']');
        Ok(text)
    }

    fn array(&self, id: Handle) -> FaultResult<ArrayParts<'_>> {
        if let Some(Value::Array {
            values,
            bound,
            zero,
        }) = self.value(id)
        {
            Ok((values, *bound, *zero))
        } else {
            Err(Fault::new("ValueError", "expected an array"))
        }
    }

    fn append_owned(&mut self, array: Handle, value: Handle) -> FaultResult<Handle> {
        let entry = array
            .checked_sub(1)
            .and_then(|index| self.values.get_mut(index as usize))
            .and_then(Option::as_mut);
        let Some(Value::Array {
            values,
            bound: None,
            ..
        }) = entry
        else {
            return Err(Fault::new(
                "ValueError",
                "expected a dynamic array accumulator",
            ));
        };
        let cache = self.byte_cache.get_mut();
        if cache.as_ref().is_some_and(|entry| entry.has_storage(values)) {
            *cache = None;
        }
        let values = Rc::get_mut(values)
            .ok_or_else(|| Fault::new("ValueError", "array accumulator is shared"))?;
        values.push(value);
        Ok(0)
    }

    fn input(&mut self, prompt: Handle, count: u64) -> FaultResult<Handle> {
        let prompt = self.array(prompt)?.0.clone();
        let mut values = vec![];
        for (i, id) in prompt.iter().enumerate() {
            if i as u64 > count {
                return Err(Fault::new("InputError", "invalid input pattern"));
            }
            let part = self.word(*id)?;
            let error = |e: io::Error| Fault::new("InputError", e.to_string());
            output::text(true, &part, false).map_err(error)?;
            if i as u64 == count {
                break;
            }
            while self.input.is_empty() {
                output::flush_pending().map_err(error)?;
                let mut line = String::new();
                let size = io::stdin()
                    .read_line(&mut line)
                    .map_err(|e| Fault::new("InputError", e.to_string()))?;
                if size == 0 {
                    return Err(Fault::new("InputError", "end of input"));
                }
                self.input
                    .extend(line.split_whitespace().map(str::to_owned));
            }
            let token = self.input.pop_front().unwrap();
            values.push(self.allocate(Value::Text(token.into())));
        }
        if values.len() == 1 {
            return Ok(values[0]);
        }
        Ok(self.allocate(Value::Array {
            values: Rc::new(values),
            bound: None,
            zero: 0,
        }))
    }

    #[inline(always)]
    fn math<const OP: u32>(&mut self, a: Handle, b: Handle) -> FaultResult<Handle> {
        use MathOperation::{Binary, Unary};
        let operation = match OP {
            SIN => Unary(f64::sin),
            COS => Unary(f64::cos),
            TAN => Unary(f64::tan),
            ASIN => Unary(f64::asin),
            ACOS => Unary(f64::acos),
            ATAN => Unary(f64::atan),
            ATAN2 => Binary(f64::atan2),
            SQRT => Unary(f64::sqrt),
            EXP => Unary(f64::exp),
            LN => Unary(f64::ln),
            LOG10 => Unary(f64::log10),
            ABS => Unary(f64::abs),
            FLOOR => Unary(f64::floor),
            CEIL => Unary(f64::ceil),
            ROUND => Unary(f64::round),
            SINH => Unary(f64::sinh),
            COSH => Unary(f64::cosh),
            TANH => Unary(f64::tanh),
            TRUNC => Unary(f64::trunc),
            LOG => Binary(f64::log),
            LOG2 => Unary(f64::log2),
            HYPOT => Binary(f64::hypot),
            POW => Binary(f64::powf),
            MIN => Binary(f64::min),
            MAX => Binary(f64::max),
            _ => unreachable!("math operation"),
        };
        self.apply_math(a, b, operation)
    }

    // Keep argument handling and result allocation shared across separately linked kernels.
    #[inline(never)]
    fn apply_math(
        &mut self,
        a: Handle,
        b: Handle,
        operation: MathOperation,
    ) -> FaultResult<Handle> {
        if a == 0 {
            return Ok(0);
        }
        let value = |id| match self.value(id) {
            Some(Value::Number(Number::Float(n, R64))) => Ok(*n),
            _ => Err(Fault::new("ValueError", "expected a number")),
        };
        let x = value(a)?;
        let out = match operation {
            MathOperation::Unary(kernel) => kernel(x),
            MathOperation::Binary(kernel) => kernel(x, value(b)?),
        };
        Ok(self.allocate(Value::Number(Number::Float(out, R64))))
    }

    #[inline(always)]
    fn fio<const OP: u32>(&mut self, a: Handle, b: Handle) -> FaultResult<Handle> {
        let path = self.word(a)?;
        let error = |e: io::Error| Fault::new("IoError", e.to_string());
        match OP {
            READ_TEXT => {
                let text = std::fs::read_to_string(path.as_ref()).map_err(error)?;
                Ok(self.allocate(Value::Text(text.into())))
            }
            WRITE_TEXT => {
                std::fs::write(path.as_ref(), self.word(b)?.as_bytes()).map_err(error)?;
                Ok(0)
            }
            EXISTS => Ok(self.allocate(Value::Bool(std::path::Path::new(path.as_ref()).exists()))),
            _ => Err(Fault::new("ValueError", "unknown fio operation")),
        }
    }

    #[inline(always)]
    fn execute<const OP: u32, const REGEX: bool>(
        &mut self,
        a: Handle,
        b: Handle,
        c: Handle,
        text: &str,
    ) -> FaultResult<Handle> {
        match OP {
            MATH_PRIME..=MATH_CRT => self.integer_math::<OP>(a, b, c),
            MATH_FIXED_GCD..=MATH_FIXED_IS_COPRIME => self.fixed_math::<OP>(a, b, c),
            MATH_DECIMAL => self.decimal_math(a, b, text),
            MATH_DECIMAL_ABS..=MATH_DECIMAL_CLAMP => self.decimal_rational_math::<OP>(a, b),
            MATH_GAMMA_RATIONAL..=MATH_ERFC_RATIONAL => self.rational_special::<OP>(a),
            MATH_FACTORINT..=MATH_DIVISOR_SUM | MATH_DIVISOR_SIGMA..=MATH_LIOUVILLE
                | MATH_FACTORINT_32..=MATH_ISPRIME_32 => self.factor_math::<OP>(a, b),
            SYMBOL_NEW..=SYMBOL_SERIES => self.symbolic_math::<OP>(a, b, text),
            SYMBOL_POLYNOMIAL_NEW..=SYMBOL_POLYNOMIAL_CALL => self.polynomial_math::<OP>(a, b),
            SYMBOL_POLYNOMIAL_CAST => self.symbolic_cast::<true>(a, b),
            SYMBOL_POLYNOMIAL_BINARY => self.polynomial_binary(a, b, text),
            SYMBOL_POLYNOMIAL_SCALE => self.polynomial_scale(a, b),
            SYMBOL_POLYNOMIAL_EQUAL => self.polynomial_equal(a, b, c != 0),
            SYMBOL_EVALUATED_TEXT => self.evaluated_expression_text(a),
            PAT_LITERAL..=PAT_ENCODED | PAT_UNICODE..=PAT_COUNT | PAT_REGEX => {
                self.pattern_operation::<OP, REGEX>(a, b, c, text)
            }
            TEXT_CONTAINS..=TEXT_OPTIONS => self.text_operation::<OP, false, REGEX>(a, b, c),
            TEXT_LITERAL_CONTAINS => self.text_operation::<TEXT_CONTAINS, true, false>(a, b, c),
            TEXT_LITERAL_STARTS => self.text_operation::<TEXT_STARTS, true, false>(a, b, c),
            TEXT_LITERAL_ENDS => self.text_operation::<TEXT_ENDS, true, false>(a, b, c),
            TEXT_LITERAL_FIND => self.text_operation::<TEXT_FIND, true, false>(a, b, c),
            TEXT_LITERAL_SPLIT => self.text_operation::<TEXT_SPLIT, true, false>(a, b, c),
            TEXT_LITERAL_REPLACE => self.text_operation::<TEXT_REPLACE, true, false>(a, b, c),
            TEXT_LITERAL_REMOVE => self.text_operation::<TEXT_REMOVE, true, false>(a, b, c),
            TEXT_LITERAL_REMOVE_PREFIX => {
                self.text_operation::<TEXT_REMOVE_PREFIX, true, false>(a, b, c)
            }
            TEXT_LITERAL_REMOVE_SUFFIX => {
                self.text_operation::<TEXT_REMOVE_SUFFIX, true, false>(a, b, c)
            }
            ADDRESS..=PTR_CAST => self.pointer_operation::<OP>(a, b, c, text),
            CLI_PARSE_PROCESS => self.parse_cli(b, text),
            CLI_GET => self.cli_get(a, b as usize, c),
            CLI_DEFAULT => self.cli_default(a, b as usize, c),
            ENV_ARGS => self.raw_args(),
            RNG..=RAND_POISSON | RNG_SEED..=BBS_CUSTOM_STATE => self.random_operation::<OP>(a, b, c, text),
            STD_ASSERT => {
                if !self.truth(a) {
                    return Err(Fault::new("AssertionError", "assertion failed"));
                }
                Ok(0)
            }
            REPLACE_EXTENSION => {
                let path = self.word(a)?;
                let extension = self.word(b)?;
                if extension.chars().any(std::path::is_separator) {
                    return Err(Fault::new(
                        "ValueError",
                        "file extension cannot contain a path separator",
                    ));
                }
                let mut path = std::path::PathBuf::from(path.as_ref());
                if !path.set_extension(extension.as_ref()) {
                    return Err(Fault::new("ValueError", "path has no file name"));
                }
                Ok(self.allocate(Value::Text(Rc::from(path.to_str().expect("UTF-8 path")))))
            }
            INTEGER_LITERAL => {
                let (digits, base) = literal::radix(text).expect("validated integer radix");
                let value = BigInt::parse_bytes(digits.as_bytes(), base)
                    .expect("validated Integer literal");
                Ok(self.allocate_integer(value))
            }
            INTEGER_NEG | INTEGER_NOT => {
                if a == 0 {
                    return Ok(0);
                }
                let n = self.exact_integer(a)?;
                let value = if OP == INTEGER_NEG { -n } else { !n };
                Ok(self.allocate_integer(value))
            }
            INTEGER_ADD..=INTEGER_SHR => {
                if a == 0 || b == 0 {
                    return Ok(0);
                }
                let (a, b) = (self.exact_integer(a)?, self.exact_integer(b)?);
                let value = match OP {
                    INTEGER_ADD => a + b,
                    INTEGER_SUB => a - b,
                    INTEGER_MUL => a * b,
                    INTEGER_REM => {
                        if b.is_zero() {
                            return Err(Fault::new("DivisionByZero", "division by zero"));
                        }
                        a % b
                    }
                    INTEGER_AND => a & b,
                    INTEGER_OR => a | b,
                    INTEGER_XOR => a ^ b,
                    INTEGER_SHL | INTEGER_SHR => {
                        let shift = b
                            .to_usize()
                            .ok_or_else(|| Fault::new("ValueError", "invalid shift count"))?;
                        if shift > 16_000_000 {
                            return Err(Fault::new(
                                "ValueError",
                                "shift count exceeds the numeric resource limit",
                            ));
                        }
                        if OP == INTEGER_SHL {
                            a << shift
                        } else {
                            a >> shift
                        }
                    }
                    _ => unreachable!("Integer operation"),
                };
                Ok(self.allocate_integer(value))
            }
            FORMAT_INTEGER => {
                let formatted = if a == 0 {
                    "null".into()
                } else {
                    self.exact_integer(a)?.to_string()
                };
                Ok(self.allocate(Value::Text(formatted.into())))
            }
            COMPARE_INTEGER => {
                let order = self
                    .exact_integer(a)
                    .ok()
                    .zip(self.exact_integer(b).ok())
                    .map(|(a, b)| a.cmp(b));
                Ok(self.comparison(text, order, a != 0 && b != 0))
            }
            CAST_FIXED => {
                if a == 0 {
                    return Ok(0);
                }
                let integer = Fixed::new(self.fixed(a)?.bits, (b & 255) as u32);
                Ok(self.allocate(Value::Number(Number::Fixed(integer))))
            }
            CAST_FIXED_REAL | CAST_REAL => {
                if a == 0 {
                    return Ok(0);
                }
                let value = if OP == CAST_REAL {
                    self.native_real(a)?.0
                } else {
                    let integer = self.fixed(a)?;
                    if integer.signed() {
                        (integer.bits as i128) as f64
                    } else {
                        integer.bits as f64
                    }
                };
                let ty = (b & 255) as u32;
                let value = if ty == R32 {
                    f64::from(value as f32)
                } else {
                    value
                };
                Ok(self.allocate(Value::Number(Number::Float(value, ty))))
            }
            REAL_LITERAL => Ok(self.allocate(Value::Number(Number::Float(
                f64::from_bits(b),
                (a & 255) as u32,
            )))),
            REAL_NEG => {
                if a == 0 {
                    return Ok(0);
                }
                let (value, ty) = self.native_real(a)?;
                Ok(self.allocate(Value::Number(Number::Float(-value, ty))))
            }
            REAL_ADD..=REAL_POW => {
                if a == 0 || b == 0 {
                    return Ok(0);
                }
                let (a, _) = self.native_real(a)?;
                let (b, _) = self.native_real(b)?;
                let value = match OP {
                    REAL_ADD => a + b,
                    REAL_SUB => a - b,
                    REAL_MUL => a * b,
                    REAL_DIV => a / b,
                    REAL_REM => a % b,
                    REAL_POW => a.powf(b),
                    _ => unreachable!("real operation"),
                };
                let ty = (c & 255) as u32;
                let value = if ty == R32 {
                    f64::from(value as f32)
                } else {
                    value
                };
                Ok(self.allocate(Value::Number(Number::Float(value, ty))))
            }
            COMPARE_REAL => {
                let order = match (self.value(a), self.value(b)) {
                    (
                        Some(Value::Number(Number::Float(a, _))),
                        Some(Value::Number(Number::Float(b, _))),
                    ) => a.partial_cmp(b),
                    _ => None,
                };
                Ok(self.comparison(text, order, a != 0 && b != 0))
            }
            FORMAT_REAL => {
                let formatted = if a == 0 {
                    "null".into()
                } else {
                    let (value, ty) = self.native_real(a)?;
                    number::display_real(value, ty, format_places(text))
                };
                Ok(self.allocate(Value::Text(formatted.into())))
            }
            BOOL_LITERAL => Ok(self.allocate(Value::Bool(literal::boolean_text(text).unwrap_or(false)))),
            CHAR_LITERAL => Ok(self.allocate(Value::Char(
                text.chars().next().expect("validated character literal"),
            ))),
            LOGIC => {
                let (a, b) = (self.boolean(a), self.boolean(b));
                let result = match text {
                    "not" => !a,
                    "and" => a && b,
                    "or" => a || b,
                    _ => a ^ b,
                };
                Ok(self.allocate(Value::Bool(result)))
            }
            CHECK_NULL => {
                let is_null = if c == 0 {
                    a == 0 && b == 0
                } else {
                    let parsed = a | b; // One operand is the null literal.
                    parsed == 0 || matches!(self.value(parsed), Some(Value::Cli(args)) if args.is_empty())
                };
                Ok(self.allocate(Value::Bool(is_null == (text == "null=="))))
            }
            COMPARE_FIXED | COMPARE_SCALAR => {
                let order = if OP == COMPARE_FIXED {
                    self.compare_fixed(a, b)
                } else {
                    self.compare_scalar(a, b)
                };
                Ok(self.comparison(text, order, a != 0 && b != 0))
            }
            FORMAT_SCALAR => {
                let text = display_scalar(self.value(a), text == "?")
                    .ok_or_else(|| Fault::new("ValueError", "expected a scalar value"))?;
                Ok(self.allocate(Value::Text(text.into())))
            }
            BOUNDED_DECIMAL_LITERAL => {
                self.literal(text, a)
            }
            BOUNDED_DECIMAL_NEG => {
                if a == 0 {
                    return Ok(0);
                }
                if let Some(Value::WidthDecimal(value)) = self.value(a) {
                    let value = value.neg().map_err(str::to_owned)?;
                    return Ok(self.allocate(Value::WidthDecimal(value)));
                }
                let value = self.bounded_decimal(a)?.neg().map_err(str::to_owned)?;
                Ok(self.allocate(Value::BoundedDecimal(value)))
            }
            BOUNDED_DECIMAL_CAST => self.cast_bounded_decimal(a, b),
            INTEGER_OVERFLOW_FAULT => Err(Fault::new("OverflowError", "integer overflow")),
            WIDTH_INTEGER_BINARY => {
                if a == 0 || b == 0 {
                    return Ok(0);
                }
                let (ty, _) = number::context(c);
                let value = number::width_binary(text, &self.number(a)?, &self.number(b)?, ty, c & WRAP != 0)?;
                Ok(self.allocate(Value::Number(value)))
            }
            BOUNDED_DECIMAL_BINARY => {
                if matches!(text, "==" | "!=" | "<" | "<=" | ">" | ">=") {
                    return Ok(self.comparison(text, self.compare(a, b), a != 0 && b != 0));
                }
                if a == 0 || b == 0 {
                    return Ok(0);
                }
                if let Some(Value::WidthDecimal(left)) = self.value(a) {
                    let value = if text == "**" {
                        left.power(self.number(b)?.integer()?)
                    } else if let Some(Value::WidthDecimal(right)) = self.value(b) {
                        left.binary(text, right)
                    } else {
                        Err("expected a fixed decimal")
                    }.map_err(str::to_owned)?;
                    return Ok(self.allocate(Value::WidthDecimal(value)));
                }
                let a = self.bounded_decimal(a)?;
                let result = if text == "**" {
                    let (negative, magnitude) = match self.value(b) {
                        Some(Value::Number(Number::Fixed(n))) => {
                            let negative = n.signed() && (n.bits as i128) < 0;
                            let magnitude = if negative { (n.bits as i128).unsigned_abs() } else { n.bits };
                            (negative, magnitude)
                        }
                        Some(Value::Number(Number::Exact(n, ty))) if integer_width(*ty).is_some() => {
                            let magnitude = n.num.magnitude().to_u128()
                                .ok_or_else(|| Fault::new("ValueError", "exponent is too large"))?;
                            (n.num.sign() == num_bigint::Sign::Minus, magnitude)
                        }
                        _ => {
                            let exponent = self.exact_integer(b)?;
                            let magnitude = exponent.magnitude().to_u128()
                                .ok_or_else(|| Fault::new("ValueError", "exponent is too large"))?;
                            (exponent.sign() == num_bigint::Sign::Minus, magnitude)
                        }
                    };
                    a.power(negative, magnitude)
                } else {
                    a.binary(text, self.bounded_decimal(b)?)
                }.map_err(str::to_owned)?;
                Ok(self.allocate(Value::BoundedDecimal(result)))
            }
            FIXED_LITERAL => Ok(self.allocate(Value::Number(Number::Fixed(Fixed::literal(
                text,
                (a & 255) as u32,
            ))))),
            FIXED_NEG | FIXED_NOT => {
                if a == 0 {
                    return Ok(0);
                }
                let n = self.fixed(a)?;
                let result = if OP == FIXED_NEG && c & WRAP == 0 {
                    n.checked_neg().map_err(str::to_owned)?
                } else {
                    let bits = if OP == FIXED_NEG { n.bits.wrapping_neg() } else { !n.bits };
                    Fixed::new(bits, n.ty)
                };
                Ok(self.allocate(Value::Number(Number::Fixed(result))))
            }
            FIXED_ADD..=FIXED_POW => {
                if a == 0 || b == 0 {
                    return Ok(0);
                }
                let lhs = self.fixed(a)?;
                let rhs = self.fixed(b)?;
                let result = if c & WRAP == 0 {
                    lhs.checked_binary::<OP>(rhs)
                } else {
                    lhs.binary::<OP>(rhs)
                }.map_err(str::to_owned)?;
                Ok(self.allocate(Value::Number(Number::Fixed(result))))
            }
            INTEGER_POW => {
                if a == 0 || b == 0 {
                    return Ok(0);
                }
                let power = Ratio::integer_power(self.exact_integer(a)?, self.exact_integer(b)?)?;
                let ty = (c & 255) as u32;
                // A nonintegral reciprocal from integer operands has numerator ±1.
                let power = if ty == INTEGER && !power.den.is_one() {
                    Ratio::int(0)
                } else {
                    power
                };
                Ok(self.allocate(Value::Number(Number::Exact(power, ty))))
            }
            FORMAT_FIXED => {
                let text = self.display_fixed(a)?;
                Ok(self.allocate(Value::Text(text.into())))
            }
            FORMAT_FIXED_ARRAY => {
                let text = if a == 0 {
                    "null".into()
                } else {
                    self.display_array(self.array(a)?.0, Self::display_fixed)?
                };
                Ok(self.allocate(Value::Text(text.into())))
            }
            CONCAT => {
                if a == 0 && b == 0 {
                    return Ok(0);
                }
                let mut text = self.word(a)?.into_owned();
                text.push_str(&self.word(b)?);
                Ok(self.allocate(Value::Text(text.into())))
            }
            LITERAL => self.literal(text, a),
            TEXT_LITERAL => Ok(self.allocate(Value::Text(text.into()))),
            CAST => self.cast(a, b),
            UNARY if a == 0 => Ok(0),
            UNARY => {
                let (ty, prec) = number::context(b);
                if parameter_width(ty).is_some() && integer_width(ty).is_some() {
                    let value = self.number(a)?.integer()?;
                    let value = match text {
                        "-" => number::width_integer(-value, ty, c & WRAP != 0)?,
                        "~" => number::width_integer(!value, ty, true)?,
                        _ => number::width_integer(value, ty, false)?,
                    };
                    return Ok(self.allocate(Value::Number(value)));
                }
                let value = number::unary(text, self.number(a)?, ty, prec)?;
                Ok(self.allocate(Value::Number(value)))
            }
            BINARY => self.binary(text, a, b, c),
            DIVMOD => {
                if a == 0 || b == 0 {
                    return Ok(self.std_record(&[("0", 0), ("1", 0)]));
                }
                let (ty, prec) = number::context(c);
                let (q, r) = match (self.value(a), self.value(b)) {
                    (Some(Value::Number(a)), Some(Value::Number(b))) => number::divmod(a, b, ty, prec),
                    _ => number::divmod(&self.number(a)?, &self.number(b)?, ty, prec),
                }?;
                let q = self.allocate(Value::Number(q));
                let r = self.allocate(Value::Number(r));
                Ok(self.std_record(&[("0", q), ("1", r)]))
            }
            EMPTY => {
                let bound = if a == u64::MAX {
                    None
                } else {
                    Some(a as usize)
                };
                let length = if c == 0 { 0 } else { bound.unwrap_or(0) };
                let values = self.copy_array_fill(b, length).unwrap_or_else(|| vec![b; length]);
                Ok(self.allocate(Value::Array {
                    values: Rc::new(values),
                    bound,
                    zero: b,
                }))
            }
            ARRAY_APPEND => self.append_owned(a, b),
            ARRAY_FREE => self.free_array(a),
            ARRAY_INSERT => self.insert_array_item(a, b, c),
            ARRAY_REMOVE => self.remove_array_item(a, b),
            ARRAY_SWAP => self.swap_array_items(a, b, c),
            ARRAY_SORT => self.sort_array(a),
            PUSH | SET | SET_FIXED => {
                let at = if OP == PUSH {
                    self.array(a)?.0.len()
                } else if OP == SET_FIXED {
                    self.fixed_index(b)?
                } else {
                    self.index(b)?
                };
                let value = if OP == PUSH { b } else { c };
                self.store_element(a, at, value)
            }
            INDEX | INDEX_FIXED => {
                let (values, ..) = self.array(a)?;
                let index = if OP == INDEX_FIXED {
                    self.fixed_index(b)?
                } else {
                    self.index(b)?
                };
                values
                    .get(index)
                    .copied()
                    .ok_or_else(|| Fault::new("IndexError", "array index is out of range"))
            }
            SLICE | SLICE_FIXED => {
                let (values, _, zero) = self.array(a)?;
                let (lo, hi) = if OP == SLICE_FIXED {
                    (self.fixed_index(b)?, self.fixed_index(c)?)
                } else {
                    (self.index(b)?, self.index(c)?)
                };
                if lo > hi || hi >= values.len() {
                    return Err(Fault::new("IndexError", "slice is out of range"));
                }
                let values = Rc::new(values[lo..=hi].to_vec());
                Ok(self.allocate(Value::Array {
                    values,
                    bound: None,
                    zero,
                }))
            }
            LEN => {
                let len = self.array(a)?.0.len();
                Ok(self.allocate(Value::Number(Number::Fixed(Fixed::new(len as u128, I32)))))
            }
            STR_LEN | DYNAMIC_LEN => {
                let len = match self.value(a) {
                    Some(Value::Text(text)) => text.chars().count(),
                    Some(Value::Array { values, .. }) if OP == DYNAMIC_LEN => values.len(),
                    _ => return Err(Fault::new("ValueError", "len expects an array or a string")),
                };
                Ok(self.allocate(Value::Number(Number::Fixed(Fixed::new(len as u128, I32)))))
            }
            SIZE => {
                let bound = if b == u64::MAX {
                    None
                } else {
                    Some(b as usize)
                };
                if c != 0 {
                    let entry = a.checked_sub(1).and_then(|i| self.values.get_mut(i as usize));
                    let Some(Some(Value::Array { bound: current, .. })) = entry else {
                        return Err(Fault::new("ValueError", "expected an array"));
                    };
                    *current = bound;
                    return Ok(a);
                }
                let (values, _, zero) = self.array(a)?;
                Ok(self.allocate(Value::Array {
                    values: values.clone(),
                    bound,
                    zero,
                }))
            }
            OBJECT => Ok(self.allocate(Value::Object {
                kind: text.into(),
                fields: Rc::default(),
            })),
            FIELD | FIELD_SET => {
                if a == 0 && OP == FIELD {
                    return Ok(0);
                }
                if OP == FIELD {
                    return self
                        .field_handle(a, text)
                        .ok_or_else(|| Fault::new("ValueError", "absent struct field"));
                }
                if self.field_handle(a, text) == Some(b) {
                    return Ok(a);
                }
                let value = self.own_value(b);
                let index = a.checked_sub(1).map(|i| i as usize);
                let Some(Value::Object { fields, .. }) =
                    index.and_then(|i| self.values.get_mut(i)).and_then(Option::as_mut)
                else {
                    return Err(Fault::new("ValueError", "expected a struct value"));
                };
                let fields = Rc::make_mut(fields);
                if let Some(i) = fields.iter().position(|(k, _)| k.as_ref() == text) {
                    fields[i].1 = value;
                } else {
                    fields.push((text.into(), value));
                }
                Ok(a)
            }
            COPY => Ok(self.own_value(a)),
            ENUM => Ok(self.allocate(Value::Enum {
                kind: text.into(),
                value: a,
            })),
            FORMAT => Ok(self.allocate(Value::Text(self.display(a, text)?.into()))),
            PRINT => write_output(&self.word(a)?, b == 1),
            PRINT_LITERAL => write_output(text, false),
            INPUT => self.input(a, b),
            SIN..=MAX => self.math::<OP>(a, b),
            SINH..=HOME_DIR => self.standard::<OP>(a, b, c),
            READ_TEXT..=EXISTS => self.fio::<OP>(a, b),
            RAISE => Err(Fault::new("ValueError", text)),
            CATCH => match self.pending.take() {
                Some(err) => Ok(self.allocate(Value::Text(err.message.into()))),
                None => Ok(0),
            },
            _ => Err(Fault::new(
                "ValueError",
                "unknown compiler runtime operation",
            )),
        }
    }
}

#[inline(never)]
fn display_scalar(value: Option<&Value>, debug: bool) -> Option<String> {
    Some(match value {
        None => "null".into(),
        Some(Value::Text(t)) if debug => format!("{t:?}"),
        Some(Value::Text(t)) => t.to_string(),
        Some(Value::Char(c)) if debug => format!("{c:?}"),
        Some(Value::Char(c)) => c.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Pointer(address)) => format!("0x{address:x}"),
        _ => return None,
    })
}

fn format_places(spec: &str) -> Option<u32> {
    spec.strip_prefix('.')
        .and_then(|s| s.strip_suffix('r'))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|p| *p <= 10_000)
}

fn write_output(text: &str, newline: bool) -> FaultResult<Handle> {
    output::text(true, text, newline).map_err(|e| Fault::new("IoError", e.to_string()))?;
    Ok(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_enter(size: u64) -> u64 {
    let s = runtime();
    let frame = s.depth;
    if frame == s.roots.len() {
        s.roots.push(vec![0; size as usize]);
    } else {
        let roots = &mut s.roots[frame];
        roots.clear();
        roots.resize(size as usize, 0);
    }
    s.depth += 1;
    frame as u64
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_leave(frame: u64) {
    runtime().depth = frame as usize;
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_get(frame: u64, slot: u64) -> Handle {
    runtime().roots[frame as usize][slot as usize]
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_set(frame: u64, slot: u64, value: Handle) {
    runtime().roots[frame as usize][slot as usize] = value;
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_get_addressed(frame: u64, slot: u64) -> Handle {
    runtime().get_addressed(frame as usize, slot as usize)
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_set_addressed(frame: u64, slot: u64, value: Handle) {
    runtime().set_addressed(frame as usize, slot as usize, value);
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_leave_addressed(frame: u64) {
    let s = runtime();
    s.drop_addressed(frame as usize);
    s.depth = frame as usize;
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_box_native(bits: u64, ty: u32) -> Handle {
    let state = runtime();
    state.allocate(match ty {
        BOOL => Value::Bool(bits != 0),
        R32 | R64 => Value::Number(Number::Float(f64::from_bits(bits), ty)),
        _ => {
            let bits = if ty <= I64 {
                (bits as i64 as i128) as u128
            } else {
                u128::from(bits)
            };
            Value::Number(Number::Fixed(Fixed::new(bits, ty)))
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_box_wide(low: u64, high: u64, ty: u32) -> Handle {
    let bits = (u128::from(high) << 64) | u128::from(low);
    runtime().allocate(Value::Number(Number::Fixed(Fixed::new(bits, ty))))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_library_unbox(handle: Handle, ty: u32) -> u64 {
    let state = runtime();
    match ty {
        BOOL => u64::from(state.boolean(handle)),
        R32 | R64 => state.native_real(handle).map_or(0, |(value, _)| value.to_bits()),
        _ => state.fixed(handle).map_or(0, |value| value.bits as u64),
    }
}

fn read_text<'a>(text: *const u8, size: u64) -> &'a str {
    if size == 0 {
        return "";
    }
    // LLVM references an immutable, UTF-8 global that lives for the entire program.
    let bytes = unsafe { std::slice::from_raw_parts(text, size as usize) };
    std::str::from_utf8(bytes).expect("compiler emitted invalid UTF-8")
}

macro_rules! export_runtime_entries {
    ($regex:expr; $($op:ident => $entry:ident,)*) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $entry(
                a: Handle, b: Handle, c: Handle, text: *const u8, size: u64,
            ) -> Handle {
                dispatch(State::execute::<$op, { $regex }>, a, b, c, text, size)
            }
        )*
    };
}

macro_rules! export_default_runtime_entries {
    ($($entries:tt)*) => {
        export_runtime_entries!(cfg!(feature = "interpreter"); $($entries)*);
    };
}

runtime_entries!(export_default_runtime_entries, core_runtime_entries);

macro_rules! export_gui_runtime_entries {
    (; $($op:ident => $entry:ident,)*) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $entry(a: Handle, b: Handle, c: Handle, text: *const u8, size: u64) -> Handle {
                dispatch(|state, a, b, c, text| state.gui_operation::<$op>(a, b, c, text), a, b, c, text, size)
            }
        )*
    };
}

gui_entries!(export_gui_runtime_entries);

#[cfg(not(feature = "interpreter"))]
macro_rules! export_regex_pattern_entries {
    ($($entries:tt)*) => {
        export_runtime_entries!(true; $($entries)*);
    };
}

#[cfg(not(feature = "interpreter"))]
pattern_entries::regex_pattern_entries!(export_regex_pattern_entries);

macro_rules! export_native_math_entry {
    (llvm($name:literal, $arity:literal)) => {};
    (rust($symbol:ident, $function:ident, 1)) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $symbol(a: f64) -> f64 { a.$function() }
    };
    (rust($symbol:ident, $function:ident, 2)) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $symbol(a: f64, b: f64) -> f64 { a.$function(b) }
    };
}

macro_rules! export_native_math {
    ($($op:ident => $kind:ident($($args:tt)*),)*) => {
        $(export_native_math_entry!($kind($($args)*));)*
    };
}

native_math_entries!(export_native_math);

type Operation = fn(&mut State, Handle, Handle, Handle, &str) -> FaultResult<Handle>;

#[inline(never)]
fn dispatch(
    operation: Operation,
    a: Handle,
    b: Handle,
    c: Handle,
    text: *const u8,
    size: u64,
) -> Handle {
    let s = runtime();
    match operation(s, a, b, c, read_text(text, size)) {
        Ok(h) => h,
        Err(err) => {
            s.pending = Some(err);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_truth(h: Handle) -> u32 {
    u32::from(runtime().boolean(h))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_pending() -> u32 {
    u32::from(runtime().pending.is_some())
}

/// Zeroed storage for a memory-backed aggregate (arrays and the records that
/// contain them). These values are larger than the machine stack allows, so the
/// compiler asks the runtime for a heap block instead of an `alloca`.
#[unsafe(no_mangle)]
pub extern "C" fn ax_alloc_zeroed(size: u64) -> *mut u8 {
    if size == 0 {
        return std::ptr::null_mut();
    }
    let Ok(layout) = std::alloc::Layout::from_size_align(size as usize, 8) else {
        return std::ptr::null_mut();
    };
    // SAFETY: the layout is non-zero and properly aligned.
    unsafe { std::alloc::alloc_zeroed(layout) }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_matches(text: *const u8, size: u64) -> u32 {    let kind = read_text(text, size);
    let s = runtime();
    u32::from(s.pending.as_ref().is_some_and(|err| {
        kind == err.kind
            || kind == "Error"
            || kind == "str"
            || kind == "ArithmeticError" && matches!(err.kind, "DivisionByZero" | "OverflowError")
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_finish() -> i32 {
    let flush = output::flush_pending();
    let s = runtime();
    if let Some(err) = s.pending.take() {
        eprintln!("{}: {}", err.kind, err.message);
        1
    } else if let Err(error) = flush {
        eprintln!("IoError: {error}");
        1
    } else {
        0
    }
}
