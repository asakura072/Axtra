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
    result: Kind,
}

macro_rules! catalog {
    ($($op:ident => ($module:literal, $name:literal, $alias:literal, [$($param:ident),*], $result:ident),)*) => {
        static FUNCTIONS: &[Function] = &[
            $(Function { op: $op, module: $module, name: $name, alias: $alias, params: &[$(Kind::$param),*], result: Kind::$result },)*
        ];

        fn short_function(name: &str) -> Option<&'static Function> {
            match name {
                $($name => Some(&Function { op: $op, module: $module, name: $name, alias: $alias, params: &[$(Kind::$param),*], result: Kind::$result }),)*
                _ => None,
            }
        }
    };
}

catalog! {
    STD_ASSERT => ("", "assert", "", [Bool], Void),
    SIN => ("math", "sin", "", [Real], Real),
    COS => ("math", "cos", "", [Real], Real),
    TAN => ("math", "tan", "", [Real], Real),
    ASIN => ("math", "asin", "", [Real], Real),
    ACOS => ("math", "acos", "", [Real], Real),
    ATAN => ("math", "atan", "", [Real], Real),
    ATAN2 => ("math", "atan2", "", [Real, Real], Real),
    SQRT => ("math", "sqrt", "", [Real], Real),
    EXP => ("math", "exp", "", [Real], Real),
    LN => ("math", "ln", "", [Real], Real),
    LOG10 => ("math", "log10", "", [Real], Real),
    ABS => ("math", "abs", "", [Real], Real),
    FLOOR => ("math", "floor", "", [Real], Real),
    CEIL => ("math", "ceil", "", [Real], Real),
    ROUND => ("math", "round", "", [Real], Real),
    POW => ("math", "pow", "", [Real, Real], Real),
    MIN => ("math", "min", "", [Real, Real], Real),
    MAX => ("math", "max", "", [Real, Real], Real),
    SINH => ("math", "sinh", "", [Real], Real),
    COSH => ("math", "cosh", "", [Real], Real),
    TANH => ("math", "tanh", "", [Real], Real),
    TRUNC => ("math", "trunc", "", [Real], Real),
    LOG => ("math", "log", "", [Real, Real], Real),
    LOG2 => ("math", "log2", "", [Real], Real),
    HYPOT => ("math", "hypot", "", [Real, Real], Real),
    CLAMP => ("math", "clamp", "", [Real, Real, Real], Real),
    DIVMOD => ("math", "divmod", "", [], Void),
    SUM => ("math", "sum", "", [Numbers], Real),
    MEAN => ("math", "mean", "", [Numbers], Real),
    MEDIAN => ("math", "median", "", [Numbers], Real),
    VARIANCE => ("math", "variance", "", [Numbers], Real),
    STD_DEV => ("math", "std_dev", "", [Numbers], Real),
    READ_TEXT => ("file", "read_text", "", [Text], Text),
    WRITE_TEXT => ("file", "write_text", "", [Text, Text], Void),
    EXISTS => ("file", "exists", "", [Text], Bool),
    REPLACE_EXTENSION => ("file", "replace_extension", "", [Text, Text], Text),
    FOPEN => ("file", "fopen", "", [Text, Text], Uint),
    FCREATE => ("file", "fcreate", "", [Text], Uint),
    FREAD => ("file", "fread", "", [Uint, Uint], Bytes),
    FWRITE => ("file", "fwrite", "", [Uint, Bytes], Uint),
    FREAD_ALL => ("file", "fread_all", "", [Uint], Bytes),
    FWRITE_ALL => ("file", "fwrite_all", "", [Uint, Bytes], Void),
    FSEEK => ("file", "fseek", "", [Uint, Uint], Uint),
    FTELL => ("file", "ftell", "", [Uint], Uint),
    FFLUSH => ("file", "fflush", "", [Uint], Void),
    FCLOSE => ("file", "fclose", "", [Uint], Void),
    IS_FILE => ("file", "is_file", "", [Text], Bool),
    IS_DIR => ("file", "is_dir", "", [Text], Bool),
    CREATE_DIR => ("file", "create_dir", "", [Text], Void),
    CREATE_DIRS => ("file", "create_dirs", "", [Text], Void),
    REMOVE_FILE => ("file", "remove_file", "", [Text], Void),
    REMOVE_DIR => ("file", "remove_dir", "", [Text], Void),
    RENAME => ("file", "rename", "", [Text, Text], Void),
    FILE_COPY => ("file", "copy", "", [Text, Text], Uint),
    METADATA => ("file", "metadata", "", [Text], Metadata),
    READ_DIR => ("file", "read_dir", "", [Text], Strings),
    PATH_JOIN => ("file", "join", "", [Text, Text], Text),
    PARENT => ("file", "parent", "", [Text], Text),
    FILENAME => ("file", "filename", "", [Text], Text),
    EXTENSION => ("file", "extension", "", [Text], Text),
    ABSOLUTE => ("file", "absolute", "", [Text], Text),
    NORMALIZE => ("file", "normalize", "", [Text], Text),
    ENV_ARGS => ("env", "args", "", [], Strings),
    GET_ENV => ("env", "get_env", "get", [Text], Text),
    SET_ENV => ("env", "set_env", "set", [Text, Text], Void),
    REMOVE_ENV => ("env", "remove_env", "remove", [Text], Void),
    CURRENT_DIR => ("env", "current_dir", "", [], Text),
    SET_CURRENT_DIR => ("env", "set_current_dir", "", [Text], Void),
    TEMP_DIR => ("env", "temp_dir", "", [], Text),
    HOME_DIR => ("env", "home_dir", "", [], Text),
    CLI_PARSE => ("cli", "parse_args", "", [], Void),
    IO_READ_LINE => ("io", "read_line", "", [Text], Text),
    IO_READ => ("io", "ioread", "read", [Text, Uint], Bytes),
    IO_WRITE => ("io", "iowrite", "write", [Text, Bytes], Uint),
    IO_WRITE_LINE => ("io", "write_line", "", [Text, Text], Void),
    IO_FLUSH => ("io", "flush", "", [Text], Void),
    TIME_NOW => ("time", "now", "", [], Real),
    MONOTONIC => ("time", "monotonic", "", [], Real),
    SLEEP => ("time", "sleep", "", [Real], Void),
    SLEEP_UNTIL => ("time", "sleep_until", "", [Real], Void),
    ELAPSED => ("time", "elapsed", "", [Real, Real], Real),
    TIMESTAMP => ("time", "timestamp", "", [Real], Real),
    LOCAL_TIME => ("time", "local_time", "", [Real], Text),
    UTC_TIME => ("time", "utc_time", "", [Real], Text),
    READ_KEY => ("terminal", "read_key", "", [], Text),
    POLL_KEY => ("terminal", "poll_key", "", [], Text),
    READ_EVENT => ("terminal", "read_event", "", [], Event),
    POLL_EVENT => ("terminal", "poll_event", "", [], Event),
    SET_RAW_MODE => ("terminal", "set_raw_mode", "", [], Void),
    RESTORE_MODE => ("terminal", "restore_mode", "", [], Void),
    TCP_CONNECT => ("net", "tcp_connect", "", [Text], Uint),
    TCP_LISTEN => ("net", "tcp_listen", "", [Text], Uint),
    UDP_BIND => ("net", "udp_bind", "", [Text], Uint),
    RESOLVE => ("net", "resolve", "", [Text], Strings),
    NET_ACCEPT => ("net", "accept", "", [Uint], Uint),
    NET_READ => ("net", "nread", "read", [Uint, Uint], Bytes),
    NET_WRITE => ("net", "nwrite", "write", [Uint, Bytes], Uint),
    NET_SHUTDOWN => ("net", "shutdown", "", [Uint, Text], Void),
    NET_CLOSE => ("net", "nclose", "close", [Uint], Void),
    LOCAL_ADDRESS => ("net", "local_address", "", [Uint], Text),
    REMOTE_ADDRESS => ("net", "remote_address", "", [Uint], Text),
    SET_TIMEOUT => ("net", "set_timeout", "", [Uint, Real], Void),
    SET_NONBLOCKING => ("net", "set_nonblocking", "", [Uint, Bool], Void),
    SEND_TO => ("net", "send_to", "", [Uint, Bytes, Text], Uint),
    RECV_FROM => ("net", "recv_from", "", [Uint, Uint], Datagram),
    PSPAWN => ("process", "pspawn", "", [Text, Strings], Uint),
    PCURRENT_ID => ("process", "pcurrent_id", "", [], Uint),
    PROC_WAIT => ("process", "wait", "", [Uint], Int),
    TRY_WAIT => ("process", "try_wait", "", [Uint], Int),
    TERMINATE => ("process", "terminate", "", [Uint], Void),
    KILL => ("process", "kill", "", [Uint], Void),
    EXIT_CODE => ("process", "exit_code", "", [Uint], Int),
    PCLOSE => ("process", "pclose", "", [Uint], Void),
    PROC_EXIT => ("process", "exit", "", [Int], Void),
    TSPAWN => ("thread", "tspawn", "", [Uint, Uint], Uint),
    TCURRENT_ID => ("thread", "tcurrent_id", "", [], Uint),
    TYIELD => ("thread", "tyield", "", [], Void),
    TJOIN => ("thread", "tjoin", "join", [Uint], Uint),
    TDETACH => ("thread", "detach", "", [Uint], Void),
    TIS_FINISHED => ("thread", "is_finished", "", [Uint], Bool),
    MUTEX_NEW => ("sync", "mutex", "Mutex", [], Uint),
    MUTEX_LOCK => ("sync", "lock", "", [Uint], Void),
    TRY_LOCK => ("sync", "try_lock", "", [Uint], Bool),
    UNLOCK => ("sync", "unlock", "", [Uint], Void),
    RWLOCK_NEW => ("sync", "rwlock", "RwLock", [], Uint),
    READ_LOCK => ("sync", "read_lock", "", [Uint], Void),
    WRITE_LOCK => ("sync", "write_lock", "", [Uint], Void),
    SEMAPHORE_NEW => ("sync", "semaphore", "Semaphore", [Uint], Uint),
    ACQUIRE => ("sync", "acquire", "", [Uint], Void),
    RELEASE => ("sync", "release", "", [Uint], Void),
    CHANNEL_NEW => ("sync", "channel", "Channel", [], Uint),
    CHANNEL_SEND => ("sync", "send", "", [Uint, Text], Void),
    RECEIVE => ("sync", "receive", "", [Uint], Text),
    TRY_RECEIVE => ("sync", "try_receive", "", [Uint], Text),
    CHANNEL_CLOSE => ("sync", "close_channel", "close", [Uint], Void),
    SYNC_CLOSE => ("sync", "close_sync", "", [Uint], Void),
    READ_CLIPBOARD => ("clipboard", "read_clipboard_text", "read_text", [], Text),
    WRITE_CLIPBOARD => ("clipboard", "write_clipboard_text", "write_text", [Text], Void),
    CLEAR_CLIPBOARD => ("clipboard", "clear_clipboard", "clear", [], Void),
    HAS_CLIPBOARD => ("clipboard", "has_clipboard_text", "has_text", [], Bool),
}

pub(super) fn is_root(name: &str) -> bool {
    matches!(
        name,
        "std"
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
        _ => path.len() > 1 && (is_format(path) || constant(path).is_some() || signature(path).is_some()),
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

pub(super) fn signature(path: &[String]) -> Option<(&str, u32, Vec<Ty>, Ty)> {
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
        f.result.ty(),
    ))
}
