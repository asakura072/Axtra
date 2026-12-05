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
pub const D8: u32 = 23;
pub const D16: u32 = 24;
pub const D32: u32 = 25;
pub const D64: u32 = 26;
pub const D128: u32 = 27;
pub const MATH_EXPR: u32 = 28;
pub const GUI_CONTROL: u32 = 29;
pub const MATH_CONDITION: u32 = 30;
pub const MATH_SET: u32 = 31;
pub const MATH_DISTRIBUTION: u32 = 32;
pub const WRAP: u64 = 1 << 63;
pub const MAX_NUMERIC_WIDTH: usize = 65_536;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WidthKind {
    Signed = 1,
    Unsigned = 2,
    Decimal = 3,
}

pub fn width_type(kind: WidthKind, width: usize) -> Option<u32> {
    if !(1..=MAX_NUMERIC_WIDTH).contains(&width) {
        return None;
    }
    let first = match kind {
        WidthKind::Signed => I8,
        WidthKind::Unsigned => U8,
        WidthKind::Decimal => D8,
    };
    if matches!(width, 8 | 16 | 32 | 64 | 128) {
        Some(first + width.ilog2() - 3)
    } else {
        Some(((kind as u32) << 24) | width as u32)
    }
}

pub fn parameter_width(code: u32) -> Option<(WidthKind, usize)> {
    let kind = match code >> 24 {
        1 => WidthKind::Signed,
        2 => WidthKind::Unsigned,
        3 => WidthKind::Decimal,
        _ => return None,
    };
    let width = (code & 0x00ff_ffff) as usize;
    (width_type(kind, width) == Some(code)).then_some((kind, width))
}

pub fn integer_width(code: u32) -> Option<(usize, bool)> {
    int_width(code).or_else(|| match parameter_width(code)? {
        (WidthKind::Signed, width) => Some((width, true)),
        (WidthKind::Unsigned, width) => Some((width, false)),
        _ => None,
    })
}

pub fn decimal_width(code: u32) -> Option<usize> {
    match code {
        D8..=D128 => Some(8 << (code - D8)),
        _ => match parameter_width(code)? {
            (WidthKind::Decimal, width) => Some(width),
            _ => None,
        },
    }
}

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
pub const CLI_GET: u32 = 114;
pub const CLI_DEFAULT: u32 = 115;
pub const ENV_ARGS: u32 = 116;
pub const STD_ASSERT: u32 = 117;
pub const REPLACE_EXTENSION: u32 = 118;
pub const CLI_PARSE_PROCESS: u32 = 119;
pub const SINH: u32 = 120;
pub const COSH: u32 = 121;
pub const TANH: u32 = 122;
pub const TRUNC: u32 = 123;
pub const LOG: u32 = 124;
pub const LOG2: u32 = 125;
pub const HYPOT: u32 = 126;
pub const CLAMP: u32 = 127;
pub const SUM: u32 = 128;
pub const MEAN: u32 = 129;
pub const MEDIAN: u32 = 130;
pub const VARIANCE: u32 = 131;
pub const STD_DEV: u32 = 132;
pub const FOPEN: u32 = 133;
pub const FCREATE: u32 = 134;
pub const FREAD: u32 = 135;
pub const FWRITE: u32 = 136;
pub const FREAD_ALL: u32 = 137;
pub const FWRITE_ALL: u32 = 138;
pub const FSEEK: u32 = 139;
pub const FTELL: u32 = 140;
pub const FFLUSH: u32 = 141;
pub const FCLOSE: u32 = 142;
pub const IS_FILE: u32 = 143;
pub const IS_DIR: u32 = 144;
pub const CREATE_DIR: u32 = 145;
pub const CREATE_DIRS: u32 = 146;
pub const REMOVE_FILE: u32 = 147;
pub const REMOVE_DIR: u32 = 148;
pub const RENAME: u32 = 149;
pub const FILE_COPY: u32 = 150;
pub const METADATA: u32 = 151;
pub const READ_DIR: u32 = 152;
pub const PATH_JOIN: u32 = 153;
pub const PARENT: u32 = 154;
pub const FILENAME: u32 = 155;
pub const EXTENSION: u32 = 156;
pub const ABSOLUTE: u32 = 157;
pub const NORMALIZE: u32 = 158;
pub const IO_READ_LINE: u32 = 159;
pub const IO_READ: u32 = 160;
pub const IO_WRITE: u32 = 161;
pub const IO_WRITE_LINE: u32 = 162;
pub const IO_FLUSH: u32 = 163;
pub const TIME_NOW: u32 = 164;
pub const MONOTONIC: u32 = 165;
pub const SLEEP: u32 = 166;
pub const SLEEP_UNTIL: u32 = 167;
pub const ELAPSED: u32 = 168;
pub const TIMESTAMP: u32 = 169;
pub const LOCAL_TIME: u32 = 170;
pub const UTC_TIME: u32 = 171;
pub const READ_KEY: u32 = 172;
pub const POLL_KEY: u32 = 173;
pub const READ_EVENT: u32 = 174;
pub const POLL_EVENT: u32 = 175;
pub const SET_RAW_MODE: u32 = 176;
pub const RESTORE_MODE: u32 = 177;
pub const TCP_CONNECT: u32 = 178;
pub const TCP_LISTEN: u32 = 179;
pub const UDP_BIND: u32 = 180;
pub const RESOLVE: u32 = 181;
pub const NET_ACCEPT: u32 = 182;
pub const NET_READ: u32 = 183;
pub const NET_WRITE: u32 = 184;
pub const NET_SHUTDOWN: u32 = 185;
pub const NET_CLOSE: u32 = 186;
pub const LOCAL_ADDRESS: u32 = 187;
pub const REMOTE_ADDRESS: u32 = 188;
pub const SET_TIMEOUT: u32 = 189;
pub const SET_NONBLOCKING: u32 = 190;
pub const SEND_TO: u32 = 191;
pub const RECV_FROM: u32 = 192;
pub const PSPAWN: u32 = 193;
pub const PCURRENT_ID: u32 = 194;
pub const PROC_WAIT: u32 = 195;
pub const TRY_WAIT: u32 = 196;
pub const TERMINATE: u32 = 197;
pub const KILL: u32 = 198;
pub const EXIT_CODE: u32 = 199;
pub const PCLOSE: u32 = 200;
pub const PROC_EXIT: u32 = 201;
pub const TSPAWN: u32 = 202;
pub const TCURRENT_ID: u32 = 203;
pub const TYIELD: u32 = 204;
pub const TJOIN: u32 = 205;
pub const TDETACH: u32 = 206;
pub const TIS_FINISHED: u32 = 207;
pub const MUTEX_NEW: u32 = 208;
pub const MUTEX_LOCK: u32 = 209;
pub const TRY_LOCK: u32 = 210;
pub const UNLOCK: u32 = 211;
pub const RWLOCK_NEW: u32 = 212;
pub const READ_LOCK: u32 = 213;
pub const WRITE_LOCK: u32 = 214;
pub const SEMAPHORE_NEW: u32 = 215;
pub const ACQUIRE: u32 = 216;
pub const RELEASE: u32 = 217;
pub const CHANNEL_NEW: u32 = 218;
pub const CHANNEL_SEND: u32 = 219;
pub const RECEIVE: u32 = 220;
pub const TRY_RECEIVE: u32 = 221;
pub const CHANNEL_CLOSE: u32 = 222;
pub const SYNC_CLOSE: u32 = 223;
pub const READ_CLIPBOARD: u32 = 224;
pub const WRITE_CLIPBOARD: u32 = 225;
pub const CLEAR_CLIPBOARD: u32 = 226;
pub const HAS_CLIPBOARD: u32 = 227;
pub const GET_ENV: u32 = 228;
pub const SET_ENV: u32 = 229;
pub const REMOVE_ENV: u32 = 230;
pub const CURRENT_DIR: u32 = 231;
pub const SET_CURRENT_DIR: u32 = 232;
pub const TEMP_DIR: u32 = 233;
pub const HOME_DIR: u32 = 234;
pub const INTEGER_POW: u32 = 235;
pub const DIVMOD: u32 = 236;
pub const RNG: u32 = 237;
pub const BBS: u32 = 238;
pub const RANDINT: u32 = 239;
pub const RANDREAL: u32 = 240;
pub const RANDBITS: u32 = 241;
pub const RANDBITS_EXACT: u32 = 242;
pub const RANDBYTES: u32 = 243;
pub const SECURE_BYTES: u32 = 244;
pub const COIN: u32 = 245;
pub const CHANCE: u32 = 246;
pub const CHOICE: u32 = 247;
pub const SAMPLE: u32 = 248;
pub const SAMPLE_REPLACE: u32 = 249;
pub const SHUFFLE: u32 = 250;
pub const WEIGHTED_CHOICE: u32 = 251;
pub const WEIGHTED_SAMPLER: u32 = 252;
pub const RAND_NORMAL: u32 = 253;
pub const RAND_EXPONENTIAL: u32 = 254;
pub const RAND_BINOMIAL: u32 = 255;
pub const RAND_POISSON: u32 = 256;
pub const RNG_SEED: u32 = 258;
pub const RNG_KEY: u32 = 259;
pub const RNG_SYSTEM: u32 = 260;
pub const BBS_SEED: u32 = 261;
pub const BBS_SYSTEM: u32 = 262;
pub const BBS_STATE: u32 = 263;
pub const BBS_CUSTOM_SYSTEM: u32 = 264;
pub const BBS_CUSTOM_SEED: u32 = 265;
pub const BBS_CUSTOM_STATE: u32 = 266;
pub const PAT_LITERAL: u32 = 267;
pub const PAT_RANGE: u32 = 268;
pub const PAT_CLASS: u32 = 269;
pub const PAT_ANY: u32 = 270;
pub const PAT_REPEAT: u32 = 271;
pub const PAT_COMBINE: u32 = 272;
pub const PAT_NOT: u32 = 273;
pub const PAT_ENCODED: u32 = 274;
pub const TEXT_CONTAINS: u32 = 275;
pub const TEXT_STARTS: u32 = 276;
pub const TEXT_ENDS: u32 = 277;
pub const TEXT_FIND: u32 = 278;
pub const TEXT_SPLIT: u32 = 279;
pub const TEXT_REPLACE: u32 = 280;
pub const TEXT_REMOVE: u32 = 281;
pub const TEXT_REMOVE_PREFIX: u32 = 282;
pub const TEXT_REMOVE_SUFFIX: u32 = 283;
pub const TEXT_JOIN: u32 = 284;
pub const TEXT_OPTIONS: u32 = 285;
pub const PAT_UNICODE: u32 = 286;
pub const PAT_UTF: u32 = 287;
pub const PAT_COUNT: u32 = 288;
// Keep these in the same order as TEXT_CONTAINS through TEXT_REMOVE_SUFFIX.
pub const TEXT_LITERAL_CONTAINS: u32 = 289;
pub const TEXT_LITERAL_STARTS: u32 = 290;
pub const TEXT_LITERAL_ENDS: u32 = 291;
pub const TEXT_LITERAL_FIND: u32 = 292;
pub const TEXT_LITERAL_SPLIT: u32 = 293;
pub const TEXT_LITERAL_REPLACE: u32 = 294;
pub const TEXT_LITERAL_REMOVE: u32 = 295;
pub const TEXT_LITERAL_REMOVE_PREFIX: u32 = 296;
pub const TEXT_LITERAL_REMOVE_SUFFIX: u32 = 297;
pub const PAT_REGEX: u32 = 298;
pub const STR_LEN: u32 = 299;
pub const DYNAMIC_LEN: u32 = 300;
pub const ARRAY_FREE: u32 = 301;
pub const BOUNDED_DECIMAL_LITERAL: u32 = 302;
pub const BOUNDED_DECIMAL_BINARY: u32 = 303;
pub const BOUNDED_DECIMAL_NEG: u32 = 304;
pub const BOUNDED_DECIMAL_CAST: u32 = 305;
pub const INTEGER_OVERFLOW_FAULT: u32 = 306;
pub const WIDTH_INTEGER_BINARY: u32 = 307;
pub const ARRAY_INSERT: u32 = 308;
pub const ARRAY_REMOVE: u32 = 309;
pub const ARRAY_SWAP: u32 = 310;
pub const ARRAY_SORT: u32 = 311;
pub const RAND_DEFAULT: u64 = u64::MAX - 2;
pub const NATIVE_POINTER: u32 = 22;
// Compiler-only layout queries. LLVM folds these using the target data layout.
pub const LAYOUT_SIZE: u32 = 500;
pub const LAYOUT_ALIGN: u32 = 501;
pub const LAYOUT_OFFSET: u32 = 502;
pub const MATH_PRIME: u32 = 520;
pub const MATH_PRIMEPI: u32 = 521;
pub const MATH_ISPRIME: u32 = 522;
pub const MATH_NEXTPRIME: u32 = 523;
pub const MATH_PREVPRIME: u32 = 524;
pub const MATH_GCD: u32 = 525;
pub const MATH_LCM: u32 = 526;
pub const MATH_XGCD: u32 = 527;
pub const MATH_POWMOD: u32 = 528;
pub const MATH_MODINV: u32 = 529;
pub const MATH_FACTORIAL: u32 = 530;
pub const MATH_PERM: u32 = 531;
pub const MATH_COMB: u32 = 532;
pub const MATH_CATALAN: u32 = 533;
pub const MATH_STIRLING1: u32 = 534;
pub const MATH_STIRLING2: u32 = 535;
pub const MATH_FIB: u32 = 536;
pub const MATH_LUCAS: u32 = 537;
pub const MATH_CRT: u32 = 538;
pub const SYMBOL_NEW: u32 = 540;
pub const SYMBOL_CALL: u32 = 541;
pub const SYMBOL_BINARY: u32 = 542;
pub const SYMBOL_CAST: u32 = 543;
pub const SYMBOL_DIFF: u32 = 544;
pub const SYMBOL_INTEGRATE: u32 = 545;
pub const SYMBOL_LIMIT: u32 = 546;
pub const SYMBOL_SOLVE: u32 = 547;
pub const SYMBOL_FACTOR: u32 = 548;
pub const SYMBOL_SERIES: u32 = 549;
pub const GUI_CREATE: u32 = 560;
pub const GUI_GET: u32 = 561;
pub const GUI_SET: u32 = 562;
pub const GUI_LISTEN: u32 = 563;
pub const GUI_POLL: u32 = 564;
pub const GUI_EVENT_ARG: u32 = 565;
pub const GUI_DESTROY: u32 = 566;
pub const GUI_CLOSE: u32 = 567;
pub const GUI_MESSAGE_BOX: u32 = 568;
pub const GUI_CONFIRM_BOX: u32 = 569;
pub const GUI_SELECT_FILE: u32 = 570;
pub const GUI_SELECT_FILES: u32 = 571;
pub const GUI_SELECT_DIR: u32 = 572;
pub const GUI_SAVE_FILE: u32 = 573;
pub const MATH_FACTORINT: u32 = 575;
pub const MATH_DIVISORS: u32 = 576;
pub const MATH_TOTIENT: u32 = 577;
pub const MATH_MOBIUS: u32 = 578;
pub const MATH_DIVISOR_COUNT: u32 = 579;
pub const MATH_DIVISOR_SUM: u32 = 580;
pub const MATH_FIXED_GCD: u32 = 581;
pub const MATH_FIXED_LCM: u32 = 582;
pub const MATH_FIXED_XGCD: u32 = 583;
pub const MATH_FIXED_POWMOD: u32 = 584;
pub const MATH_FIXED_MODINV: u32 = 585;
pub const MATH_FIXED_ISQRT: u32 = 586;
pub const MATH_FIXED_GCD_MANY: u32 = 587;
pub const MATH_FIXED_IS_COPRIME: u32 = 588;
pub const MATH_DIVISOR_SIGMA: u32 = 589;
pub const MATH_PRIME_NU: u32 = 590;
pub const MATH_PRIME_OMEGA: u32 = 591;
pub const MATH_IS_PERFECT: u32 = 592;
pub const MATH_LIOUVILLE: u32 = 593;
pub const GUI_CAPTURE: u32 = 594;
pub const GUI_INDEX_SET: u32 = 595;
pub const GUI_SELECT_COLOR: u32 = 596;
pub const GUI_SELECT_FONT: u32 = 597;
pub const MATH_DECIMAL: u32 = 598;

macro_rules! factor32_entries {
    ($emit:ident) => {
        $emit! {
            599 MATH_FACTORINT_32 MATH_FACTORINT ax_math_factorint_32,
            600 MATH_DIVISORS_32 MATH_DIVISORS ax_math_divisors_32,
            601 MATH_TOTIENT_32 MATH_TOTIENT ax_math_totient_32,
            602 MATH_MOBIUS_32 MATH_MOBIUS ax_math_mobius_32,
            603 MATH_DIVISOR_COUNT_32 MATH_DIVISOR_COUNT ax_math_divisor_count_32,
            604 MATH_DIVISOR_SUM_32 MATH_DIVISOR_SUM ax_math_divisor_sum_32,
            605 MATH_DIVISOR_SIGMA_32 MATH_DIVISOR_SIGMA ax_math_divisor_sigma_32,
            606 MATH_PRIME_NU_32 MATH_PRIME_NU ax_math_prime_nu_32,
            607 MATH_PRIME_OMEGA_32 MATH_PRIME_OMEGA ax_math_prime_omega_32,
            608 MATH_IS_PERFECT_32 MATH_IS_PERFECT ax_math_is_perfect_32,
            609 MATH_LIOUVILLE_32 MATH_LIOUVILLE ax_math_liouville_32,
            610 MATH_ISPRIME_32 MATH_ISPRIME ax_math_isprime_32,
        }
    };
}

macro_rules! declare_factor32 {
    ($($id:literal $op:ident $wide:ident $entry:ident,)*) => {
        $(pub const $op: u32 = $id;)*

        pub fn factor32_operation(op: u32) -> Option<u32> {
            match op {
                $($wide => Some($op),)*
                _ => None,
            }
        }

        pub const fn factor32_base_operation(op: u32) -> u32 {
            match op {
                $($op => $wide,)*
                _ => panic!("unknown fixed-width factorization operation"),
            }
        }
    };
}

factor32_entries!(declare_factor32);
pub const MATH_GAMMA_RATIONAL: u32 = 611;
pub const MATH_ZETA_RATIONAL: u32 = 612;
pub const MATH_LOGGAMMA_RATIONAL: u32 = 613;
pub const MATH_DIGAMMA_RATIONAL: u32 = 614;
pub const MATH_ERF_RATIONAL: u32 = 615;
pub const MATH_ERFC_RATIONAL: u32 = 616;
pub const SYMBOL_POLYNOMIAL_NEW: u32 = 617;
pub const SYMBOL_POLYNOMIAL_DIFF: u32 = 618;
pub const SYMBOL_POLYNOMIAL_CALL: u32 = 619;
pub const SYMBOL_POLYNOMIAL_CAST: u32 = 620;
pub const SYMBOL_POLYNOMIAL_BINARY: u32 = 621;
pub const SYMBOL_POLYNOMIAL_SCALE: u32 = 622;
pub const SYMBOL_POLYNOMIAL_EQUAL: u32 = 623;
pub const SYMBOL_EVALUATED_TEXT: u32 = 624;
pub const MATH_DECIMAL_ABS: u32 = 625;
pub const MATH_DECIMAL_FLOOR: u32 = 626;
pub const MATH_DECIMAL_CEIL: u32 = 627;
pub const MATH_DECIMAL_TRUNC: u32 = 628;
pub const MATH_DECIMAL_ROUND: u32 = 629;
pub const MATH_DECIMAL_MIN: u32 = 630;
pub const MATH_DECIMAL_MAX: u32 = 631;
pub const MATH_DECIMAL_CLAMP: u32 = 632;

macro_rules! native_math_entries {
    ($emit:ident) => {
        $emit! {
            SIN => llvm("sin", 1),
            COS => llvm("cos", 1),
            TAN => rust(ax_math_native_tan, tan, 1),
            ASIN => rust(ax_math_native_asin, asin, 1),
            ACOS => rust(ax_math_native_acos, acos, 1),
            ATAN => rust(ax_math_native_atan, atan, 1),
            ATAN2 => rust(ax_math_native_atan2, atan2, 2),
            SQRT => llvm("sqrt", 1),
            EXP => llvm("exp", 1),
            LN => llvm("log", 1),
            LOG10 => llvm("log10", 1),
            ABS => llvm("fabs", 1),
            FLOOR => llvm("floor", 1),
            CEIL => llvm("ceil", 1),
            ROUND => llvm("round", 1),
            POW => llvm("pow", 2),
            MIN => rust(ax_math_native_min, min, 2),
            MAX => rust(ax_math_native_max, max, 2),
            SINH => rust(ax_math_native_sinh, sinh, 1),
            COSH => rust(ax_math_native_cosh, cosh, 1),
            TANH => rust(ax_math_native_tanh, tanh, 1),
            TRUNC => llvm("trunc", 1),
            LOG => rust(ax_math_native_log, log, 2),
            LOG2 => llvm("log2", 1),
            HYPOT => rust(ax_math_native_hypot, hypot, 2),
        }
    };
}

#[path = "math_catalog.rs"]
mod math_catalog;
pub(crate) use math_catalog::symplex_entries;
pub(crate) use math_catalog::numeric_domain_entries;

macro_rules! math_opcodes {
    (; $($num:literal $op:ident $entry:ident $group:ident $name:ident($($arg:ident: $kind:ident),*) -> $out:ident $context:ident $body:block;)*) => {
        $(pub const $op: u32 = $num;)*
    };
}

symplex_entries!(math_opcodes);

macro_rules! numeric_domain_opcodes {
    (; $($op:ident $base:ident $entry:ident $original:ident $kind:ident($argument:literal $(, $function:ident)?);)*) => {
        $(pub const $op: u32 = $base + 10_000;)*

        pub fn numeric_domain_operation(op: u32) -> Option<(u32, NumericMathArguments)> {
            match op {
                $($base => Some(($op, NumericMathArguments::$kind($argument))),)*
                _ => None,
            }
        }
    };
}

#[derive(Clone, Copy)]
pub enum NumericMathArguments {
    Rational(u8),
    Modulus(usize),
}

numeric_domain_entries!(numeric_domain_opcodes);

#[allow(unused_macros)]
macro_rules! append_numeric_domain_entries {
    ($emit:ident [$($entries:tt)*]; $($op:ident $base:ident $entry:ident $original:ident $kind:ident($arg:literal $(, $function:ident)?);)*) => {
        $crate::abi::gui_entries! { append_gui_runtime_entries, $emit, [$($entries)* $($op => $entry,)*] }
    };
}
#[allow(unused_imports)]
pub(crate) use append_numeric_domain_entries;

#[allow(unused_macros)]
macro_rules! append_math_runtime_entries {
    ($emit:ident [$($entries:tt)*]; $($num:literal $op:ident $entry:ident $group:ident $name:ident($($arg:ident: $kind:ident),*) -> $out:ident $context:ident $body:block;)*) => {
        $crate::abi::numeric_domain_entries! { append_numeric_domain_entries, $emit, [$($entries)* $($op => $entry,)*] }
    };
}
#[allow(unused_imports)]
pub(crate) use append_math_runtime_entries;

#[allow(unused_macros)]
macro_rules! core_runtime_entries {
    ($emit:ident [$($entries:tt)*]; $($math:tt)*) => { $emit! { $($entries)* } };
}
#[allow(unused_imports)]
pub(crate) use core_runtime_entries;

#[allow(unused_macros)]
macro_rules! append_gui_runtime_entries {
    ($emit:ident [$($entries:tt)*]; $($gui:tt)*) => { $emit! { $($entries)* $($gui)* } };
}
#[allow(unused_imports)]
pub(crate) use append_gui_runtime_entries;

macro_rules! gui_entries {
    ($emit:ident $(, $preamble:tt)*) => {
        $emit! {
            $($preamble)*;
            GUI_CREATE => ax_gui_create,
            GUI_GET => ax_gui_get,
            GUI_SET => ax_gui_set,
            GUI_LISTEN => ax_gui_listen,
            GUI_POLL => ax_gui_poll,
            GUI_EVENT_ARG => ax_gui_event_arg,
            GUI_DESTROY => ax_gui_destroy_component,
            GUI_CLOSE => ax_gui_close_window,
            GUI_MESSAGE_BOX => ax_gui_message_box,
            GUI_CONFIRM_BOX => ax_gui_confirm_box,
            GUI_SELECT_FILE => ax_gui_select_file,
            GUI_SELECT_FILES => ax_gui_select_files,
            GUI_SELECT_DIR => ax_gui_select_dir,
            GUI_SAVE_FILE => ax_gui_save_file,
            GUI_CAPTURE => ax_gui_capture,
            GUI_INDEX_SET => ax_gui_index_set,
            GUI_SELECT_COLOR => ax_gui_select_color,
            GUI_SELECT_FONT => ax_gui_select_font,
        }
    };
}
pub(crate) use gui_entries;

macro_rules! runtime_entries {
    ($emit:ident) => {
        $crate::abi::runtime_entries!($emit, append_math_runtime_entries);
    };
    ($emit:ident, $append:ident) => {
        $crate::abi::symplex_entries! { $append, $emit, [
            ADDRESS => ax_address,
            PTR_LOAD => ax_ptr_load,
            PTR_STORE => ax_ptr_store,
            PTR_OFFSET => ax_ptr_offset,
            PTR_DISTANCE => ax_ptr_distance,
            PTR_COMPARE => ax_ptr_compare,
            PTR_CAST => ax_ptr_cast,
            CLI_PARSE_PROCESS => ax_cli_parse_process,
            CLI_GET => ax_cli_get,
            CLI_DEFAULT => ax_cli_default,
            ENV_ARGS => ax_env_args,
            STD_ASSERT => ax_std_assert,
            MATH_DECIMAL => ax_math_decimal,
            REPLACE_EXTENSION => ax_replace_extension,
            SINH => ax_sinh,
            COSH => ax_cosh,
            TANH => ax_tanh,
            TRUNC => ax_trunc,
            LOG => ax_log,
            LOG2 => ax_log2,
            HYPOT => ax_hypot,
            CLAMP => ax_clamp,
            SUM => ax_sum,
            MEAN => ax_mean,
            MEDIAN => ax_median,
            VARIANCE => ax_variance,
            STD_DEV => ax_std_dev,
            FOPEN => ax_fopen,
            FCREATE => ax_fcreate,
            FREAD => ax_fread,
            FWRITE => ax_fwrite,
            FREAD_ALL => ax_fread_all,
            FWRITE_ALL => ax_fwrite_all,
            FSEEK => ax_fseek,
            FTELL => ax_ftell,
            FFLUSH => ax_fflush,
            FCLOSE => ax_fclose,
            IS_FILE => ax_is_file,
            IS_DIR => ax_is_dir,
            CREATE_DIR => ax_create_dir,
            CREATE_DIRS => ax_create_dirs,
            REMOVE_FILE => ax_remove_file,
            REMOVE_DIR => ax_remove_dir,
            RENAME => ax_rename,
            FILE_COPY => ax_file_copy,
            METADATA => ax_metadata,
            READ_DIR => ax_read_dir,
            PATH_JOIN => ax_path_join,
            PARENT => ax_parent,
            FILENAME => ax_filename,
            EXTENSION => ax_extension,
            ABSOLUTE => ax_absolute,
            NORMALIZE => ax_normalize,
            IO_READ_LINE => ax_io_read_line,
            IO_READ => ax_io_read,
            IO_WRITE => ax_io_write,
            IO_WRITE_LINE => ax_io_write_line,
            IO_FLUSH => ax_io_flush,
            TIME_NOW => ax_time_now,
            MONOTONIC => ax_monotonic,
            SLEEP => ax_sleep,
            SLEEP_UNTIL => ax_sleep_until,
            ELAPSED => ax_elapsed,
            TIMESTAMP => ax_timestamp,
            LOCAL_TIME => ax_local_time,
            UTC_TIME => ax_utc_time,
            READ_KEY => ax_read_key,
            POLL_KEY => ax_poll_key,
            READ_EVENT => ax_read_event,
            POLL_EVENT => ax_poll_event,
            SET_RAW_MODE => ax_set_raw_mode,
            RESTORE_MODE => ax_restore_mode,
            TCP_CONNECT => ax_tcp_connect,
            TCP_LISTEN => ax_tcp_listen,
            UDP_BIND => ax_udp_bind,
            RESOLVE => ax_resolve,
            NET_ACCEPT => ax_net_accept,
            NET_READ => ax_net_read,
            NET_WRITE => ax_net_write,
            NET_SHUTDOWN => ax_net_shutdown,
            NET_CLOSE => ax_net_close,
            LOCAL_ADDRESS => ax_local_address,
            REMOTE_ADDRESS => ax_remote_address,
            SET_TIMEOUT => ax_set_timeout,
            SET_NONBLOCKING => ax_set_nonblocking,
            SEND_TO => ax_send_to,
            RECV_FROM => ax_recv_from,
            PSPAWN => ax_pspawn,
            PCURRENT_ID => ax_pcurrent_id,
            PROC_WAIT => ax_proc_wait,
            TRY_WAIT => ax_try_wait,
            TERMINATE => ax_terminate,
            KILL => ax_kill,
            EXIT_CODE => ax_exit_code,
            PCLOSE => ax_pclose,
            PROC_EXIT => ax_proc_exit,
            TSPAWN => ax_tspawn,
            TCURRENT_ID => ax_tcurrent_id,
            TYIELD => ax_tyield,
            TJOIN => ax_tjoin,
            TDETACH => ax_tdetach,
            TIS_FINISHED => ax_tis_finished,
            MUTEX_NEW => ax_mutex_new,
            MUTEX_LOCK => ax_mutex_lock,
            TRY_LOCK => ax_try_lock,
            UNLOCK => ax_unlock,
            RWLOCK_NEW => ax_rwlock_new,
            READ_LOCK => ax_read_lock,
            WRITE_LOCK => ax_write_lock,
            SEMAPHORE_NEW => ax_semaphore_new,
            ACQUIRE => ax_acquire,
            RELEASE => ax_release,
            CHANNEL_NEW => ax_channel_new,
            CHANNEL_SEND => ax_channel_send,
            RECEIVE => ax_receive,
            TRY_RECEIVE => ax_try_receive,
            CHANNEL_CLOSE => ax_channel_close,
            SYNC_CLOSE => ax_sync_close,
            READ_CLIPBOARD => ax_read_clipboard,
            WRITE_CLIPBOARD => ax_write_clipboard,
            CLEAR_CLIPBOARD => ax_clear_clipboard,
            HAS_CLIPBOARD => ax_has_clipboard,
            GET_ENV => ax_get_env,
            SET_ENV => ax_set_env,
            REMOVE_ENV => ax_remove_env,
            CURRENT_DIR => ax_current_dir,
            SET_CURRENT_DIR => ax_set_current_dir,
            TEMP_DIR => ax_temp_dir,
            HOME_DIR => ax_home_dir,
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
            INTEGER_POW => ax_integer_pow,
            DIVMOD => ax_divmod,
            RNG => ax_rng,
            RNG_SEED => ax_rng_seed,
            RNG_KEY => ax_rng_key,
            RNG_SYSTEM => ax_rng_system,
            BBS => ax_bbs,
            BBS_SEED => ax_bbs_seed,
            BBS_SYSTEM => ax_bbs_system,
            BBS_STATE => ax_bbs_state,
            BBS_CUSTOM_SYSTEM => ax_bbs_custom_system,
            BBS_CUSTOM_SEED => ax_bbs_custom_seed,
            BBS_CUSTOM_STATE => ax_bbs_custom_state,
            PAT_LITERAL => ax_pat_literal,
            PAT_RANGE => ax_pat_range,
            PAT_CLASS => ax_pat_class,
            PAT_ANY => ax_pat_any,
            PAT_REPEAT => ax_pat_repeat,
            PAT_COMBINE => ax_pat_combine,
            PAT_NOT => ax_pat_not,
            PAT_ENCODED => ax_pat_encoded,
            TEXT_CONTAINS => ax_text_contains,
            TEXT_STARTS => ax_text_starts,
            TEXT_ENDS => ax_text_ends,
            TEXT_FIND => ax_text_find,
            TEXT_SPLIT => ax_text_split,
            TEXT_REPLACE => ax_text_replace,
            TEXT_REMOVE => ax_text_remove,
            TEXT_REMOVE_PREFIX => ax_text_remove_prefix,
            TEXT_REMOVE_SUFFIX => ax_text_remove_suffix,
            TEXT_JOIN => ax_text_join,
            TEXT_OPTIONS => ax_text_options,
            PAT_UNICODE => ax_pat_unicode,
            PAT_UTF => ax_pat_utf,
            PAT_COUNT => ax_pat_count,
            TEXT_LITERAL_CONTAINS => ax_text_literal_contains,
            TEXT_LITERAL_STARTS => ax_text_literal_starts,
            TEXT_LITERAL_ENDS => ax_text_literal_ends,
            TEXT_LITERAL_FIND => ax_text_literal_find,
            TEXT_LITERAL_SPLIT => ax_text_literal_split,
            TEXT_LITERAL_REPLACE => ax_text_literal_replace,
            TEXT_LITERAL_REMOVE => ax_text_literal_remove,
            TEXT_LITERAL_REMOVE_PREFIX => ax_text_literal_remove_prefix,
            TEXT_LITERAL_REMOVE_SUFFIX => ax_text_literal_remove_suffix,
            PAT_REGEX => ax_pat_regex,
            STR_LEN => ax_str_length,
            DYNAMIC_LEN => ax_dynamic_length,
            ARRAY_FREE => ax_array_free,
            BOUNDED_DECIMAL_LITERAL => ax_bounded_decimal_literal,
            BOUNDED_DECIMAL_BINARY => ax_bounded_decimal_binary,
            BOUNDED_DECIMAL_NEG => ax_bounded_decimal_neg,
            BOUNDED_DECIMAL_CAST => ax_bounded_decimal_cast,
            MATH_PRIME => ax_math_prime,
            MATH_PRIMEPI => ax_math_primepi,
            MATH_ISPRIME => ax_math_isprime,
            MATH_NEXTPRIME => ax_math_nextprime,
            MATH_PREVPRIME => ax_math_prevprime,
            MATH_GCD => ax_math_gcd,
            MATH_LCM => ax_math_lcm,
            MATH_XGCD => ax_math_extended_gcd,
            MATH_POWMOD => ax_math_powmod,
            MATH_MODINV => ax_math_modinv,
            MATH_FACTORIAL => ax_math_factorial,
            MATH_PERM => ax_math_permutation,
            MATH_COMB => ax_math_combination,
            MATH_CATALAN => ax_math_catalan,
            MATH_STIRLING1 => ax_math_stirling1,
            MATH_STIRLING2 => ax_math_stirling2,
            MATH_FIB => ax_math_fibonacci,
            MATH_LUCAS => ax_math_lucas,
            MATH_CRT => ax_math_crt,
            SYMBOL_NEW => ax_math_expr,
            SYMBOL_CALL => ax_math_apply,
            SYMBOL_BINARY => ax_math_expr_op,
            SYMBOL_CAST => ax_math_expr_cast,
            SYMBOL_DIFF => ax_math_diff,
            SYMBOL_INTEGRATE => ax_math_integrate,
            SYMBOL_LIMIT => ax_math_limit,
            SYMBOL_SOLVE => ax_math_solve,
            SYMBOL_FACTOR => ax_math_factor,
            SYMBOL_SERIES => ax_math_series,
            MATH_FACTORINT => ax_math_factorint,
            MATH_DIVISORS => ax_math_divisors,
            MATH_TOTIENT => ax_math_totient,
            MATH_MOBIUS => ax_math_mobius,
            MATH_DIVISOR_COUNT => ax_math_divisor_count,
            MATH_DIVISOR_SUM => ax_math_divisor_sum,
            MATH_FIXED_GCD => ax_math_fixed_gcd,
            MATH_FIXED_LCM => ax_math_fixed_lcm,
            MATH_FIXED_XGCD => ax_math_fixed_extended_gcd,
            MATH_FIXED_POWMOD => ax_math_fixed_powmod,
            MATH_FIXED_MODINV => ax_math_fixed_modinv,
            MATH_FIXED_ISQRT => ax_math_fixed_isqrt,
            MATH_FIXED_GCD_MANY => ax_math_fixed_gcd_many,
            MATH_FIXED_IS_COPRIME => ax_math_fixed_is_coprime,
            MATH_DIVISOR_SIGMA => ax_math_divisor_sigma,
            MATH_PRIME_NU => ax_math_primenu,
            MATH_PRIME_OMEGA => ax_math_primeomega,
            MATH_IS_PERFECT => ax_math_is_perfect,
            MATH_LIOUVILLE => ax_math_liouville,
            MATH_FACTORINT_32 => ax_math_factorint_32,
            MATH_DIVISORS_32 => ax_math_divisors_32,
            MATH_TOTIENT_32 => ax_math_totient_32,
            MATH_MOBIUS_32 => ax_math_mobius_32,
            MATH_DIVISOR_COUNT_32 => ax_math_divisor_count_32,
            MATH_DIVISOR_SUM_32 => ax_math_divisor_sum_32,
            MATH_DIVISOR_SIGMA_32 => ax_math_divisor_sigma_32,
            MATH_PRIME_NU_32 => ax_math_prime_nu_32,
            MATH_PRIME_OMEGA_32 => ax_math_prime_omega_32,
            MATH_IS_PERFECT_32 => ax_math_is_perfect_32,
            MATH_LIOUVILLE_32 => ax_math_liouville_32,
            MATH_ISPRIME_32 => ax_math_isprime_32,
            MATH_GAMMA_RATIONAL => ax_math_gamma_rational,
            MATH_ZETA_RATIONAL => ax_math_zeta_rational,
            MATH_LOGGAMMA_RATIONAL => ax_math_loggamma_rational,
            MATH_DIGAMMA_RATIONAL => ax_math_digamma_rational,
            MATH_ERF_RATIONAL => ax_math_erf_rational,
            MATH_ERFC_RATIONAL => ax_math_erfc_rational,
            SYMBOL_POLYNOMIAL_NEW => ax_math_polynomial_expr,
            SYMBOL_POLYNOMIAL_DIFF => ax_math_polynomial_diff,
            SYMBOL_POLYNOMIAL_CALL => ax_math_polynomial_apply,
            SYMBOL_POLYNOMIAL_CAST => ax_math_polynomial_cast,
            SYMBOL_POLYNOMIAL_BINARY => ax_math_polynomial_binary,
            SYMBOL_POLYNOMIAL_SCALE => ax_math_polynomial_scale,
            SYMBOL_POLYNOMIAL_EQUAL => ax_math_polynomial_equal,
            SYMBOL_EVALUATED_TEXT => ax_math_evaluated_text,
            MATH_DECIMAL_ABS => ax_math_decimal_abs,
            MATH_DECIMAL_FLOOR => ax_math_decimal_floor,
            MATH_DECIMAL_CEIL => ax_math_decimal_ceil,
            MATH_DECIMAL_TRUNC => ax_math_decimal_trunc,
            MATH_DECIMAL_ROUND => ax_math_decimal_round,
            MATH_DECIMAL_MIN => ax_math_decimal_min,
            MATH_DECIMAL_MAX => ax_math_decimal_max,
            MATH_DECIMAL_CLAMP => ax_math_decimal_clamp,
            INTEGER_OVERFLOW_FAULT => ax_integer_overflow,
            WIDTH_INTEGER_BINARY => ax_width_integer_binary,
            RANDINT => ax_randint,
            RANDREAL => ax_randreal,
            RANDBITS => ax_randbits,
            RANDBITS_EXACT => ax_randbits_exact,
            RANDBYTES => ax_randbytes,
            SECURE_BYTES => ax_secure_bytes,
            COIN => ax_coin,
            CHANCE => ax_chance,
            CHOICE => ax_choice,
            SAMPLE => ax_sample,
            SAMPLE_REPLACE => ax_sample_replace,
            SHUFFLE => ax_shuffle,
            WEIGHTED_CHOICE => ax_weighted_choice,
            WEIGHTED_SAMPLER => ax_weighted_sampler,
            RAND_NORMAL => ax_rand_normal,
            RAND_EXPONENTIAL => ax_rand_exponential,
            RAND_BINOMIAL => ax_rand_binomial,
            RAND_POISSON => ax_rand_poisson,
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
            ARRAY_INSERT => ax_array_insert,
            ARRAY_REMOVE => ax_array_remove,
            ARRAY_SWAP => ax_array_swap,
            ARRAY_SORT => ax_array_sort,
            COPY => ax_copy,
        ] }
    };
}

pub(crate) use {native_math_entries, runtime_entries};

pub fn numeric(ty: u32) -> bool {
    (I8..=DECIMAL).contains(&ty) || bounded_decimal(ty) || parameter_width(ty).is_some()
}

pub fn int_width(ty: u32) -> Option<(usize, bool)> {
    match ty {
        I8..=I128 => Some((8_usize << (ty - I8), true)),
        U8..=U128 => Some((8_usize << (ty - U8), false)),
        _ => None,
    }
}

pub fn bounded_decimal(ty: u32) -> bool {
    decimal_width(ty).is_some()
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
    // The low byte retains the existing scalar encoding. For a parameterized
    // width, its reserved value marks the following four bytes as a type code.
    if parameter_width(ty).is_some() {
        (u64::from(ty) << 8) | 255
    } else {
        (precision << 8) | u64::from(ty)
    }
}
