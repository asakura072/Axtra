#![allow(dead_code)]

pub const STR: u32 = 1;
pub const BOOL: u32 = 2;
pub const CHAR: u32 = 3;
pub const I8: u32 = 4;
pub const I16: u32 = 5;
pub const I32: u32 = 6;
pub const I64: u32 = 7;
pub const I128: u32 = 8;
pub const U8: u32 = 9;
pub const U16: u32 = 10;
pub const U32: u32 = 11;
pub const U64: u32 = 12;
pub const U128: u32 = 13;
pub const R32: u32 = 14;
pub const R64: u32 = 15;
pub const R128: u32 = 16;
pub const INTEGER: u32 = 17;
pub const FRACTION: u32 = 18;
pub const DECIMAL: u32 = 19;
pub const NULL: u32 = 20;
pub const ANY: u32 = 21;

pub const LITERAL: u32 = 1;
pub const CAST: u32 = 2;
pub const UNARY: u32 = 3;
pub const BINARY: u32 = 4;
pub const EMPTY: u32 = 5;
pub const PUSH: u32 = 6;
pub const INDEX: u32 = 7;
pub const SET: u32 = 8;
pub const SLICE: u32 = 9;
pub const LEN: u32 = 10;
pub const FIELD: u32 = 11;
pub const FIELD_SET: u32 = 12;
pub const FORMAT: u32 = 13;
pub const PRINT: u32 = 14;
pub const INPUT: u32 = 15;
pub const RAISE: u32 = 18;
pub const OBJECT: u32 = 19;
pub const CATCH: u32 = 20;
pub const ENUM: u32 = 21;
pub const SIZE: u32 = 22;
pub const TEXT_LITERAL: u32 = 23;
pub const PRINT_LITERAL: u32 = 24;
pub const FIXED_LITERAL: u32 = 25;
pub const FIXED_ADD: u32 = 26;
pub const FIXED_SUB: u32 = 27;
pub const FIXED_MUL: u32 = 28;
pub const FIXED_DIV: u32 = 29;
pub const FIXED_REM: u32 = 30;
pub const FIXED_AND: u32 = 31;
pub const FIXED_OR: u32 = 32;
pub const FIXED_XOR: u32 = 33;
pub const FIXED_SHL: u32 = 34;
pub const FIXED_SHR: u32 = 35;
pub const FIXED_POW: u32 = 36;
pub const FIXED_NEG: u32 = 37;
pub const FIXED_NOT: u32 = 38;
pub const FORMAT_FIXED: u32 = 39;
pub const CONCAT: u32 = 40;
pub const COMPARE_FIXED: u32 = 41;
pub const COMPARE_SCALAR: u32 = 42;
pub const CHECK_NULL: u32 = 43;
pub const LOGIC: u32 = 44;
pub const FORMAT_SCALAR: u32 = 45;
pub const SIN: u32 = 46;
pub const COS: u32 = 47;
pub const TAN: u32 = 48;
pub const ASIN: u32 = 49;
pub const ACOS: u32 = 50;
pub const ATAN: u32 = 51;
pub const ATAN2: u32 = 52;
pub const SQRT: u32 = 53;
pub const EXP: u32 = 54;
pub const LN: u32 = 55;
pub const LOG10: u32 = 56;
pub const ABS: u32 = 57;
pub const FLOOR: u32 = 58;
pub const CEIL: u32 = 59;
pub const ROUND: u32 = 60;
pub const POW: u32 = 61;
pub const MIN: u32 = 62;
pub const MAX: u32 = 63;
pub const READ_TEXT: u32 = 64;
pub const WRITE_TEXT: u32 = 65;
pub const EXISTS: u32 = 66;
pub const BOOL_LITERAL: u32 = 67;
pub const CHAR_LITERAL: u32 = 68;
pub const REAL_LITERAL: u32 = 69;
pub const REAL_ADD: u32 = 70;
pub const REAL_SUB: u32 = 71;
pub const REAL_MUL: u32 = 72;
pub const REAL_DIV: u32 = 73;
pub const REAL_REM: u32 = 74;
pub const REAL_POW: u32 = 75;
pub const REAL_NEG: u32 = 76;
pub const COMPARE_REAL: u32 = 77;
pub const FORMAT_REAL: u32 = 78;
pub const INDEX_FIXED: u32 = 79;
pub const SET_FIXED: u32 = 80;
pub const SLICE_FIXED: u32 = 81;
pub const FORMAT_FIXED_ARRAY: u32 = 82;
pub const CAST_FIXED: u32 = 83;
pub const CAST_FIXED_REAL: u32 = 84;
pub const CAST_REAL: u32 = 85;
pub const INTEGER_LITERAL: u32 = 86;
pub const INTEGER_ADD: u32 = 87;
pub const INTEGER_SUB: u32 = 88;
pub const INTEGER_MUL: u32 = 89;
pub const INTEGER_REM: u32 = 90;
pub const INTEGER_AND: u32 = 91;
pub const INTEGER_OR: u32 = 92;
pub const INTEGER_XOR: u32 = 93;
pub const INTEGER_SHL: u32 = 94;
pub const INTEGER_SHR: u32 = 95;
pub const INTEGER_NEG: u32 = 96;
pub const INTEGER_NOT: u32 = 97;
pub const FORMAT_INTEGER: u32 = 98;
pub const COMPARE_INTEGER: u32 = 99;
pub const ARRAY_APPEND: u32 = 100;
pub const ADDRESS: u32 = 101;
pub const PTR_LOAD: u32 = 102;
pub const PTR_STORE: u32 = 103;
pub const PTR_OFFSET: u32 = 104;
pub const PTR_DISTANCE: u32 = 105;
pub const PTR_COMPARE: u32 = 106;
pub const PTR_CAST: u32 = 107;
pub const COPY: u32 = 108;
pub const PLACE_INDEX: u32 = 109;
pub const PLACE_FIELD: u32 = 110;
pub const PLACE_LOAD: u32 = 111;
pub const PLACE_STORE: u32 = 112;
pub const NATIVE_POINTER: u32 = 22;

macro_rules! runtime_entries {
    ($emit:ident) => {
        $emit! {
            ADDRESS => ax_address,
            PTR_LOAD => ax_ptr_load,
            PTR_STORE => ax_ptr_store,
            PTR_OFFSET => ax_ptr_offset,
            PTR_DISTANCE => ax_ptr_distance,
            PTR_COMPARE => ax_ptr_compare,
            PTR_CAST => ax_ptr_cast,
            LITERAL => ax_literal,
            TEXT_LITERAL => ax_text_literal,
            CAST => ax_cast,
            UNARY => ax_unary,
            BINARY => ax_binary,
            EMPTY => ax_array_empty,
            PUSH => ax_array_push,
            INDEX => ax_array_index,
            SET => ax_array_set,
            SLICE => ax_array_slice,
            LEN => ax_array_length,
            FIELD => ax_field,
            FIELD_SET => ax_field_set,
            FORMAT => ax_format,
            PRINT => ax_print,
            PRINT_LITERAL => ax_print_literal,
            INPUT => ax_input,
            RAISE => ax_raise,
            OBJECT => ax_object,
            CATCH => ax_catch,
            ENUM => ax_enum,
            SIZE => ax_array_set_bound,
            FIXED_LITERAL => ax_fixed_literal,
            FIXED_ADD => ax_fixed_add,
            FIXED_SUB => ax_fixed_sub,
            FIXED_MUL => ax_fixed_mul,
            FIXED_DIV => ax_fixed_div,
            FIXED_REM => ax_fixed_rem,
            FIXED_AND => ax_fixed_and,
            FIXED_OR => ax_fixed_or,
            FIXED_XOR => ax_fixed_xor,
            FIXED_SHL => ax_fixed_shl,
            FIXED_SHR => ax_fixed_shr,
            FIXED_POW => ax_fixed_pow,
            FIXED_NEG => ax_fixed_neg,
            FIXED_NOT => ax_fixed_not,
            FORMAT_FIXED => ax_format_fixed,
            CONCAT => ax_concat,
            COMPARE_FIXED => ax_compare_fixed,
            COMPARE_SCALAR => ax_compare_scalar,
            CHECK_NULL => ax_check_null,
            LOGIC => ax_logic,
            FORMAT_SCALAR => ax_format_scalar,
            SIN => ax_math_sin,
            COS => ax_math_cos,
            TAN => ax_math_tan,
            ASIN => ax_math_asin,
            ACOS => ax_math_acos,
            ATAN => ax_math_atan,
            ATAN2 => ax_math_atan2,
            SQRT => ax_math_sqrt,
            EXP => ax_math_exp,
            LN => ax_math_ln,
            LOG10 => ax_math_log10,
            ABS => ax_math_abs,
            FLOOR => ax_math_floor,
            CEIL => ax_math_ceil,
            ROUND => ax_math_round,
            POW => ax_math_pow,
            MIN => ax_math_min,
            MAX => ax_math_max,
            READ_TEXT => ax_fio_read_text,
            WRITE_TEXT => ax_fio_write_text,
            EXISTS => ax_fio_exists,
            BOOL_LITERAL => ax_bool_literal,
            CHAR_LITERAL => ax_char_literal,
            REAL_LITERAL => ax_real_literal,
            REAL_ADD => ax_real_add,
            REAL_SUB => ax_real_sub,
            REAL_MUL => ax_real_mul,
            REAL_DIV => ax_real_div,
            REAL_REM => ax_real_rem,
            REAL_POW => ax_real_pow,
            REAL_NEG => ax_real_neg,
            COMPARE_REAL => ax_compare_real,
            FORMAT_REAL => ax_format_real,
            INDEX_FIXED => ax_array_index_fixed,
            SET_FIXED => ax_array_set_fixed,
            SLICE_FIXED => ax_array_slice_fixed,
            FORMAT_FIXED_ARRAY => ax_format_fixed_array,
            CAST_FIXED => ax_cast_fixed,
            CAST_FIXED_REAL => ax_cast_fixed_real,
            CAST_REAL => ax_cast_real,
            INTEGER_LITERAL => ax_integer_literal,
            INTEGER_ADD => ax_integer_add,
            INTEGER_SUB => ax_integer_sub,
            INTEGER_MUL => ax_integer_mul,
            INTEGER_REM => ax_integer_rem,
            INTEGER_AND => ax_integer_and,
            INTEGER_OR => ax_integer_or,
            INTEGER_XOR => ax_integer_xor,
            INTEGER_SHL => ax_integer_shl,
            INTEGER_SHR => ax_integer_shr,
            INTEGER_NEG => ax_integer_neg,
            INTEGER_NOT => ax_integer_not,
            FORMAT_INTEGER => ax_format_integer,
            COMPARE_INTEGER => ax_compare_integer,
            ARRAY_APPEND => ax_array_append,
            COPY => ax_copy,
        }
    };
}

pub(crate) use runtime_entries;

pub fn numeric(ty: u32) -> bool {
    (I8..=DECIMAL).contains(&ty)
}

pub fn fixed_integer(ty: u32) -> bool {
    (I8..=U128).contains(&ty)
}

pub fn native_real(ty: u32) -> bool {
    matches!(ty, R32 | R64)
}

pub fn real_binary(op: &str) -> Option<u32> {
    Some(match op {
        "+" => REAL_ADD,
        "-" => REAL_SUB,
        "*" => REAL_MUL,
        "/" => REAL_DIV,
        "%" => REAL_REM,
        "**" => REAL_POW,
        _ => return None,
    })
}

pub fn integer_binary(op: &str) -> Option<u32> {
    Some(match op {
        "+" => INTEGER_ADD,
        "-" => INTEGER_SUB,
        "*" => INTEGER_MUL,
        "%" => INTEGER_REM,
        "&" => INTEGER_AND,
        "|" => INTEGER_OR,
        "^" => INTEGER_XOR,
        "<<" => INTEGER_SHL,
        ">>" => INTEGER_SHR,
        _ => return None,
    })
}

pub fn fixed_binary(op: &str) -> Option<u32> {
    Some(match op {
        "+" => FIXED_ADD,
        "-" => FIXED_SUB,
        "*" => FIXED_MUL,
        "/" => FIXED_DIV,
        "%" => FIXED_REM,
        "&" => FIXED_AND,
        "|" => FIXED_OR,
        "^" => FIXED_XOR,
        "<<" => FIXED_SHL,
        ">>" => FIXED_SHR,
        "**" => FIXED_POW,
        _ => return None,
    })
}

pub fn precision(digits: u32, base: u32) -> u64 {
    (u64::from(digits) << 32) | u64::from(base)
}

pub fn operation(ty: u32, precision: u64) -> u64 {
    (precision << 8) | u64::from(ty)
}
