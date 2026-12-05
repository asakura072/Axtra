use crate::ast::*;
use crate::syntax::{Pos, TextLiteral};
use std::collections::BTreeMap;

pub(super) struct Reader<'a> {
    remaining: &'a [u8],
    line_offset: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8], line_offset: usize) -> Self {
        Self {
            remaining: bytes,
            line_offset,
            depth: 0,
        }
    }

    pub(super) fn finished(&self) -> bool {
        self.remaining.is_empty()
    }

    pub(super) fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (bytes, remaining) = self.remaining.split_at_checked(count)?;
        self.remaining = remaining;
        Some(bytes)
    }

    pub(super) fn blob(&mut self) -> Option<&'a [u8]> {
        let count = usize::read(self)?;
        self.take(count)
    }

    fn count(&mut self) -> Option<usize> {
        let count = usize::read(self)?;
        (count <= self.remaining.len()).then_some(count)
    }

    pub(super) fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth >= 512 {
            return None;
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }
}

pub(super) trait Binary: Sized {
    fn write(&self, output: &mut Vec<u8>);
    fn read(input: &mut Reader<'_>) -> Option<Self>;
}

pub(super) fn write_blob(bytes: &[u8], output: &mut Vec<u8>) {
    bytes.len().write(output);
    output.extend_from_slice(bytes);
}

pub(super) fn write_list<T: Binary>(values: &[T], output: &mut Vec<u8>) {
    values.len().write(output);
    for value in values {
        value.write(output);
    }
}

impl Binary for u8 {
    fn write(&self, output: &mut Vec<u8>) {
        output.push(*self);
    }
    fn read(input: &mut Reader<'_>) -> Option<Self> {
        Some(input.take(1)?[0])
    }
}

impl Binary for usize {
    fn write(&self, output: &mut Vec<u8>) {
        let mut number = *self;
        while number >= 128 {
            output.push(number as u8 | 128);
            number >>= 7;
        }
        output.push(number as u8);
    }

    fn read(input: &mut Reader<'_>) -> Option<Self> {
        let mut number = 0;
        for shift in (0..usize::BITS).step_by(7) {
            let byte = u8::read(input)?;
            let value = usize::from(byte & 127);
            let shifted = value << shift;
            if shifted >> shift != value {
                return None;
            }
            number |= shifted;
            if byte < 128 {
                return Some(number);
            }
        }
        None
    }
}

impl Binary for u32 {
    fn write(&self, output: &mut Vec<u8>) {
        (*self as usize).write(output);
    }
    fn read(input: &mut Reader<'_>) -> Option<Self> {
        usize::read(input)?.try_into().ok()
    }
}

impl Binary for u64 {
    fn write(&self, output: &mut Vec<u8>) {
        output.extend_from_slice(&self.to_le_bytes());
    }

    fn read(input: &mut Reader<'_>) -> Option<Self> {
        Some(Self::from_le_bytes(input.take(8)?.try_into().ok()?))
    }
}

impl Binary for char {
    fn write(&self, output: &mut Vec<u8>) {
        (*self as u32).write(output);
    }
    fn read(input: &mut Reader<'_>) -> Option<Self> {
        char::from_u32(u32::read(input)?)
    }
}

impl Binary for bool {
    fn write(&self, output: &mut Vec<u8>) {
        u8::from(*self).write(output);
    }
    fn read(input: &mut Reader<'_>) -> Option<Self> {
        match u8::read(input)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

impl Binary for String {
    fn write(&self, output: &mut Vec<u8>) {
        write_blob(self.as_bytes(), output);
    }
    fn read(input: &mut Reader<'_>) -> Option<Self> {
        str::from_utf8(input.blob()?).ok().map(str::to_owned)
    }
}

impl<T: Binary> Binary for Option<T> {
    fn write(&self, output: &mut Vec<u8>) {
        self.is_some().write(output);
        if let Some(value) = self {
            value.write(output);
        }
    }

    fn read(input: &mut Reader<'_>) -> Option<Self> {
        if bool::read(input)? {
            Some(Some(T::read(input)?))
        } else {
            Some(None)
        }
    }
}

impl<T: Binary> Binary for Box<T> {
    fn write(&self, output: &mut Vec<u8>) {
        self.as_ref().write(output);
    }
    fn read(input: &mut Reader<'_>) -> Option<Self> {
        T::read(input).map(Box::new)
    }
}

impl<T: Binary> Binary for Vec<T> {
    fn write(&self, output: &mut Vec<u8>) {
        write_list(self, output);
    }

    fn read(input: &mut Reader<'_>) -> Option<Self> {
        let count = input.count()?;
        (0..count).map(|_| T::read(input)).collect()
    }
}

impl<K: Binary + Ord, V: Binary> Binary for BTreeMap<K, V> {
    fn write(&self, output: &mut Vec<u8>) {
        self.len().write(output);
        for (key, value) in self {
            key.write(output);
            value.write(output);
        }
    }

    fn read(input: &mut Reader<'_>) -> Option<Self> {
        let count = input.count()?;
        (0..count)
            .map(|_| Some((K::read(input)?, V::read(input)?)))
            .collect()
    }
}

impl<A: Binary, B: Binary> Binary for (A, B) {
    fn write(&self, output: &mut Vec<u8>) {
        self.0.write(output);
        self.1.write(output);
    }

    fn read(input: &mut Reader<'_>) -> Option<Self> {
        Some((A::read(input)?, B::read(input)?))
    }
}

impl Binary for Pos {
    fn write(&self, output: &mut Vec<u8>) {
        self.line.write(output);
        self.col.write(output);
    }

    fn read(input: &mut Reader<'_>) -> Option<Self> {
        let line = usize::read(input)?;
        let col = usize::read(input)?;
        Some(Self {
            line: line.checked_add(input.line_offset)?,
            col,
        })
    }
}

macro_rules! record {
    ($name:ident { $($field:ident),+ }) => {
        impl Binary for $name {
            fn write(&self, output: &mut Vec<u8>) {
                let Self { $($field),+ } = self;
                $($field.write(output);)+
            }

            fn read(input: &mut Reader<'_>) -> Option<Self> {
                input.nested(|input| Some(Self { $($field: Binary::read(input)?),+ }))
            }
        }
    };
}

macro_rules! variants {
    ($name:ident { $($tag:literal $variant:ident $(($($tuple:ident),+))? $({$($field:ident),+})?),+ $(,)? }) => {
        impl Binary for $name {
            fn write(&self, output: &mut Vec<u8>) {
                match self {
                    $(Self::$variant $(($($tuple),+))? $({$($field),+})? => {
                        ($tag as u8).write(output);
                        $($($tuple.write(output);)+)?
                        $($($field.write(output);)+)?
                    },)+
                }
            }

            fn read(input: &mut Reader<'_>) -> Option<Self> {
                input.nested(|input| Some(match u8::read(input)? {
                    $($tag => Self::$variant
                        $(($(variants!(@read input $tuple)),+))?
                        $({$($field: Binary::read(input)?),+})?,)+
                    _ => return None,
                }))
            }
        }
    };
    (@read $input:ident $field:ident) => { Binary::read($input)? };
}

pub(crate) use {record, variants};

record!(TypeName {
    name,
    args,
    pointers,
    dimensions
});
record!(Expr { pos, kind });
record!(Comprehension {
    name,
    iter,
    filter,
    value
});
record!(TextLiteral {
    text,
    openings,
    template_only
});
record!(Decl {
    binding,
    moved,
    ty,
    targets,
    value
});
record!(Param {
    pos,
    binding,
    moved,
    ty,
    name,
    default
});
record!(Field {
    pos,
    opt,
    ty,
    name,
    dimensions
});
record!(Function {
    pos,
    name,
    result,
    params,
    body,
    foreign
});
record!(ForeignImport { source, symbol, pos });
variants!(ForeignSource { 0 Library(name), 1 C(path) });
record!(Stmt { pos, kind });
record!(ExceptionHandler { ty, name, body });
record!(CliField {
    pos,
    kind,
    name,
    ty,
    short,
    required,
    default
});

variants!(Binding { 0 Var, 1 Val, 2 Fin });
variants!(CliKind { 0 Argument, 1 Option, 2 Flag });
variants!(RangeEnd { 0 Finite(value), 1 Omitted, 2 Infinity });
variants!(Iter {
    0 Array(value, ty),
    1 Range { ty, left, right, step, left_open, right_open },
    2 Custom { counter, init, cond, next },
});
variants!(ExprKind {
    0 Number(value), 1 Text(value), 2 Char(value), 3 Bool(value), 4 Null,
    5 Name(value), 6 Group(value), 7 LayoutType(ty, value), 8 Unary(op, value),
    9 Binary(op, left, right), 10 Cast(value, ty), 11 Call(func, args),
    12 Field(value, field), 13 Index(value, index), 14 Slice(value, start, end),
    15 Array(values), 16 Multi(values), 17 Comprehension(value), 18 Range(iter),
    19 NamedArgument(name, value), 20 EncodedPattern(value, encoding, options),
    21 Object(fields),
});
variants!(StmtKind {
    0 Decl(decl), 1 MultiDecl(binding, names, value), 2 Cli(name, fields), 3 Expr(value),
    4 Assign(target, op, value), 5 If(arms, fallback), 6 While(condition, body),
    7 For(name, iter, body), 8 Loop(body), 9 Switch(value, arms), 10 Break(label),
    11 Skip(label), 12 Goto(label), 13 Label(label), 14 Try(body, handlers),
    15 Unsafe(body), 16 Return(value), 17 Function(function), 18 Structure(name, fields),
    19 Impl(ty, methods), 20 Precision(digits, mode), 21 TParam(name),
    22 Enum(name, ty, values), 23 Use(paths), 24 Macro(name, args, body),
    25 JumpBlock(name, body),
    26 ThreePartFor { init, cond, next, body },
    27 Gui(component),
    28 GuiCreate(component, parent, index),
});
record!(GuiComponent { pos, kind, name, members });
variants!(GuiMember {
    0 Child(component), 1 Property { name, values, binding },
    2 Event { name, parameters, body },
    3 Build(statement),
});
