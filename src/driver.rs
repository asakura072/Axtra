pub use crate::backend_args::BackendArgs;
use crate::{backend_args, diagnostic, ir, parser, runtime_archive, sema, syntax};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

pub const HOST: &str = env!("AXC_HOST");
const RUST_TARGETS: &str = include_str!(concat!(env!("OUT_DIR"), "/rust-targets.txt"));
#[cfg(all(target_arch = "x86_64", target_os = "windows", target_env = "msvc"))]
const WINDOWS_OUTPUT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/windows_output.obj"));
#[cfg(not(all(target_arch = "x86_64", target_os = "windows", target_env = "msvc")))]
const WINDOWS_OUTPUT: &[u8] = &[];

pub fn compiler_main() -> ExitCode {
    match run_cli() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("axc: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_cli() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let mut file = None;
    let mut target = None;
    let mut requested_output = None;
    let mut static_crt = false;
    let mut check = false;
    let mut project_input = None;
    let mut library = None;
    let mut exports = Vec::new();
    let mut library_dirs = Vec::new();
    let mut backend = backend_args::BackendArgs::default();
    let mut optimization = Optimization::O2;
    while let Some(arg) = args.next() {
        let flag = arg.to_str().unwrap_or("");
        if backend.parse(flag, &mut args)? {
            continue;
        }
        match flag {
            "--help" | "-h" => {
                println!(
                    "Usage: axc <source> [-c|--check] [--output/-o <path>] [--target/-t <target>] [-O0|-O1|-O2|-O3|-Os|-Oz] [backend options]\n\
                     Default optimization: -O2\n\
                     -o, --output <path>          Set the output path\n\
                     -c, --check                  Check syntax and types without linking\n\
                     -t, --target <name>          Select a target by its Rust target name (default: host)\n\
                     -L, --library-dir <path> Search a directory for native shared libraries\n\
                     -s, --static-crt             Bundle the CRT for native Windows MSVC builds\n\
                     -l, --library <kind>         Build a static or dynamic Axship library\n\
                     -e, --export <name>          Export a function from a native library\n\
                     -D, --driver-arg <arg>       Pass an argument to clang or zig cc\n\
                     -M, --llvm-arg <arg>         Pass an argument through the driver's -mllvm option\n\
                     -X, --linker-arg <arg>       Pass an argument to the linker\n\
                     -P, --opt-arg <arg>          Run LLVM opt with the supplied arguments\n\
                     -G, --llc-arg <arg>          Run LLVM llc with the supplied arguments\n\
                     -h, --help                   Show this help\n\
                     -V, --version                Show the compiler version\n\
                     Backend options may be repeated and accept --option=value."
                );
                return Ok(());
            }
            "--version" | "-V" => {
                println!("axc {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--target" | "-t" => {
                if target.is_some() {
                    return Err("target specified more than once".into());
                }
                target = Some(
                    args.next()
                        .and_then(|arg| arg.into_string().ok())
                        .filter(|arg| !arg.starts_with('-'))
                        .ok_or("expected a target after --target")?,
                );
            }
            "--output" | "-o" => {
                if requested_output.is_some() {
                    return Err("output path specified more than once".into());
                }
                let path = args
                    .next()
                    .filter(|arg| !arg.is_empty() && !arg.as_encoded_bytes().starts_with(b"-"))
                    .ok_or("expected a path after --output or -o")?;
                requested_output = Some(PathBuf::from(path));
            }
            "-c" | "--check" => check = true,
            "-L" | "--library-dir" => {
                let directory = args
                    .next()
                    .filter(|value| !value.is_empty())
                    .ok_or("expected a directory after --library-dir")?;
                library_dirs.push(PathBuf::from(directory));
            }
            "-l" | "--library" if library.is_none() => {
                library = Some(match args.next().as_deref().and_then(OsStr::to_str) {
                    Some("static") => LibraryKind::Static,
                    Some("dynamic") => LibraryKind::Dynamic,
                    _ => return Err("expected static or dynamic after --library".into()),
                });
            }
            "-e" | "--export" => {
                let name = args
                    .next()
                    .and_then(|name| name.into_string().ok())
                    .ok_or("expected a function name after --export")?;
                if name.is_empty()
                    || !name.as_bytes()[0].is_ascii_alphabetic()
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || name.starts_with("ax_")
                    || name == "main"
                    || exports.contains(&name)
                {
                    return Err(format!("invalid or duplicate library export {name:?}"));
                }
                exports.push(name);
            }
            "--project-input" => {
                if project_input.is_some() {
                    return Err("project input specified more than once".into());
                }
                project_input = Some(PathBuf::from(
                    args.next().ok_or("expected a file after --project-input")?,
                ));
            }
            "-O0" => optimization = Optimization::O0,
            "-O1" => optimization = Optimization::O1,
            "-O2" => optimization = Optimization::O2,
            "-O3" => optimization = Optimization::O3,
            "-Os" => optimization = Optimization::Size,
            "-Oz" => optimization = Optimization::MinSize,
            "-s" | "--static-crt" => static_crt = true,
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            _ if file.is_none() => file = Some(PathBuf::from(arg)),
            _ => return Err("expected exactly one source file".into()),
        }
    }
    let project = project_input
        .map(|path| {
            if file.is_some() {
                return Err("use a project input or a source file".into());
            }
            let text =
                fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
            crate::project::Sources::read_compiler_input(&text)
        })
        .transpose()?;
    let file = project
        .as_ref()
        .map(|project| project.entry())
        .or(file.as_deref())
        .ok_or("expected a source file. See axc --help")?;
    let target = rust_target_name(
        target
            .as_deref()
            .or(project.as_ref().map(|project| project.target())),
    )?;
    if project
        .as_ref()
        .is_some_and(|project| project.target() != target)
    {
        return Err("project input target does not match the requested target".into());
    }
    if library.is_some() && (project.is_none() || exports.is_empty()) {
        return Err("a native library needs an Axship project and at least one export".into());
    }
    if library.is_none() && !exports.is_empty() {
        return Err("--export requires --library".into());
    }
    if check {
        match &project {
            Some(project) => {
                project.analyze_with_exports(&exports)?;
            }
            None => {
                analyze(file, target)?;
            }
        }
        return Ok(());
    }

    build(
        file,
        BuildOptions {
            target: Some(target),
            output: requested_output,
            optimization,
            static_crt,
            backend: None,
            library_dirs,
        },
        &backend,
        project.as_ref(),
        library.map(|kind| (kind, exports.as_slice())),
    )?;
    Ok(())
}

#[derive(Clone, Copy, Default)]
pub enum Optimization {
    O0,
    O1,
    #[default]
    O2,
    O3,
    Size,
    MinSize,
}

impl Optimization {
    pub fn level(self) -> &'static str {
        match self {
            Self::O0 => "0",
            Self::O1 => "1",
            Self::O2 => "2",
            Self::O3 => "3",
            Self::Size => "s",
            Self::MinSize => "z",
        }
    }
}

#[derive(Default)]
pub struct BuildOptions<'a> {
    pub target: Option<&'a str>,
    pub output: Option<PathBuf>,
    pub optimization: Optimization,
    pub static_crt: bool,
    pub backend: Option<&'a BackendArgs>,
    pub library_dirs: Vec<PathBuf>,
}

pub fn supports_native_libraries(target: &str) -> bool {
    target.contains("-windows-")
        || target.ends_with("-darwin")
        || (target.contains("-linux-") && !target.contains("-android"))
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibraryKind {
    Static,
    Dynamic,
}

impl LibraryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Dynamic => "dynamic",
        }
    }

    pub fn filename(self, name: &str, target: &str) -> String {
        let windows = target.contains("-windows-");
        match self {
            Self::Static if target.ends_with("-msvc") => format!("{name}.lib"),
            Self::Static => format!("lib{name}.a"),
            Self::Dynamic if windows => format!("{name}.dll"),
            Self::Dynamic if target.ends_with("-darwin") => format!("lib{name}.dylib"),
            Self::Dynamic => format!("lib{name}.so"),
        }
    }
}

pub fn build_file(file: &Path, options: BuildOptions<'_>) -> Result<PathBuf, String> {
    build(
        file,
        options,
        &backend_args::BackendArgs::default(),
        None,
        None,
    )
}

pub fn build_project(
    file: &Path,
    sources: &crate::project::Sources,
    options: BuildOptions<'_>,
) -> Result<PathBuf, String> {
    let default = BackendArgs::default();
    let backend = options.backend.unwrap_or(&default);
    build(file, options, backend, Some(sources), None)
}

pub fn check_file(file: &Path, target: Option<&str>) -> Result<(), String> {
    analyze(file, rust_target_name(target)?)?;
    Ok(())
}

fn build(
    file: &Path,
    options: BuildOptions<'_>,
    backend: &backend_args::BackendArgs,
    project: Option<&crate::project::Sources>,
    library: Option<(LibraryKind, &[String])>,
) -> Result<PathBuf, String> {
    let opt = options.optimization.level();
    let static_crt = options.static_crt;
    let rust_target = rust_target_name(options.target)?;
    let native = rust_target == HOST;
    let zig_target = if native {
        None
    } else {
        Some(zig_target_name(rust_target)?)
    };
    if library.is_some() && !supports_native_libraries(rust_target) {
        return Err(format!(
            "native library builds are unavailable for {rust_target}"
        ));
    }
    let (mut functions, types) = match project {
        Some(sources) => {
            sources.analyze_with_exports(library.map_or(&[], |(_, exports)| exports))?
        }
        None => analyze(file, rust_target)?,
    };
    if static_crt && !(native && rust_target.ends_with("-msvc")) {
        return Err("--static-crt is available for native Windows MSVC builds".into());
    }
    let windows_direct_entry = native && rust_target == "x86_64-pc-windows-msvc";
    let literal_output = if windows_direct_entry {
        ir::RuntimeKind::WindowsOutput
    } else if rust_target.starts_with("x86_64-") && rust_target.contains("-linux-") {
        ir::RuntimeKind::LinuxOutput
    } else {
        ir::RuntimeKind::Full
    };
    let wasi = rust_target == "wasm32-wasip1";
    let windows = rust_target.contains("-windows-");
    let dynamic = library.is_some_and(|(kind, _)| kind == LibraryKind::Dynamic);
    let module = ir::emit_target(
        &mut functions,
        &types,
        literal_output,
        opt != "0",
        wasi,
        dynamic && windows,
    );
    if library.is_some() && module.runtime_symbols.contains("ax_init_args") {
        return Err("native libraries cannot access process arguments through the executable startup interface".into());
    }
    if std::env::var_os("AXC_DUMP_IR").is_some() {
        eprintln!("{}", module.text);
    }
    let output_extension = target_extension(rust_target);
    let output = if library.is_some() {
        options
            .output
            .ok_or("native library projects must supply an output path")?
    } else {
        output_path(file, options.output, output_extension)?
    };
    let directory = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(directory).map_err(|err| format!("{}: {err}", directory.display()))?;
    if same_path(file, &output) {
        return Err("the output path resolves to the source file".into());
    }
    if output.is_dir() {
        return Err(format!("{}: output path is a directory", output.display()));
    }
    let mut scratch = Scratch::new(directory)?;
    let mut deployment = Vec::new();
    let artifact_key = |name: &OsStr| {
        if windows { name.to_ascii_lowercase() } else { name.to_owned() }
    };
    let mut artifacts = BTreeMap::new();
    if let Some(project) = project {
        for path in project.artifacts() {
            let filename = path.file_name().ok_or("missing dependency artifact file name")?;
            if let Some(first) = artifacts.insert(artifact_key(filename), path.clone()) {
                return Err(format!("dependency artifacts {} and {} have the same file name", first.display(), path.display()));
            }
        }
    }
    if !module.imported_libraries.is_empty() {
        let mut search = options.library_dirs;
        if let Some(parent) = file.parent() {
            search.push(parent.join("lib"));
            search.push(parent.to_path_buf());
        }
        search.push(directory.to_path_buf());
        for name in &module.imported_libraries {
            let filename = OsString::from(LibraryKind::Dynamic.filename(name, rust_target));
            let key = artifact_key(&filename);
            if artifacts.contains_key(&key) {
                continue;
            }
            let source = search.iter().map(|path| path.join(&filename)).find(|path| path.is_file())
                .ok_or_else(|| format!("native library {} was not found. Use --library-dir or [build].library-dirs.", filename.to_string_lossy()))?;
            artifacts.insert(key, source);
        }
    }
    for (key, source) in artifacts {
        let filename = source.file_name().expect("artifact has file name");
        let destination = directory.join(filename);
        if output.file_name().is_some_and(|output| artifact_key(output) == key)
            || same_path(&output, &destination)
        {
            return Err(format!(
                "dependency artifact {} collides with the output file", filename.to_string_lossy()
            ));
        }
        if !same_path(&source, &destination) {
            let staged = scratch.temporary(OsStr::new(&format!("deploy-{}", deployment.len())));
            fs::copy(&source, &staged)
                .map_err(|error| format!("{}: {error}", source.display()))?;
            deployment.push((staged, destination));
        }
    }
    let ir_file = scratch.0.join("program.ll");
    fs::write(&ir_file, &module.text).map_err(|err| err.to_string())?;
    let code_input = backend.prepare_input(ir_file, &scratch.0, rust_target, opt, windows)?;
    let binary = scratch.0.join("program").with_extension(output_extension);
    let macos_cross_library = dynamic && !native && rust_target.ends_with("-darwin");
    let mut c_objects = Vec::new();
    for source in c_source_paths(file, project, &module, &output)? {
        let object = scratch.temporary(OsStr::new(&format!(
            "c-{}.{}", c_objects.len(), if windows { "obj" } else { "o" },
        )));
        let (mut compiler, name) = code_driver(zig_target.as_deref());
        compiler.arg(format!("-O{opt}")).args(backend.driver_args()).args([
            "-Qunused-arguments", "-c", "-x", "c", "-ffunction-sections", "-fdata-sections",
        ]);
        if !windows {
            compiler.arg("-fPIC");
        }
        if native && rust_target.ends_with("-msvc") && !static_crt {
            compiler.arg("-fms-runtime-lib=dll");
        }
        compiler.arg(source).arg("-o").arg(&object);
        run_command(&mut compiler, name)?;
        c_objects.push(object);
    }
    let mut cc = if macos_cross_library {
        macos_cross_linker(rust_target)?
    } else {
        code_driver(zig_target.as_deref()).0
    };
    if !native && !dynamic && !module.imported_libraries.is_empty() && rust_target.contains("-linux-") {
        // Zig can link Linux executables statically by default, which disables dlopen.
        cc.arg("-dynamic");
    }
    if library.is_some_and(|(kind, _)| kind == LibraryKind::Static) {
        if !module.imported_libraries.is_empty() {
            return Err(
                "deploy native dynamic dependencies when building the consumer of a static library"
                    .into(),
            );
        }
        let object = if code_input.extension().is_some_and(|ext| ext == "ll") {
            let object = scratch
                .0
                .join(if windows { "program.obj" } else { "program.o" });
            cc.arg(format!("-O{opt}"))
                .args(["-c", "-Wno-override-module"]);
            if !windows {
                cc.arg("-fPIC");
            }
            cc.arg(&code_input)
                .args(backend.driver_args())
                .arg("-o")
                .arg(&object);
            run_command(&mut cc, if native { "clang" } else { "zig" })?;
            object
        } else {
            code_input
        };
        let msvc = rust_target.ends_with("-msvc");
        let archive = scratch
            .0
            .join(if msvc { "program.lib" } else { "program.a" });
        let runtime = find_runtime(rust_target, &module.runtime_symbols)?;
        let archiver = if msvc { "llvm-lib" } else { "llvm-ar" };
        let mut command = Command::new(archiver);
        if msvc {
            command.arg(path_argument("/OUT:", &archive));
        } else {
            if rust_target.ends_with("-darwin") {
                command.arg("--format=darwin");
            }
            command.arg("qcsL").arg(&archive);
        }
        command.arg(object).args(&c_objects).arg(runtime);
        run_command(&mut command, archiver)?;
        publish_artifacts(deployment)?;
        fs::rename(archive, &output).map_err(|err| format!("{}: {err}", output.display()))?;
        return Ok(output);
    }
    let mut import = None;
    let binary = if let Some((_, exports)) = library {
        cc.arg("-shared");
        if !windows {
            cc.arg("-fPIC");
        }
        let name = output.file_name().ok_or("missing library file name")?;
        let binary = scratch.temporary(name);
        if windows {
            let msvc = rust_target.ends_with("-msvc");
            let staged = scratch.temporary(OsStr::new(if msvc {
                "program.lib"
            } else {
                "program.dll.a"
            }));
            let mut installed = output.clone();
            installed
                .as_mut_os_string()
                .push(if msvc { ".lib" } else { ".a" });
            if msvc {
                cc.arg("-Xlinker").arg(path_argument("/IMPLIB:", &staged));
            } else {
                cc.args(["-Xlinker", "--out-implib", "-Xlinker"])
                    .arg(&staged);
            }
            import = Some((staged, installed));
        } else if rust_target.contains("-linux-") {
            let map = scratch.temporary(OsStr::new("exports.map"));
            let contents = format!("{{ global: {}; local: *; }};\n", exports.join("; "));
            fs::write(&map, contents).map_err(|error| error.to_string())?;
            cc.arg("-Xlinker")
                .arg(path_argument("--version-script=", &map));
            cc.args(["-Xlinker", "-soname", "-Xlinker"]).arg(name);
        } else if rust_target.ends_with("-darwin") {
            let list = scratch.temporary(OsStr::new("exports.txt"));
            let contents = format!("_{}\n", exports.join("\n_"));
            fs::write(&list, contents).map_err(|error| error.to_string())?;
            cc.args(["-Xlinker", "-exported_symbols_list", "-Xlinker"])
                .arg(&list);
            cc.args(["-Xlinker", "-install_name", "-Xlinker"])
                .arg(path_argument("@rpath/", Path::new(name)));
        }
        binary
    } else {
        binary
    };
    cc.arg(format!("-O{opt}"))
        .arg("-Wno-override-module")
        .arg(&code_input)
        .args(&c_objects);
    if native && rust_target.ends_with("-msvc") {
        cc.arg("-Wl,/OPT:REF,/OPT:ICF");
    } else if rust_target.contains("linux") {
        cc.arg("-Wl,--gc-sections,--strip-all");
    } else if rust_target.ends_with("-windows-gnu") {
        cc.arg("-Wl,--gc-sections");
    } else if rust_target.contains("darwin") {
        cc.arg("-Wl,-dead_strip");
    }
    match module.runtime {
        ir::RuntimeKind::Full => link_runtime(
            &mut cc,
            rust_target,
            native,
            static_crt,
            &module.runtime_symbols,
        )?,
        ir::RuntimeKind::WindowsOutput => {
            let object = scratch.0.join("windows_output.obj");
            fs::write(&object, WINDOWS_OUTPUT).map_err(|err| err.to_string())?;
            cc.arg(object).arg("-lkernel32");
        }
        ir::RuntimeKind::None | ir::RuntimeKind::LinuxOutput => {}
    }
    if windows_direct_entry && module.runtime != ir::RuntimeKind::Full {
        // The generated entry point uses no C or Rust standard-library startup.
        cc.args([
            "-nostdlib",
            "-Wl,/nodefaultlib",
            "-Wl,/entry:main",
            "-Wl,/subsystem:console",
        ]);
    }
    cc.args(backend.driver_args()).arg("-o").arg(&binary);
    let linker = if native || macos_cross_library {
        "clang"
    } else {
        "zig"
    };
    if dynamic && rust_target.ends_with("-msvc") {
        run_msvc_library_link(&mut cc, linker)?;
    } else {
        run_command(&mut cc, linker)?;
    }
    if let Some((staged, installed)) = import {
        fs::rename(staged, &installed).map_err(|err| format!("{}: {err}", installed.display()))?;
    }
    publish_artifacts(deployment)?;
    fs::rename(&binary, &output).map_err(|err| format!("{}: {err}", output.display()))?;
    Ok(output)
}

fn code_driver(target: Option<&str>) -> (Command, &'static str) {
    if let Some(target) = target {
        let mut command = Command::new(std::env::var_os("AXC_ZIG").unwrap_or_else(|| "zig".into()));
        command.args(["cc", "-target", target]);
        (command, "zig")
    } else {
        (Command::new(std::env::var_os("AXC_CLANG").unwrap_or_else(|| "clang".into())), "clang")
    }
}

fn c_source_paths(
    entry: &Path,
    project: Option<&crate::project::Sources>,
    module: &ir::Module,
    output: &Path,
) -> Result<Vec<PathBuf>, String> {
    let mut resolved = BTreeMap::new();
    for (source, pos) in &module.c_sources {
        let declaring = project.map_or(entry, |project| project.source_at(*pos));
        let source = declaring.parent().unwrap_or(Path::new("")).join(source);
        let error = |error: io::Error| format!("{}: C source {}: {error}", declaring.display(), source.display());
        let absolute = std::path::absolute(&source).map_err(error)?;
        let identity = absolute.canonicalize().map_err(error)?;
        if !identity.is_file() {
            return Err(format!("{}: C source {} is not a file", declaring.display(), source.display()));
        }
        if same_path(&absolute, output) {
            return Err(format!("the output path resolves to C source {}", source.display()));
        }
        resolved.entry(identity).or_insert(absolute);
    }
    Ok(resolved.into_values().collect())
}

fn publish_artifacts(deployment: Vec<(PathBuf, PathBuf)>) -> Result<(), String> {
    for (staged, installed) in deployment {
        fs::rename(staged, &installed).map_err(|error| format!("{}: {error}", installed.display()))?;
    }
    Ok(())
}

fn path_argument(prefix: &str, path: &Path) -> OsString {
    let mut argument = OsString::from(prefix);
    argument.push(path);
    argument
}

fn macos_cross_linker(target: &str) -> Result<Command, String> {
    // The Zig Mach-O linker accepts the export-list option but can ignore it.
    // Use the LLVM linker for a dylib's public ABI, with Zig's system stubs.
    let zig = std::env::var_os("AXC_ZIG").unwrap_or_else(|| "zig".into());
    let env = Command::new(zig)
        .arg("env")
        .output()
        .map_err(|err| format!("could not read Zig's library directory: {err}"))?;
    let env = String::from_utf8_lossy(&env.stdout);
    let dir = env
        .lines()
        .find_map(|line| {
            let line = line.trim();
            let value = line.strip_prefix(".lib_dir =").or_else(|| {
                line.strip_prefix("\"lib_dir\"")
                    .and_then(|rest| rest.trim_start().strip_prefix(':'))
            })?;
            let quoted = value.trim().trim_end_matches(',');
            toml::from_str::<toml::Table>(&format!("path = {quoted}"))
                .ok()?
                .remove("path")?
                .as_str()
                .map(PathBuf::from)
        })
        .ok_or("zig env did not report a library directory")?;
    let system = dir.join("libc/darwin");
    if !system.join("libSystem.tbd").is_file() {
        return Err(format!(
            "Zig's Darwin system stubs are missing from {}",
            system.display()
        ));
    }
    let clang_target = match target {
        "aarch64-apple-darwin" => "arm64-apple-macos11",
        "x86_64-apple-darwin" => "x86_64-apple-macos10.13",
        _ => return Err(format!("unsupported macOS dylib target {target}")),
    };
    let mut command = Command::new(std::env::var_os("AXC_CLANG").unwrap_or_else(|| "clang".into()));
    command
        .args(["-target", clang_target, "-fuse-ld=lld", "-nostdlib"])
        .arg(path_argument("-L", &system));
    Ok(command)
}

fn run_command(command: &mut Command, name: &str) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|err| format!("could not run {name}: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{name} failed with {status}"))
    }
}

fn run_msvc_library_link(command: &mut Command, name: &str) -> Result<(), String> {
    let output = command
        .output()
        .map_err(|err| format!("could not run {name}: {err}"))?;
    let mut stdout = io::stdout().lock();
    for line in output.stdout.split_inclusive(|&byte| byte == b'\n') {
        let message = String::from_utf8_lossy(line);
        if !output.status.success()
            || message.contains("LNK")
            || !(message.contains("program.lib") && message.contains("program.exp"))
        {
            let _ = stdout.write_all(line);
        }
    }
    let _ = io::stderr().write_all(&output.stderr);
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("{name} failed with {}", output.status))
    }
}

fn analyze(file: &Path, rust_target: &str) -> Result<(Vec<ir::Function>, ir::TypeTable), String> {
    let source = fs::read_to_string(file).map_err(|err| format!("{}: {err}", file.display()))?;
    let source = syntax::normalize(&source);
    let diagnostics = diagnostic::Source::new(file, &source);
    let report = |error: syntax::Error| diagnostics.render("error", &error);
    let ast = parser::parse(&source).map_err(report)?;
    let pointer_bits = target_pointer_bits(rust_target);
    let (functions, types, warnings) =
        sema::compile_for(&ast, pointer_bits, rust_target).map_err(report)?;
    for warning in warnings {
        eprintln!("{}", diagnostics.render("warning", &warning));
    }
    Ok((functions, types))
}

pub(crate) fn target_pointer_bits(target: &str) -> u32 {
    let arch = target.split('-').next().unwrap_or_default();
    let wide = arch.contains("64") || matches!(arch, "s390x" | "sparcv9" | "bpfel" | "bpfeb");
    let narrow_abi = target.ends_with("x32") || target.ends_with("ilp32");
    if wide && !narrow_abi { 64 } else { 32 }
}

pub fn target_extension(target: &str) -> &'static str {
    if target.contains("-windows-") {
        "exe"
    } else if target == "wasm32-wasip1" {
        "wasm"
    } else {
        ""
    }
}

fn link_runtime(
    cc: &mut Command,
    target: &str,
    native: bool,
    static_crt: bool,
    symbols: &BTreeSet<&str>,
) -> Result<(), String> {
    cc.arg(find_runtime(target, symbols)?);
    if target.ends_with("-msvc") {
        if native && !static_crt {
            // Match Rust's default MSVC linkage. Clang otherwise adds libcmt for LLVM IR.
            cc.args(["-nostdlib", "-lmsvcrt", "-loldnames"]);
        }
        cc.args([
            "-lkernel32",
            "-lntdll",
            "-luserenv",
            "-lws2_32",
            "-ldbghelp",
            "-lbcrypt",
            "-ladvapi32",
        ]);
    } else if target.contains("linux") {
        cc.args(["-ldl", "-lpthread", "-lm"]);
        if target.ends_with("-musl") || !native {
            cc.arg("-lunwind");
        }
        if !target.ends_with("-musl") {
            cc.arg("-lrt");
        }
    } else if target.contains("darwin") {
        cc.arg("-lSystem");
        if native {
            cc.arg("-lresolv");
        }
    } else if target.ends_with("-windows-gnu") {
        cc.args(["-lws2_32", "-luserenv", "-lbcrypt", "-ladvapi32", "-lntdll"]);
    }
    if target.contains("-windows-") {
        // COFF linkers resolve references from selected archive members before
        // removing unused sections. Import libraries supply those definitions;
        // only surviving live references become imports in the executable.
        cc.args(["-luser32", "-lgdi32", "-lcomctl32", "-lcomdlg32", "-lole32", "-lshell32", "-lshlwapi", "-ldwmapi", "-lmsimg32"]);
    }
    if target.contains("darwin") && symbols.iter().any(|symbol| symbol.starts_with("ax_gui_")) {
        cc.args(["-framework", "AppKit", "-framework", "Foundation", "-lobjc"]);
    }
    Ok(())
}

fn output_path(
    source: &Path,
    requested: Option<PathBuf>,
    extension: &str,
) -> Result<PathBuf, String> {
    if let Some(mut path) = requested {
        let name = path.file_name().ok_or("output path needs a file name")?;
        if !path
            .as_os_str()
            .as_encoded_bytes()
            .ends_with(name.as_encoded_bytes())
        {
            return Err("output path needs a file name".into());
        }
        if extension == "exe"
            && !name
                .as_encoded_bytes()
                .last_chunk::<4>()
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(b".exe"))
        {
            path.as_mut_os_string().push(".exe");
        }
        return Ok(path);
    }

    let output = source.with_extension(extension);
    if !same_path(source, &output) {
        return Ok(output);
    }
    let mut name = source.file_name().unwrap_or_default().to_os_string();
    name.push(".out");
    if !extension.is_empty() {
        name.push(".");
        name.push(extension);
    }
    Ok(source.with_file_name(name))
}

fn runtime_filename(target: &str, host: &str) -> String {
    let (stem, extension) = if target.ends_with("-msvc") {
        ("axrt", "lib")
    } else {
        ("libaxrt", "a")
    };
    // The same-architecture Windows MSVC and Linux musl archives can coexist
    // under their usual names because their extensions differ.
    let arch = host.split('-').next().unwrap_or_default();
    let peer = if host.ends_with("-msvc") {
        format!("{arch}-unknown-linux-musl")
    } else {
        format!("{arch}-pc-windows-msvc")
    };
    if target == host || target == peer {
        format!("{stem}.{extension}")
    } else {
        format!("{stem}-{target}.{extension}")
    }
}

fn find_runtime(target: &str, symbols: &BTreeSet<&str>) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    let dir = exe
        .parent()
        .ok_or("unable to locate the compiler directory")?;
    let library = runtime_filename(target, HOST);
    let mut candidates = vec![];
    if let Some(root) = std::env::var_os("AXC_RUNTIME_DIR") {
        let root = PathBuf::from(root);
        candidates.push(root.join(&library));
        candidates.push(root.join(target).join(runtime_filename(target, target)));
    }
    candidates.push(dir.join(&library));
    let mut incompatible = Vec::new();
    for path in candidates.into_iter().filter(|path| path.is_file()) {
        if let Some(missing) = runtime_archive::missing_symbols(&path, symbols)
            && !missing.is_empty()
        {
            incompatible.push(format!(
                "{} (missing {})",
                path.display(),
                missing.join(", ")
            ));
            continue;
        }
        return Ok(path);
    }
    if incompatible.is_empty() {
        Err(format!(
            "the precompiled Rust runtime for {target} is missing. Place {library} next to the compiler in {}",
            dir.display()
        ))
    } else {
        Err(format!(
            "no compatible Rust runtime for {target}. Rebuild it with scripts/package.ps1 or scripts/build-runtime-min.ps1 -Install. Checked: {}",
            incompatible.join(" | ")
        ))
    }
}

pub fn rust_target_name(requested: Option<&str>) -> Result<&str, String> {
    let target = requested.unwrap_or(HOST);
    if target == HOST || RUST_TARGETS.lines().any(|name| name == target) {
        Ok(target)
    } else {
        Err(format!(
            "unknown Rust target {target:?}. See rustc --print target-list"
        ))
    }
}

fn zig_target_name(target: &str) -> Result<String, String> {
    if target == "wasm32-wasip1" {
        return Ok("wasm32-wasi-musl".into());
    }
    if target.starts_with("wasm") {
        return Err(format!(
            "axc supports WASI Preview 1 (wasm32-wasip1), but cannot link {target}"
        ));
    }
    let (arch, platform) = target.split_once('-').expect("validated Rust target");
    let arch = if arch == "i686" { "x86" } else { arch };
    let platform = match platform {
        "apple-darwin" => "macos",
        _ => platform
            .strip_prefix("unknown-")
            .or_else(|| {
                platform
                    .strip_prefix("pc-")
                    .filter(|part| part.starts_with("windows-"))
            })
            .unwrap_or(platform),
    };
    Ok(format!("{arch}-{platform}"))
}

#[cfg(test)]
mod target_tests {
    use super::{HOST, output_path, runtime_filename, rust_target_name, zig_target_name};
    use std::path::Path;

    #[test]
    fn cli_uses_rust_target_names() {
        assert_eq!(rust_target_name(None).unwrap(), HOST);
        assert_eq!(
            rust_target_name(Some("wasm32-wasip1")).unwrap(),
            "wasm32-wasip1"
        );
        assert!(rust_target_name(Some("wasm32-wasi-musl")).is_err());
        assert!(rust_target_name(Some("x86_64-linux-musl")).is_err());
    }

    #[test]
    fn zig_target_queries_preserve_the_selected_abi() {
        for (rust, zig) in [
            ("wasm32-wasip1", "wasm32-wasi-musl"),
            ("x86_64-unknown-linux-musl", "x86_64-linux-musl"),
            ("x86_64-pc-windows-gnu", "x86_64-windows-gnu"),
            ("aarch64-apple-darwin", "aarch64-macos"),
            ("aarch64-linux-android", "aarch64-linux-android"),
        ] {
            assert_eq!(zig_target_name(rust).unwrap(), zig);
        }
        assert!(zig_target_name("wasm32-wasip1-threads").is_err());
        assert!(zig_target_name("wasm32-wasip2").is_err());
    }

    #[test]
    fn wasi_defaults_to_a_wasm_extension() {
        assert_eq!(
            output_path(Path::new("prog.ax"), None, "wasm").unwrap(),
            Path::new("prog.wasm")
        );
        assert_eq!(
            output_path(Path::new("prog.wasm"), None, "wasm").unwrap(),
            Path::new("prog.wasm.out.wasm")
        );
    }

    #[test]
    fn default_archives_share_a_directory_without_target_suffixes() {
        let windows = "x86_64-pc-windows-msvc";
        let linux = "x86_64-unknown-linux-musl";
        assert_eq!(runtime_filename(windows, windows), "axrt.lib");
        assert_eq!(runtime_filename(linux, windows), "libaxrt.a");
        assert_eq!(runtime_filename(windows, linux), "axrt.lib");
        assert_eq!(runtime_filename(linux, linux), "libaxrt.a");
        assert_eq!(
            runtime_filename("x86_64-unknown-linux-gnu", windows),
            "libaxrt-x86_64-unknown-linux-gnu.a"
        );
        assert_eq!(
            runtime_filename(linux, "x86_64-pc-windows-gnu"),
            "libaxrt-x86_64-unknown-linux-musl.a"
        );
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

struct Scratch(PathBuf, Vec<PathBuf>);

impl Scratch {
    fn new(directory: &Path) -> Result<Self, String> {
        use std::time::{SystemTime, UNIX_EPOCH};
        let mut name = OsString::from(".axc-");
        name.push(std::process::id().to_string());
        name.push("-");
        name.push(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_string(),
        );
        let path = directory.join(name);
        fs::create_dir(&path)
            .map_err(|e| format!("could not create temporary compilation directory: {e}"))?;
        Ok(Self(path, Vec::new()))
    }

    fn temporary(&mut self, name: &OsStr) -> PathBuf {
        let path = self.0.join(name);
        self.1.push(path.clone());
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self
            .0
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.starts_with(".axc-"))
        {
            for name in [
                "program.ll",
                "optimized.ll",
                "program.o",
                "program.obj",
                "program",
                "program.exe",
                "program.wasm",
                "program.pdb",
                "program.lib",
                "program.a",
                "program.exp",
                "windows_output.obj",
            ] {
                let _ = fs::remove_file(self.0.join(name));
            }
            for path in &self.1 {
                let _ = fs::remove_file(path);
            }
            let _ = fs::remove_dir(&self.0);
        }
    }
}
