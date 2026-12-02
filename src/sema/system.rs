use super::*;
use crate::system_apis::system_apis;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Platform {
    Windows,
    Posix,
    Linux,
    Macos,
    #[default]
    Other,
}

impl Platform {
    pub(crate) fn target(triple: &str) -> Self {
        if triple.split('-').any(|part| part.starts_with("android")) {
            return Self::Other;
        }
        for component in triple.split('-') {
            match component {
                "windows" => return Self::Windows,
                "linux" => return Self::Linux,
                "darwin" => return Self::Macos,
                _ => {}
            }
        }
        Self::Other
    }

    fn name(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Posix => "posix",
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Other => "this platform",
        }
    }

    fn api_root(self) -> &'static str {
        match self {
            Self::Windows => "winapi",
            Self::Posix => "posix",
            Self::Linux => "lxapi",
            Self::Macos => "macapi",
            Self::Other => "",
        }
    }

    pub(crate) fn supports(self, platform: Self) -> bool {
        self == platform || platform == Self::Posix && matches!(self, Self::Linux | Self::Macos)
    }
}

pub(super) fn is_api_root(name: &str) -> bool {
    matches!(name, "winapi" | "posix" | "lxapi" | "macapi")
}

#[derive(Clone, Copy)]
pub(super) enum TargetField {
    Os,
    Arch,
    Compiler,
}

#[derive(Default)]
pub(super) struct Target {
    platform: Platform,
    os: String,
    arch: String,
    compiler: String,
}

impl Target {
    pub(super) fn new(triple: &str) -> Self {
        let platform = Platform::target(triple);
        let parts: Vec<_> = triple.split('-').collect();
        let arch = parts.first().copied().unwrap_or("unknown");
        let arch = match arch {
            "i386" | "i486" | "i586" | "i686" => "x86",
            "arm64ec" => "aarch64",
            arch if arch.starts_with("armv") || arch.starts_with("thumb") => "arm",
            arch if arch.starts_with("riscv32") => "riscv32",
            arch if arch.starts_with("riscv64") => "riscv64",
            arch => arch,
        };
        let os = match platform {
            Platform::Other => parts
                .iter()
                .copied()
                .find(|part| {
                    matches!(
                        *part,
                        "android"
                            | "ios"
                            | "freebsd"
                            | "netbsd"
                            | "openbsd"
                            | "dragonfly"
                            | "solaris"
                            | "illumos"
                            | "haiku"
                            | "uefi"
                            | "emscripten"
                            | "none"
                    )
                })
                .or_else(|| {
                    parts
                        .iter()
                        .any(|part| part.starts_with("wasi"))
                        .then_some("wasi")
                })
                .unwrap_or("unknown"),
            _ => platform.name(),
        };
        let os = if parts.iter().any(|part| part.starts_with("android")) {
            "android"
        } else {
            os
        };
        let compiler = parts
            .last()
            .copied()
            .and_then(|suffix| {
                ["msvc", "gnu", "musl", "uclibc", "newlib", "ohos"]
                    .into_iter()
                    .find(|environment| suffix.starts_with(environment))
            })
            .unwrap_or("none");
        Self {
            platform,
            os: os.into(),
            arch: arch.into(),
            compiler: compiler.into(),
        }
    }

    pub(super) fn value(&self, field: TargetField) -> &str {
        match field {
            TargetField::Os => &self.os,
            TargetField::Arch => &self.arch,
            TargetField::Compiler => &self.compiler,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) enum Kind {
    Int,
    Void,
    Dword,
    Bool32,
    Handle,
    Hwnd,
    Lpdword,
    LargeInteger,
    LargeIntegerPtr,
    Ulonglong,
    Lpvoid,
    Lpcvoid,
    Lpoverlapped,
    Lpcwstr,
    WinUint,
    Pid,
    Uid,
    Gid,
    Size,
    Ssize,
    VoidPtr,
    ConstVoidPtr,
    Uint64,
}

impl Kind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Void => "void",
            Self::Dword => "DWORD",
            Self::Bool32 => "BOOL",
            Self::Handle => "HANDLE",
            Self::Hwnd => "HWND",
            Self::Lpdword => "LPDWORD",
            Self::LargeInteger => "LARGE_INTEGER",
            Self::LargeIntegerPtr => "PLARGE_INTEGER",
            Self::Ulonglong => "ULONGLONG",
            Self::Lpvoid => "LPVOID",
            Self::Lpcvoid => "LPCVOID",
            Self::Lpoverlapped => "LPOVERLAPPED",
            Self::Lpcwstr => "LPCWSTR",
            Self::WinUint => "UINT",
            Self::Pid => "pid_t",
            Self::Uid => "uid_t",
            Self::Gid => "gid_t",
            Self::Size => "size_t",
            Self::Ssize => "ssize_t",
            Self::VoidPtr => "void_ptr",
            Self::ConstVoidPtr => "const_void_ptr",
            Self::Uint64 => "uint64_t",
        }
    }

    fn ty(self) -> Ty {
        match self {
            Self::Void => Ty::Void,
            Self::Int => INT_T,
            _ => Ty::System(self),
        }
    }

    pub(super) fn representation(self, compiler: &Compiler) -> Ty {
        match self {
            Self::Void => Ty::Void,
            Self::Int | Self::Bool32 | Self::Pid => INT_T,
            Self::Dword | Self::WinUint | Self::Uid | Self::Gid => Ty::Scalar(U32),
            Self::LargeInteger => Ty::Scalar(I64),
            Self::Ulonglong | Self::Uint64 => Ty::Scalar(U64),
            Self::Size => compiler.address_type(false),
            Self::Ssize => compiler.address_type(true),
            Self::Lpdword => Ty::Pointer(Box::new(Ty::System(Self::Dword))),
            Self::LargeIntegerPtr => Ty::Pointer(Box::new(Ty::System(Self::LargeInteger))),
            Self::Lpcwstr => Ty::Pointer(Box::new(Ty::Scalar(U16))),
            Self::Handle
            | Self::Hwnd
            | Self::Lpvoid
            | Self::Lpcvoid
            | Self::Lpoverlapped
            | Self::VoidPtr
            | Self::ConstVoidPtr => Ty::Pointer(Box::new(Ty::Scalar(U8))),
        }
    }

    fn raw_pointer(self) -> bool {
        matches!(
            self,
            Self::Lpdword
                | Self::LargeIntegerPtr
                | Self::Lpvoid
                | Self::Lpcvoid
                | Self::Lpoverlapped
                | Self::Lpcwstr
                | Self::VoidPtr
                | Self::ConstVoidPtr
        )
    }
}

struct Api {
    id: u32,
    name: &'static str,
    params: &'static [Kind],
    result: Kind,
}

struct Module {
    platform: Platform,
    name: &'static str,
    types: &'static [Kind],
    apis: &'static [Api],
}

macro_rules! catalog {
    ($($module:ident($platform:ident, $library:literal, $cfg:meta, $abi:literal, [$($link:tt)*]) {
        types [$($type:ident),*];
        $($id:literal $adapter:ident $name:ident($($arg:ident: $param:ident),*) -> $result:ident;)*
    })*) => {
        static MODULES: &[Module] = &[$(
            Module {
                platform: Platform::$platform,
                name: $library,
                types: &[$(Kind::$type),*],
                apis: &[$(Api {
                    id: $id,
                    name: stringify!($name),
                    params: &[$(Kind::$param),*],
                    result: Kind::$result,
                },)*],
            },
        )*];
    };
}

system_apis!(catalog);

fn module(path: &[String]) -> Option<(&'static Module, &[String])> {
    let [root, name, tail @ ..] = path else {
        return None;
    };
    MODULES
        .iter()
        .find(|module| module.platform.api_root() == root && module.name == name)
        .map(|module| (module, tail))
}

fn declared_type(module: &Module, name: &str) -> Option<Kind> {
    module
        .types
        .iter()
        .copied()
        .find(|kind| kind.name() == name)
}

fn imported_paths(env: &Scope) -> impl Iterator<Item = &[String]> {
    env.imports
        .iter()
        .filter(|(name, _)| env.names.get(*name) == Some(&NameSource::Import))
        .map(|(_, path)| path.as_slice())
}

impl Compiler {
    pub(super) fn missing_system_import(&self, name: &str, pos: Pos) -> Option<Error> {
        let module = MODULES.iter().find(|module| {
            self.target.platform.supports(module.platform)
                && module.apis.iter().any(|api| api.name == name)
        })?;
        Some(
            Error::new(pos, format!("system API {name} requires use")).help(format!(
                "add use {}.{name_for_module}.{name}",
                module.platform.api_root(),
                name_for_module = module.name,
            )),
        )
    }

    pub(super) fn system_import(&self, path: &[String], pos: Pos) -> Result<bool> {
        let Some((module, tail)) = module(path) else {
            return Ok(false);
        };
        let valid = match tail {
            [] => true,
            [name] => {
                module.apis.iter().any(|api| api.name == name)
                    || declared_type(module, name).is_some()
            }
            _ => false,
        };
        if valid && !self.target.platform.supports(module.platform) {
            return Err(Error::new(
                pos,
                format!(
                    "{} is unavailable for the {} target",
                    path.join("."),
                    self.target.os
                ),
            ));
        }
        Ok(valid)
    }

    pub(super) fn system_type(&self, env: &Scope, name: &str, pos: Pos) -> Result<Option<Ty>> {
        if let Some(import) = env.imports.get(name)
            && env.names.get(name) == Some(&NameSource::Import)
            && let Some((module, [export])) = module(import)
        {
            return Ok(declared_type(module, export).map(Kind::ty));
        }
        let mut kinds = imported_paths(env).filter_map(|path| {
            let (module, tail) = module(path)?;
            tail.is_empty()
                .then(|| declared_type(module, name))
                .flatten()
        });
        let Some(first) = kinds.next() else {
            return Ok(None);
        };
        if kinds.any(|kind| kind != first) {
            return Err(Error::new(pos, format!("ambiguous system type {name}"))
                .help("import the type under an explicit alias"));
        }
        Ok(Some(first.ty()))
    }

    pub(super) fn system_call(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        path: &[String],
        args: &[Expr],
        pos: Pos,
    ) -> Result<Option<Value>> {
        let api = if let [name] = path {
            let mut matches = imported_paths(env).filter_map(|path| {
                let (module, tail) = module(path)?;
                if tail.is_empty() {
                    module.apis.iter().find(|api| api.name == name)
                } else {
                    None
                }
            });
            let first = matches.next();
            if let Some(first) = first
                && matches.any(|other| other.id != first.id)
            {
                return Err(Error::new(pos, format!("ambiguous system API {name}"))
                    .help("qualify the call with the imported module name"));
            }
            first
        } else if let Some((module, [name])) = module(path) {
            let api = module.apis.iter().find(|api| api.name == name);
            if api.is_some()
                && !imported_paths(env).any(|import| import == path || import == &path[..2])
            {
                return Err(
                    Error::new(pos, format!("system API {} requires use", path.join(".")))
                        .help(format!("add use {}", path.join("."))),
                );
            }
            api
        } else {
            None
        };
        let Some(api) = api else { return Ok(None) };
        if args.len() != api.params.len() {
            let signature = api
                .params
                .iter()
                .map(|kind| kind.name())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(Error::new(
                pos,
                format!("{} expects ({signature})", api.name),
            ));
        }
        if (api.result.raw_pointer() || api.params.iter().any(|kind| kind.raw_pointer()))
            && !env.unsafe_allowed
        {
            return Err(Error::new(
                pos,
                format!("{} requires an unsafe block", api.name),
            ));
        }
        let mut values = Vec::with_capacity(args.len());
        for (expr, &kind) in args.iter().zip(api.params) {
            let ty = kind.ty();
            let hint = kind.representation(self);
            let value = self.expression(l, env, expr, Some(&hint))?;
            values.push(self.convert(l, env, value, &ty, expr.pos, false)?.arg);
        }
        let mut operands = [0.into(); 3];
        if values.len() > operands.len() {
            let packet = l.value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", Ty::Void);
            let mut packet = packet.arg;
            for arg in values {
                packet = l.value(PUSH, [packet, arg, 0.into()], "", Ty::Void).arg;
            }
            operands[0] = packet;
        } else {
            operands[..values.len()].copy_from_slice(&values);
        }
        Ok(Some(l.value(api.id, operands, "", api.result.ty())))
    }

    pub(super) fn system_convert(
        &self,
        l: &mut Lower,
        env: &Scope,
        value: Value,
        to: &Ty,
        pos: Pos,
        explicit: bool,
    ) -> Result<Value> {
        let source = match value.ty {
            Ty::System(kind) => kind.representation(self),
            _ => value.ty.clone(),
        };
        let target = match to {
            Ty::System(kind) => kind.representation(self),
            _ => to.clone(),
        };
        if value.ty == NULL_T
            && matches!(to, Ty::System(kind) if kind.raw_pointer() || matches!(kind, Kind::Handle | Kind::Hwnd))
        {
            return Ok(Value::new(0, to.clone()));
        }
        let opaque = |ty: &Ty| matches!(ty, Ty::System(Kind::Handle | Kind::Hwnd));
        let same_alias = source == target
            && !(matches!(value.ty, Ty::System(_)) && matches!(to, Ty::System(_)))
            && !opaque(&value.ty)
            && !opaque(to);
        if !explicit && !same_alias {
            return Err(Error::new(
                pos,
                format!(
                    "cannot convert {} to {}",
                    value.ty.describe(),
                    to.describe()
                ),
            )
            .help(format!(
                "use as {} for an explicit conversion",
                to.describe()
            )));
        }
        let address_type =
            |ty: &Ty| *ty == self.address_type(false) || *ty == self.address_type(true);
        if opaque(&value.ty) && address_type(&target) || opaque(to) && address_type(&source) {
            let code = if opaque(to) {
                NATIVE_POINTER
            } else {
                target.code()
            };
            return Ok(l.value(
                PTR_CAST,
                [value.arg, u64::from(code).into(), 0.into()],
                "",
                to.clone(),
            ));
        }
        if (opaque(&value.ty) || opaque(to)) && !env.unsafe_allowed {
            return Err(Error::new(
                pos,
                "a handle-to-pointer cast requires an unsafe block",
            ));
        }
        let value = Value::new(value.arg, source);
        let converted = if explicit
            && value.ty != target
            && value.ty != NULL_T
            && (matches!(value.ty, Ty::Pointer(_)) || matches!(target, Ty::Pointer(_)))
        {
            self.pointer_cast(l, env, value, target, pos)?
        } else {
            self.convert(l, env, value, &target, pos, explicit)?
        };
        Ok(Value::new(converted.arg, to.clone()))
    }
}
