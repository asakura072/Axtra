use super::*;
use std::collections::HashMap;
use std::ffi::c_char;

#[derive(Default)]
pub(super) struct ProcessArgs {
    #[cfg(unix)]
    pub(super) argc: i32,
    #[cfg(unix)]
    pub(super) argv: *const *const c_char,
    cached: Option<Rc<[Rc<str>]>>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct ThreadArguments {
    #[cfg(unix)]
    argc: i32,
    #[cfg(unix)]
    argv: usize,
}

impl ProcessArgs {
    pub(super) fn for_thread(_args: ThreadArguments) -> Self {
        Self {
            #[cfg(unix)]
            argc: _args.argc,
            #[cfg(unix)]
            argv: _args.argv as *const *const c_char,
            cached: None,
        }
    }
}

#[derive(Clone, Copy)]
struct FieldValue {
    provided: Handle,
    default: Handle,
}

#[derive(Clone)]
pub(super) struct ParsedArgs {
    fields: Vec<FieldValue>,
    empty: bool,
}

impl ParsedArgs {
    pub(super) fn is_empty(&self) -> bool {
        self.empty
    }

    pub(super) fn handles(&self) -> impl Iterator<Item = Handle> + '_ {
        self.fields
            .iter()
            .flat_map(|field| [field.provided, field.default])
    }
}

struct Field {
    name: String,
    kind: u8,
    has_default: bool,
    context: u64,
}

pub(super) struct Schema {
    fields: Vec<Field>,
    positions: Vec<usize>,
    required: Vec<usize>,
    long: HashMap<String, usize>,
    short: [Option<usize>; 128],
}

impl Schema {
    fn decode(text: &str) -> Self {
        let mut fields = Vec::new();
        let mut positions = Vec::new();
        let mut required = Vec::new();
        let mut long = HashMap::new();
        let mut short = [None; 128];
        for row in text.lines() {
            let mut columns = row.splitn(4, '\t');
            let tags = columns.next().unwrap().as_bytes();
            let key = columns.next().unwrap().as_bytes();
            let context = columns.next().unwrap().parse().expect("compiler CLI type");
            let name = columns.next().unwrap().to_owned();
            let index = fields.len();
            if tags[0] == b'a' {
                positions.push(index);
            } else {
                long.insert(name.replace('_', "-"), index);
                if let &[key] = key {
                    short[usize::from(key)] = Some(index);
                }
            }
            if tags[1] == b'1' {
                required.push(index);
            }
            fields.push(Field {
                name,
                kind: tags[0],
                has_default: tags[2] == b'1',
                context,
            });
        }
        Self {
            fields,
            positions,
            required,
            long,
            short,
        }
    }
}

enum ArgText<'a> {
    Shared(Rc<str>),
    Inline(&'a str),
}

impl ArgText<'_> {
    fn text(&self) -> &str {
        match self {
            Self::Shared(text) => text,
            Self::Inline(text) => text,
        }
    }

    fn into_shared(self) -> Rc<str> {
        match self {
            Self::Shared(text) => text,
            Self::Inline(text) => Rc::from(text),
        }
    }
}

enum Tokens {
    Process(Rc<[Rc<str>]>),
    Explicit(Rc<Vec<Handle>>),
}

impl Tokens {
    fn is_empty(&self) -> bool {
        match self {
            Self::Process(args) => args.is_empty(),
            Self::Explicit(args) => args.is_empty(),
        }
    }

    fn at(&self, state: &State, index: usize) -> FaultResult<Option<Rc<str>>> {
        match self {
            Self::Process(args) => Ok(args.get(index).cloned()),
            Self::Explicit(args) => match args.get(index) {
                Some(handle) => match state.value(*handle) {
                    Some(Value::Text(text)) => Ok(Some(text.clone())),
                    _ => Err(argument_error("expected a string in the argument array")),
                },
                None => Ok(None),
            },
        }
    }
}

fn argument_error(message: impl Into<String>) -> Fault {
    Fault::new("ArgumentError", message)
}

fn option_like(token: &str) -> bool {
    token.starts_with("--")
        || token
            .as_bytes()
            .get(..2)
            .is_some_and(|b| b[0] == b'-' && b[1].is_ascii_alphabetic())
}

impl State {
    pub(super) fn thread_arguments(&self) -> ThreadArguments {
        ThreadArguments {
            #[cfg(unix)]
            argc: self.process_args.argc,
            #[cfg(unix)]
            argv: self.process_args.argv as usize,
        }
    }

    fn process_arguments(&mut self) -> FaultResult<Rc<[Rc<str>]>> {
        if let Some(args) = &self.process_args.cached {
            return Ok(args.clone());
        }
        #[cfg(feature = "interpreter")]
        if let Some(args) = interpreter::ARGUMENTS.get() {
            let args: Rc<[Rc<str>]> = args
                .iter()
                .map(|arg| {
                    arg.to_str()
                        .map(Rc::from)
                        .ok_or_else(|| argument_error("command-line argument is not valid Unicode"))
                })
                .collect::<FaultResult<_>>()?;
            self.process_args.cached = Some(args.clone());
            return Ok(args);
        }
        #[cfg(unix)]
        let args = {
            let count = self.process_args.argc.max(0) as usize;
            let mut result = Vec::with_capacity(count.saturating_sub(1));
            if count > 1 {
                // main passes the argv array, which remains valid for the life of the process.
                let argv = unsafe { std::slice::from_raw_parts(self.process_args.argv, count) };
                for &value in &argv[1..] {
                    let text = unsafe { std::ffi::CStr::from_ptr(value) }
                        .to_str()
                        .map_err(|_| argument_error("command-line argument is not UTF-8"))?;
                    result.push(Rc::from(text));
                }
            }
            result
        };
        #[cfg(not(unix))]
        let args = std::env::args_os()
            .skip(1)
            .map(|arg| {
                arg.into_string()
                    .map(Rc::from)
                    .map_err(|_| argument_error("command-line argument is not valid Unicode"))
            })
            .collect::<FaultResult<Vec<_>>>()?;
        let args: Rc<[Rc<str>]> = args.into();
        self.process_args.cached = Some(args.clone());
        Ok(args)
    }

    pub(super) fn raw_args(&mut self) -> FaultResult<Handle> {
        let args = self.process_arguments()?;
        let values = args
            .iter()
            .map(|text| self.allocate(Value::Text(text.clone())))
            .collect();
        let zero = self.allocate(Value::Text(Rc::from("")));
        Ok(self.allocate(Value::Array {
            values: Rc::new(values),
            bound: None,
            zero,
        }))
    }

    #[inline]
    fn parse_arg(&mut self, input: ArgText<'_>, field: &Field) -> FaultResult<Handle> {
        let text = input.text();
        let invalid = || argument_error(format!("invalid value for {}: {text:?}", field.name));
        let (ty, precision) = number::context(field.context);
        let value = match ty {
            STR => Value::Text(input.into_shared()),
            BOOL => Value::Bool(literal::boolean_text(text).ok_or_else(invalid)?),
            CHAR => {
                let mut chars = text.chars();
                Value::Char(
                    chars
                        .next()
                        .filter(|_| chars.next().is_none())
                        .ok_or_else(invalid)?,
                )
            }
            I8..=U128 => {
                // Decimal fixed-width inputs never need the arbitrary-precision parser.
                let bits = match ty {
                    I8..=I64 => text.parse::<i64>().map_err(|_| invalid())? as i128 as u128,
                    I128 => text.parse::<i128>().map_err(|_| invalid())? as u128,
                    U8..=U64 => u128::from(text.parse::<u64>().map_err(|_| invalid())?),
                    _ => text.parse::<u128>().map_err(|_| invalid())?,
                };
                let fixed = Fixed::new(bits, ty);
                if fixed.bits != bits {
                    return Err(invalid());
                }
                Value::Number(Number::Fixed(fixed))
            }
            R32 => Value::Number(Number::Float(
                f64::from(
                    text.parse::<f32>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .ok_or_else(invalid)?,
                ),
                ty,
            )),
            R64 => Value::Number(Number::Float(
                text.parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or_else(invalid)?,
                ty,
            )),
            INTEGER => return Ok(self.allocate_integer(text.parse().map_err(|_| invalid())?)),
            FRACTION | DECIMAL | R128 => {
                let ratio = number::read_ratio(text).map_err(|_| invalid())?;
                let value = number::coerce(ratio, ty, precision).map_err(|_| invalid())?;
                if let Number::Float(number, _) = value
                    && !number.is_finite()
                {
                    return Err(invalid());
                }
                Value::Number(value)
            }
            _ => unreachable!("compiler CLI scalar type"),
        };
        Ok(self.allocate(value))
    }

    pub(super) fn parse_cli<const PROCESS: bool>(
        &mut self,
        argv: Handle,
        defaults: Handle,
        text: &str,
    ) -> FaultResult<Handle> {
        let tokens = if PROCESS {
            Tokens::Process(self.process_arguments()?)
        } else {
            Tokens::Explicit(self.array(argv)?.0.clone())
        };
        let empty = tokens.is_empty();
        // The input address is an immutable LLVM global, stable across calls.
        let key = (text.as_ptr() as usize, text.len());
        let schema = self
            .cli_schemas
            .get_or_insert_with(HashMap::new)
            .entry(key)
            .or_insert_with(|| Rc::new(Schema::decode(text)))
            .clone();
        let mut defaults_iter = if defaults == 0 {
            &[][..]
        } else {
            self.array(defaults)?.0.as_slice()
        }
        .iter();
        let mut result: Vec<_> = schema
            .fields
            .iter()
            .map(|field| FieldValue {
                provided: 0,
                default: if field.has_default {
                    *defaults_iter
                        .next()
                        .expect("compiler provides CLI defaults")
                } else if field.kind == b'f' {
                    FALSE_HANDLE
                } else {
                    0
                },
            })
            .collect();
        let mut cursor = 0;
        let mut positional = 0;
        let mut options = true;
        while let Some(token) = tokens.at(self, cursor)? {
            cursor += 1;
            if options && token.as_ref() == "--" {
                options = false;
                continue;
            }
            let (index, raw) = if options && option_like(&token) {
                let (name, attached) = token
                    .split_once('=')
                    .map_or((token.as_ref(), None), |(name, value)| (name, Some(value)));
                let index = if let Some(long) = name.strip_prefix("--") {
                    schema.long.get(long).copied()
                } else {
                    match name.as_bytes() {
                        [b'-', short] => schema.short[usize::from(*short)],
                        _ => None,
                    }
                }
                .ok_or_else(|| argument_error(format!("unknown option {name}")))?;
                if result[index].provided != 0 {
                    return Err(argument_error(format!(
                        "option {name} was supplied more than once"
                    )));
                }
                if schema.fields[index].kind == b'f' {
                    if attached.is_some() {
                        return Err(argument_error(format!("flag {name} does not take a value")));
                    }
                    result[index].provided = TRUE_HANDLE;
                    continue;
                }
                let raw = if let Some(value) = attached {
                    ArgText::Inline(value)
                } else {
                    let value = tokens
                        .at(self, cursor)?
                        .filter(|arg| !option_like(arg))
                        .ok_or_else(|| argument_error(format!("option {name} needs a value")))?;
                    cursor += 1;
                    ArgText::Shared(value)
                };
                (index, raw)
            } else {
                let index = *schema.positions.get(positional).ok_or_else(|| {
                    argument_error(format!("unexpected positional argument {token:?}"))
                })?;
                positional += 1;
                (index, ArgText::Shared(token))
            };
            result[index].provided = self.parse_arg(raw, &schema.fields[index])?;
        }
        if !empty {
            for &index in &schema.required {
                if result[index].provided == 0 {
                    return Err(argument_error(format!(
                        "missing required argument {}",
                        schema.fields[index].name
                    )));
                }
            }
        }
        Ok(self.allocate(Value::Cli(Rc::new(ParsedArgs {
            fields: result,
            empty,
        }))))
    }

    fn parsed_args(&self, value: Handle) -> FaultResult<&Rc<ParsedArgs>> {
        match self.value(value) {
            Some(Value::Cli(result)) => Ok(result),
            _ => Err(argument_error("expected a parsed argument result")),
        }
    }

    pub(super) fn cli_get(
        &self,
        value: Handle,
        index: usize,
        property: Handle,
    ) -> FaultResult<Handle> {
        let field = self
            .parsed_args(value)?
            .fields
            .get(index)
            .ok_or_else(|| argument_error("unknown parsed argument field"))?;
        Ok(match property {
            0 if field.provided != 0 => field.provided,
            0 => field.default,
            1 => field.default,
            2 if field.provided != 0 => TRUE_HANDLE,
            2 => FALSE_HANDLE,
            _ => unreachable!("compiler CLI property"),
        })
    }

    pub(super) fn cli_default(
        &mut self,
        value: Handle,
        index: usize,
        default: Handle,
    ) -> FaultResult<Handle> {
        let mut copy = self.parsed_args(value)?.as_ref().clone();
        copy.fields
            .get_mut(index)
            .ok_or_else(|| argument_error("unknown parsed argument field"))?
            .default = default;
        Ok(self.allocate(Value::Cli(Rc::new(copy))))
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_init_args(argc: i32, argv: *const *const c_char) {
    #[cfg(unix)]
    {
        let state = &mut runtime().process_args;
        state.argc = argc;
        state.argv = argv;
    }
    #[cfg(not(unix))]
    let _ = (argc, argv);
}
