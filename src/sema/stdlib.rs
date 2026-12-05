use super::*;

pub(super) enum Constant {
    Target(system::TargetField),
    Real(f64),
}

pub(super) fn constant(path: &[String]) -> Option<Constant> {
    use system::TargetField::{Arch, Compiler, Os};
    let (module, name) = if let [name] = path {
        ("", name.as_str())
    } else if let [module, name] = without_std(path) {
        (module.as_str(), name.as_str())
    } else {
        return None;
    };
    Some(match (module, name) {
        ("" | "sys", "os") => Constant::Target(Os),
        ("" | "sys", "arch") => Constant::Target(Arch),
        ("" | "sys", "compiler") => Constant::Target(Compiler),
        ("" | "math", "pi") => Constant::Real(std::f64::consts::PI),
        ("" | "math", "e") => Constant::Real(std::f64::consts::E),
        _ => return None,
    })
}

#[derive(Clone, Copy)]
enum Kind {
    Void,
    Text,
    Bool,
    Int,
    Big,
    Bigs,
    ExtendedGcd,
    Factors,
    Expr,
    Scalar,
    Rational,
    Symbol,
    Scalars,
    Rationals,
    RationalRows,
    RationalMatrix,
    Modulus,
    Expressions,
    Matrix,
    MatrixOperand,
    ExprMatrix,
    Matrices,
    Symbols,
    Reals,
    RealArray,
    RealMatrix,
    Ints,
    Nat,
    Nats,
    Unsigneds,
    Bools,
    BoolMatrix,
    BigMatrix,
    Condition,
    Conditions,
    Set,
    Distribution,
    TestResult,
    LinearProgram,
    MellinResult,
    AnovaResult,
    PcaResult,
    ProofResult,
    ClassGroupResult,
    CoxResult,
    LogitResult,
    MnLogitResult,
    OrderedLogitResult,
    LeastSquaresResult,
    Control,
    Uint,
    Real,
    Bytes,
    Strings,
    Numbers,
    Metadata,
    Datagram,
    Event,
}

impl Kind {
    fn ty(self) -> Ty {
        let array = |ty| Ty::Array(Box::new(ty), None);
        let record = |fields: &[(&str, Ty)]| {
            let fields = fields
                .iter()
                .map(|(name, ty)| (name.to_string(), ty.clone()))
                .collect();
            Ty::Record(String::new(), vec![], Some(fields))
        };
        match self {
            Self::Void => Ty::Void,
            Self::Text => STR_T,
            Self::Bool => BOOL_T,
            Self::Int => INT_T,
            Self::Big | Self::Modulus => Ty::Scalar(INTEGER),
            Self::Bigs => array(Ty::Scalar(INTEGER)),
            Self::Expr => Ty::Scalar(MATH_EXPR),
            Self::Scalar | Self::Rational => ANY_T,
            Self::Symbol => STR_T,
            Self::Scalars | Self::Rationals | Self::RationalRows | Self::RationalMatrix => array(ANY_T),
            Self::Expressions => array(Ty::Scalar(MATH_EXPR)),
            Self::Matrix | Self::MatrixOperand | Self::Reals | Self::Ints => array(ANY_T),
            Self::ExprMatrix => array(array(Ty::Scalar(MATH_EXPR))),
            Self::Matrices => array(array(array(Ty::Scalar(MATH_EXPR)))),
            Self::Symbols => array(STR_T),
            Self::RealMatrix => array(array(Ty::Scalar(R64))),
            Self::RealArray => array(Ty::Scalar(R64)),
            Self::Nat => Ty::Scalar(U64),
            Self::Nats => array(ANY_T),
            Self::Unsigneds => array(Ty::Scalar(U64)),
            Self::Bools => array(BOOL_T),
            Self::BoolMatrix => array(array(BOOL_T)),
            Self::BigMatrix => array(array(Ty::Scalar(INTEGER))),
            Self::Condition => Ty::Scalar(MATH_CONDITION),
            Self::Conditions => array(Ty::Scalar(MATH_CONDITION)),
            Self::Set => Ty::Scalar(MATH_SET),
            Self::Distribution => Ty::Scalar(MATH_DISTRIBUTION),
            Self::TestResult => record(&[("statistic", Ty::Scalar(MATH_EXPR)), ("p_value", Ty::Scalar(MATH_EXPR)), ("degrees", Ty::Scalar(MATH_EXPR)), ("alternative", STR_T)]),
            Self::LinearProgram => record(&[("status", STR_T), ("point", array(Ty::Scalar(MATH_EXPR))), ("objective", Ty::Scalar(MATH_EXPR)), ("duals", array(Ty::Scalar(MATH_EXPR))), ("farkas", array(Ty::Scalar(MATH_EXPR)))]),
            Self::MellinResult => record(&[("value", Ty::Scalar(MATH_EXPR)), ("condition", Ty::Scalar(MATH_CONDITION))]),
            Self::AnovaResult => record(&[("statistic", Ty::Scalar(MATH_EXPR)), ("p_value", Ty::Scalar(MATH_EXPR)), ("between", Ty::Scalar(U64)), ("within", Ty::Scalar(U64)), ("eta_squared", Ty::Scalar(MATH_EXPR))]),
            Self::PcaResult => record(&[("eigenvalues", array(Ty::Scalar(MATH_EXPR))), ("components", array(array(Ty::Scalar(MATH_EXPR)))), ("explained_variance_ratio", array(Ty::Scalar(MATH_EXPR)))]),
            Self::ProofResult => record(&[("status", STR_T), ("certificate", STR_T), ("variables", array(STR_T)), ("point", array(Ty::Scalar(MATH_EXPR))), ("value", Ty::Scalar(MATH_EXPR))]),
            Self::ClassGroupResult => record(&[("order", Ty::Scalar(INTEGER)), ("invariants", array(Ty::Scalar(INTEGER))), ("generators", array(record(&[("prime", Ty::Scalar(INTEGER)), ("coordinates", array(Ty::Scalar(INTEGER)))])))]),
            Self::CoxResult => record(&[("coefficients", array(Ty::Scalar(R64))), ("standard_errors", array(Ty::Scalar(R64))), ("p_values", array(Ty::Scalar(R64))), ("hazard_ratios", array(Ty::Scalar(R64))), ("covariance", array(array(Ty::Scalar(R64)))), ("log_likelihood", Ty::Scalar(R64))]),
            Self::LogitResult | Self::MnLogitResult | Self::OrderedLogitResult => {
                let real = Ty::Scalar(R64);
                let vector = array(real.clone());
                let matrix = array(vector.clone());
                let parameters = if matches!(self, Self::MnLogitResult) { matrix.clone() } else { vector.clone() };
                let probabilities = if matches!(self, Self::LogitResult) { vector.clone() } else { matrix.clone() };
                let mut fields = vec![
                    ("coefficients", parameters.clone()),
                    ("standard_errors", parameters.clone()),
                    ("z_values", parameters.clone()),
                    ("p_values", parameters),
                    ("log_likelihood", real.clone()),
                    ("null_log_likelihood", real.clone()),
                    ("pseudo_r_squared", real),
                    ("converged", BOOL_T),
                    ("iterations", Ty::Scalar(U64)),
                    ("covariance", matrix),
                    ("fitted_probabilities", probabilities),
                ];
                if matches!(self, Self::OrderedLogitResult) {
                    fields.push(("thresholds", vector));
                }
                record(&fields)
            }
            Self::LeastSquaresResult => {
                let expr = Ty::Scalar(MATH_EXPR);
                let values = array(expr.clone());
                record(&[
                    ("coefficients", values.clone()),
                    ("fitted", values.clone()),
                    ("residuals", values.clone()),
                    ("covariance", array(values)),
                    ("r_squared", expr.clone()),
                    ("adjusted_r_squared", expr.clone()),
                    ("residual_sum_squares", expr.clone()),
                    ("explained_sum_squares", expr.clone()),
                    ("total_sum_squares", expr.clone()),
                    ("residual_mean_square", expr),
                    ("model_degrees", Ty::Scalar(U64)),
                    ("residual_degrees", Ty::Scalar(U64)),
                ])
            }
            Self::Factors => array(record(&[("prime", Ty::Scalar(INTEGER)), ("exp", Ty::Scalar(U32))])),
            Self::Control => Ty::Scalar(GUI_CONTROL),
            Self::ExtendedGcd => record(&[
                ("gcd", Ty::Scalar(INTEGER)),
                ("x", Ty::Scalar(INTEGER)),
                ("y", Ty::Scalar(INTEGER)),
            ]),
            Self::Uint => Ty::Scalar(U64),
            Self::Real => Ty::Scalar(R64),
            Self::Bytes => array(Ty::Scalar(U8)),
            Self::Strings => array(STR_T),
            Self::Numbers => array(ANY_T),
            Self::Metadata => record(&[
                ("size", Ty::Scalar(U64)),
                ("is_file", BOOL_T),
                ("is_dir", BOOL_T),
                ("readonly", BOOL_T),
            ]),
            Self::Datagram => record(&[("data", array(Ty::Scalar(U8))), ("address", STR_T)]),
            Self::Event => record(&[("kind", STR_T), ("key", STR_T)]),
        }
    }
}

struct Function {
    op: u32,
    module: &'static str,
    name: &'static str,
    alias: &'static str,
    params: &'static [Kind],
    param_names: &'static [&'static str],
    result: Kind,
}

macro_rules! symplex_functions {
    (; $($num:literal $op:ident $entry:ident $group:ident $name:ident($($arg:ident: $kind:ident),*) -> $out:ident $context:ident $body:block;)*) => {
        fn symplex_function(path: &[String]) -> Option<&'static Function> {
            let (name, prefix) = without_std(path).split_last()?;
            let group = match prefix {
                [] if path.len() == 1 => None,
                [module] if module == "math" => None,
                [module, group] if module == "math" => Some(group.as_str()),
                _ => return None,
            };
            match name.as_str() {
                $(stringify!($name) if path.len() == 1 || match group {
                    None => foundational_math($op),
                    Some(group) => !foundational_math($op) && group == stringify!($group),
                } => Some(&Function {
                    op: $op, module: "math", name: stringify!($name), alias: "", params: &[$(Kind::$kind),*],
                    param_names: &[$(stringify!($arg)),*], result: Kind::$out,
                }),)*
                _ => None,
            }
        }

        fn symplex_module(group: &str) -> bool {
            [$(stringify!($group)),*].contains(&group)
        }
    }
}

symplex_entries!(symplex_functions);

macro_rules! catalog {
    ($($op:ident => ($module:literal, $name:literal, $alias:literal, [$($param:ident $arg:ident),*], $result:ident),)*) => {
        static FUNCTIONS: &[Function] = &[
            $(Function { op: $op, module: $module, name: $name, alias: $alias, params: &[$(Kind::$param),*], param_names: &[$(stringify!($arg)),*], result: Kind::$result },)*
        ];

        fn short_function(name: &str) -> Option<&'static Function> {
            match name {
                $($name => Some(&Function { op: $op, module: $module, name: $name, alias: $alias, params: &[$(Kind::$param),*], param_names: &[$(stringify!($arg)),*], result: Kind::$result }),)*
                _ => None,
            }
        }
    };
}

catalog! {
    STD_ASSERT => ("", "assert", "", [Bool condition], Void),
    SIN => ("math", "sin", "", [Real x], Real),
    COS => ("math", "cos", "", [Real x], Real),
    TAN => ("math", "tan", "", [Real x], Real),
    ASIN => ("math", "asin", "", [Real x], Real),
    ACOS => ("math", "acos", "", [Real x], Real),
    ATAN => ("math", "atan", "", [Real x], Real),
    ATAN2 => ("math", "atan2", "", [Real y, Real x], Real),
    SQRT => ("math", "sqrt", "", [Real x], Real),
    EXP => ("math", "exp", "", [Real x], Real),
    LN => ("math", "ln", "", [Real x], Real),
    LOG10 => ("math", "log10", "", [Real x], Real),
    ABS => ("math", "abs", "", [Real x], Real),
    FLOOR => ("math", "floor", "", [Real x], Real),
    CEIL => ("math", "ceil", "", [Real x], Real),
    ROUND => ("math", "round", "", [Real x], Real),
    POW => ("math", "pow", "", [Real base, Real exponent], Real),
    MIN => ("math", "min", "", [Real x, Real y], Real),
    MAX => ("math", "max", "", [Real x, Real y], Real),
    SINH => ("math", "sinh", "", [Real x], Real),
    COSH => ("math", "cosh", "", [Real x], Real),
    TANH => ("math", "tanh", "", [Real x], Real),
    TRUNC => ("math", "trunc", "", [Real x], Real),
    LOG => ("math", "log", "", [Real x, Real base], Real),
    LOG2 => ("math", "log2", "", [Real x], Real),
    HYPOT => ("math", "hypot", "", [Real x, Real y], Real),
    CLAMP => ("math", "clamp", "", [Real x, Real low, Real high], Real),
    DIVMOD => ("math", "divmod", "", [], Void),
    SUM => ("math", "sum", "", [Numbers values], Real),
    MEAN => ("math", "mean", "", [Numbers values], Real),
    MEDIAN => ("math", "median", "", [Numbers values], Real),
    VARIANCE => ("math", "variance", "", [Numbers values], Real),
    STD_DEV => ("math", "std_dev", "", [Numbers values], Real),
    READ_TEXT => ("file", "read_text", "", [Text path], Text),
    WRITE_TEXT => ("file", "write_text", "", [Text path, Text text], Void),
    EXISTS => ("file", "exists", "", [Text path], Bool),
    REPLACE_EXTENSION => ("file", "replace_extension", "", [Text path, Text ext], Text),
    FOPEN => ("file", "fopen", "", [Text path, Text mode], Uint),
    FCREATE => ("file", "fcreate", "", [Text path], Uint),
    FREAD => ("file", "fread", "", [Uint handle, Uint size], Bytes),
    FWRITE => ("file", "fwrite", "", [Uint handle, Bytes bytes], Uint),
    FREAD_ALL => ("file", "fread_all", "", [Uint handle], Bytes),
    FWRITE_ALL => ("file", "fwrite_all", "", [Uint handle, Bytes bytes], Void),
    FSEEK => ("file", "fseek", "", [Uint handle, Uint position], Uint),
    FTELL => ("file", "ftell", "", [Uint handle], Uint),
    FFLUSH => ("file", "fflush", "", [Uint handle], Void),
    FCLOSE => ("file", "fclose", "", [Uint handle], Void),
    IS_FILE => ("file", "is_file", "", [Text path], Bool),
    IS_DIR => ("file", "is_dir", "", [Text path], Bool),
    CREATE_DIR => ("file", "create_dir", "", [Text path], Void),
    CREATE_DIRS => ("file", "create_dirs", "", [Text path], Void),
    REMOVE_FILE => ("file", "remove_file", "", [Text path], Void),
    REMOVE_DIR => ("file", "remove_dir", "", [Text path], Void),
    RENAME => ("file", "rename", "", [Text from, Text to], Void),
    FILE_COPY => ("file", "copy", "", [Text from, Text to], Uint),
    METADATA => ("file", "metadata", "", [Text path], Metadata),
    READ_DIR => ("file", "read_dir", "", [Text path], Strings),
    PATH_JOIN => ("file", "join", "", [Text base, Text part], Text),
    PARENT => ("file", "parent", "", [Text path], Text),
    FILENAME => ("file", "filename", "", [Text path], Text),
    EXTENSION => ("file", "extension", "", [Text path], Text),
    ABSOLUTE => ("file", "absolute", "", [Text path], Text),
    NORMALIZE => ("file", "normalize", "", [Text path], Text),
    ENV_ARGS => ("env", "args", "", [], Strings),
    GET_ENV => ("env", "get_env", "get", [Text key], Text),
    SET_ENV => ("env", "set_env", "set", [Text key, Text value], Void),
    REMOVE_ENV => ("env", "remove_env", "remove", [Text key], Void),
    CURRENT_DIR => ("env", "current_dir", "", [], Text),
    SET_CURRENT_DIR => ("env", "set_current_dir", "", [Text path], Void),
    TEMP_DIR => ("env", "temp_dir", "", [], Text),
    HOME_DIR => ("env", "home_dir", "", [], Text),
    CLI_PARSE_PROCESS => ("cli", "parse_args", "", [], Void),
    MATH_PRIME => ("math", "prime", "", [Big n], Big),
    MATH_PRIMEPI => ("math", "primepi", "", [Big n], Big),
    MATH_ISPRIME => ("math", "isprime", "", [Big n], Bool),
    MATH_NEXTPRIME => ("math", "nextprime", "", [Big n], Big),
    MATH_PREVPRIME => ("math", "prevprime", "", [Big n], Big),
    MATH_GCD => ("math", "gcd", "", [Big a, Big b], Big),
    MATH_LCM => ("math", "lcm", "", [Big a, Big b], Big),
    MATH_XGCD => ("math", "extended_gcd", "", [Big a, Big b], ExtendedGcd),
    MATH_POWMOD => ("math", "powmod", "", [Big a, Big b, Big m], Big),
    MATH_MODINV => ("math", "modinv", "", [Big a, Big m], Big),
    MATH_FACTORIAL => ("math", "factorial", "", [Big n], Big),
    MATH_PERM => ("math", "permutation", "", [Big n, Big k], Big),
    MATH_COMB => ("math", "combination", "", [Big n, Big k], Big),
    MATH_CATALAN => ("math", "catalan", "", [Big n], Big),
    MATH_STIRLING1 => ("math", "stirling1", "", [Big n, Big k], Big),
    MATH_STIRLING2 => ("math", "stirling2", "", [Big n, Big k], Big),
    MATH_FIB => ("math", "fibonacci", "", [Big n], Big),
    MATH_LUCAS => ("math", "lucas", "", [Big n], Big),
    MATH_CRT => ("math", "crt", "", [Bigs remainders, Bigs moduli], Big),
    MATH_FACTORINT => ("math", "factorint", "", [Big n], Factors),
    MATH_DIVISORS => ("math", "divisors", "", [Big n], Bigs),
    MATH_TOTIENT => ("math", "totient", "", [Big n], Big),
    MATH_MOBIUS => ("math", "mobius", "", [Big n], Big),
    MATH_DIVISOR_COUNT => ("math", "divisor_count", "", [Big n], Big),
    MATH_DIVISOR_SUM => ("math", "divisor_sum", "", [Big n], Big),
    MATH_DIVISOR_SIGMA => ("math", "divisor_sigma", "", [Big n, Big power], Big),
    MATH_PRIME_NU => ("math", "primenu", "", [Big n], Big),
    MATH_PRIME_OMEGA => ("math", "primeomega", "", [Big n], Big),
    MATH_IS_PERFECT => ("math", "is_perfect", "", [Big n], Bool),
    MATH_LIOUVILLE => ("math", "liouville", "", [Big n], Big),
    SYMBOL_DIFF => ("math", "diff", "", [], Void),
    SYMBOL_NEW => ("math", "expr", "", [Text formula], Expr),
    SYMBOL_INTEGRATE => ("math", "integrate", "", [], Void),
    SYMBOL_LIMIT => ("math", "limit", "", [], Void),
    SYMBOL_SOLVE => ("math", "solve", "", [], Void),
    SYMBOL_FACTOR => ("math", "factor", "", [], Void),
    SYMBOL_SERIES => ("math", "series", "", [], Void),
    GUI_DESTROY => ("gui", "destroy_component", "", [Control component], Void),
    GUI_CLOSE => ("gui", "close_window", "", [Control window], Void),
    GUI_MESSAGE_BOX => ("gui", "message_box", "", [Text title, Text text], Void),
    GUI_CONFIRM_BOX => ("gui", "confirm_box", "", [Text title, Text text], Bool),
    GUI_SELECT_FILE => ("gui", "select_file", "", [], Text),
    GUI_SELECT_FILES => ("gui", "select_files", "", [], Strings),
    GUI_SELECT_DIR => ("gui", "select_dir", "", [], Text),
    GUI_SELECT_COLOR => ("gui", "select_color", "", [], Text),
    GUI_SELECT_FONT => ("gui", "select_font", "", [], Text),
    GUI_SAVE_FILE => ("gui", "save_file", "", [], Text),
    IO_READ_LINE => ("io", "read_line", "", [Text stream], Text),
    IO_READ => ("io", "ioread", "read", [Text stream, Uint size], Bytes),
    IO_WRITE => ("io", "iowrite", "write", [Text stream, Bytes bytes], Uint),
    IO_WRITE_LINE => ("io", "write_line", "", [Text stream, Text text], Void),
    IO_FLUSH => ("io", "flush", "", [Text stream], Void),
    TIME_NOW => ("time", "now", "", [], Real),
    MONOTONIC => ("time", "monotonic", "", [], Real),
    SLEEP => ("time", "sleep", "", [Real seconds], Void),
    SLEEP_UNTIL => ("time", "sleep_until", "", [Real unix_seconds], Void),
    ELAPSED => ("time", "elapsed", "", [Real start, Real end], Real),
    TIMESTAMP => ("time", "timestamp", "", [Real time], Real),
    LOCAL_TIME => ("time", "local_time", "", [Real unix_seconds], Text),
    UTC_TIME => ("time", "utc_time", "", [Real unix_seconds], Text),
    READ_KEY => ("terminal", "read_key", "", [], Text),
    POLL_KEY => ("terminal", "poll_key", "", [], Text),
    READ_EVENT => ("terminal", "read_event", "", [], Event),
    POLL_EVENT => ("terminal", "poll_event", "", [], Event),
    SET_RAW_MODE => ("terminal", "set_raw_mode", "", [], Void),
    RESTORE_MODE => ("terminal", "restore_mode", "", [], Void),
    TCP_CONNECT => ("net", "tcp_connect", "", [Text address], Uint),
    TCP_LISTEN => ("net", "tcp_listen", "", [Text address], Uint),
    UDP_BIND => ("net", "udp_bind", "", [Text address], Uint),
    RESOLVE => ("net", "resolve", "", [Text host], Strings),
    NET_ACCEPT => ("net", "accept", "", [Uint listener], Uint),
    NET_READ => ("net", "nread", "read", [Uint handle, Uint size], Bytes),
    NET_WRITE => ("net", "nwrite", "write", [Uint handle, Bytes bytes], Uint),
    NET_SHUTDOWN => ("net", "shutdown", "", [Uint handle, Text direction], Void),
    NET_CLOSE => ("net", "nclose", "close", [Uint handle], Void),
    LOCAL_ADDRESS => ("net", "local_address", "", [Uint handle], Text),
    REMOTE_ADDRESS => ("net", "remote_address", "", [Uint handle], Text),
    SET_TIMEOUT => ("net", "set_timeout", "", [Uint handle, Real seconds], Void),
    SET_NONBLOCKING => ("net", "set_nonblocking", "", [Uint handle, Bool enabled], Void),
    SEND_TO => ("net", "send_to", "", [Uint handle, Bytes bytes, Text address], Uint),
    RECV_FROM => ("net", "recv_from", "", [Uint handle, Uint size], Datagram),
    PSPAWN => ("process", "pspawn", "", [Text program, Strings args], Uint),
    PCURRENT_ID => ("process", "pcurrent_id", "", [], Uint),
    PROC_WAIT => ("process", "wait", "", [Uint handle], Int),
    TRY_WAIT => ("process", "try_wait", "", [Uint handle], Int),
    TERMINATE => ("process", "terminate", "", [Uint handle], Void),
    KILL => ("process", "kill", "", [Uint handle], Void),
    EXIT_CODE => ("process", "exit_code", "", [Uint handle], Int),
    PCLOSE => ("process", "pclose", "", [Uint handle], Void),
    PROC_EXIT => ("process", "exit", "", [Int code], Void),
    TSPAWN => ("thread", "tspawn", "", [Uint worker, Uint value], Uint),
    TCURRENT_ID => ("thread", "tcurrent_id", "", [], Uint),
    TYIELD => ("thread", "tyield", "", [], Void),
    TJOIN => ("thread", "tjoin", "join", [Uint handle], Uint),
    TDETACH => ("thread", "detach", "", [Uint handle], Void),
    TIS_FINISHED => ("thread", "is_finished", "", [Uint handle], Bool),
    MUTEX_NEW => ("sync", "mutex", "Mutex", [], Uint),
    MUTEX_LOCK => ("sync", "lock", "", [Uint handle], Void),
    TRY_LOCK => ("sync", "try_lock", "", [Uint handle], Bool),
    UNLOCK => ("sync", "unlock", "", [Uint handle], Void),
    RWLOCK_NEW => ("sync", "rwlock", "RwLock", [], Uint),
    READ_LOCK => ("sync", "read_lock", "", [Uint handle], Void),
    WRITE_LOCK => ("sync", "write_lock", "", [Uint handle], Void),
    SEMAPHORE_NEW => ("sync", "semaphore", "Semaphore", [Uint count], Uint),
    ACQUIRE => ("sync", "acquire", "", [Uint handle], Void),
    RELEASE => ("sync", "release", "", [Uint handle], Void),
    CHANNEL_NEW => ("sync", "channel", "Channel", [], Uint),
    CHANNEL_SEND => ("sync", "send", "", [Uint handle, Text text], Void),
    RECEIVE => ("sync", "receive", "", [Uint handle], Text),
    TRY_RECEIVE => ("sync", "try_receive", "", [Uint handle], Text),
    CHANNEL_CLOSE => ("sync", "close_channel", "close", [Uint handle], Void),
    SYNC_CLOSE => ("sync", "close_sync", "", [Uint handle], Void),
    READ_CLIPBOARD => ("clipboard", "read_clipboard_text", "read_text", [], Text),
    WRITE_CLIPBOARD => ("clipboard", "write_clipboard_text", "write_text", [Text text], Void),
    CLEAR_CLIPBOARD => ("clipboard", "clear_clipboard", "clear", [], Void),
    HAS_CLIPBOARD => ("clipboard", "has_clipboard_text", "has_text", [], Bool),
}

pub(super) fn is_root(name: &str) -> bool {
    matches!(
        name,
        "std"
            | "array"
            | "rand"
            | "text"
            | "math"
            | "file"
            | "fio"
            | "io"
            | "time"
            | "terminal"
            | "net"
            | "process"
            | "thread"
            | "sync"
            | "clipboard"
            | "env"
            | "cli"
            | "sys"
            | "gui"
    )
}

pub(super) fn is_feature(path: &[String]) -> bool {
    matches!(path, [name] if name == "feature")
        || matches!(without_std(path), [module, name] if module == "sys" && name == "feature")
}

fn without_std(path: &[String]) -> &[String] {
    match path {
        [root, rest @ ..] if root == "std" => rest,
        _ => path,
    }
}

fn foundational_math(op: u32) -> bool {
    matches!(op, MATH_PRIME..=MATH_COMB | MATH_FIB | MATH_LUCAS | SYMBOL_NEW
        | MX_ISQRT | MX_IS_COPRIME | MX_GCD_MANY | MX_PRIME_RANGE)
}

pub(super) fn valid_module(path: &[String]) -> bool {
    match without_std(path) {
        [] => path.len() == 1,
        [root] if is_root(root) && root != "std" => true,
        [module, child] if module == "math" && (matches!(child.as_str(), "trig" | "stats" | "ntheory" | "combinatorics" | "calculus" | "algebra") || symplex_module(child)) => true,
        _ => path.len() > 1 && (is_format(path) || is_feature(path) || super::array::operation(path).is_some() || super::random::library_operation(path).is_some() || super::text::signature(path).is_some() || constant(path).is_some() || signature(path).is_some()),
    }
}

pub(super) fn is_format(path: &[String]) -> bool {
    matches!(path, [name] if name == "format")
        || matches!(path, [root, name] if root == "std" && name == "format")
}

fn qualifies(f: &Function, path: &[String]) -> bool {
    let advanced_math = matches!(f.op, MATH_CATALAN..=MATH_CRT | MATH_FACTORINT..=MATH_DIVISOR_SUM | SYMBOL_DIFF..=SYMBOL_SERIES | MATH_DIVISOR_SIGMA..=MATH_LIOUVILLE)
        && !foundational_math(f.op);
    match path {
        [] => f.module.is_empty(),
        [module] => module == f.module && !advanced_math || (module == "fio" && f.module == "file"),
        [module, submodule] if module == "math" && f.module == "math" => match submodule.as_str() {
            "trig" => matches!(f.op, SIN..=ATAN2 | SINH | COSH | TANH),
            "stats" => matches!(f.op, SUM | MEAN | MEDIAN | VARIANCE | STD_DEV),
            "ntheory" => advanced_math && matches!(f.op, MATH_CRT | MATH_FACTORINT..=MATH_DIVISOR_SUM | MATH_DIVISOR_SIGMA..=MATH_LIOUVILLE),
            "combinatorics" => advanced_math && matches!(f.op, MATH_CATALAN..=MATH_STIRLING2),
            "calculus" => matches!(f.op, SYMBOL_DIFF..=SYMBOL_LIMIT | SYMBOL_SERIES),
            "algebra" => matches!(f.op, SYMBOL_SOLVE | SYMBOL_FACTOR),
            _ => false,
        },
        _ => false,
    }
}

pub(super) fn signature(path: &[String]) -> Option<(&str, u32, Vec<Ty>, &'static [&'static str], Ty)> {
    let (name, _) = path.split_last()?;
    let (_, qualifier) = without_std(path).split_last()?;
    let f = if path.len() == 1 {
        short_function(name)
    } else {
        short_function(name)
            .filter(|f| qualifies(f, qualifier))
            .or_else(|| {
                FUNCTIONS
                    .iter()
                    .find(|f| !f.alias.is_empty() && name == f.alias && qualifies(f, qualifier))
            })
    }.or_else(|| symplex_function(path))?;
    Some((
        f.name,
        f.op,
        f.params.iter().map(|kind| kind.ty()).collect(),
        f.param_names,
        f.result.ty(),
    ))
}
