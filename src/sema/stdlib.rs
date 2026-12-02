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

pub(super) fn valid_module(path: &[String]) -> bool {
    match without_std(path) {
        [] => path.len() == 1,
        [root] if is_root(root) && root != "std" => true,
        [module, child] if module == "math" && matches!(child.as_str(), "trig" | "stats") => true,
        _ => path.len() > 1 && (is_format(path) || is_feature(path) || super::random::library_operation(path).is_some() || super::text::signature(path).is_some() || constant(path).is_some() || signature(path).is_some()),
    }
}

pub(super) fn is_format(path: &[String]) -> bool {
    matches!(path, [name] if name == "format")
        || matches!(path, [root, name] if root == "std" && name == "format")
}

fn qualifies(f: &Function, path: &[String]) -> bool {
    match path {
        [] => f.module.is_empty(),
        [module] => module == f.module || (module == "fio" && f.module == "file"),
        [module, submodule] if module == "math" && f.module == "math" => match submodule.as_str() {
            "trig" => matches!(f.op, SIN..=ATAN2 | SINH | COSH | TANH),
            "stats" => matches!(f.op, SUM | MEAN | MEDIAN | VARIANCE | STD_DEV),
            _ => false,
        },
        _ => false,
    }
}

pub(super) fn signature(path: &[String]) -> Option<(&str, u32, Vec<Ty>, &'static [&'static str], Ty)> {
    let (name, _) = path.split_last()?;
    let (_, qualifier) = without_std(path).split_last()?;
    let f = if path.len() == 1 {
        short_function(name)?
    } else {
        short_function(name)
            .filter(|f| qualifies(f, qualifier))
            .or_else(|| {
                FUNCTIONS
                    .iter()
                    .find(|f| !f.alias.is_empty() && name == f.alias && qualifies(f, qualifier))
            })?
    };
    Some((
        f.name,
        f.op,
        f.params.iter().map(|kind| kind.ty()).collect(),
        f.param_names,
        f.result.ty(),
    ))
}
