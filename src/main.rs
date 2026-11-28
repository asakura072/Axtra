mod backend_args;
mod runtime_archive;

use axc::{diagnostic, ir, parser, sema, syntax};
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const HOST: &str = env!("AXC_HOST");
const RUST_TARGETS: &str = include_str!(concat!(env!("OUT_DIR"), "/rust-targets.txt"));
#[cfg(all(target_arch = "x86_64", target_os = "windows", target_env = "msvc"))]
const WINDOWS_OUTPUT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/windows_output.obj"));
#[cfg(not(all(target_arch = "x86_64", target_os = "windows", target_env = "msvc")))]
const WINDOWS_OUTPUT: &[u8] = &[];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("axc: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let mut file = None;
    let mut target = None;
    let mut requested_output = None;
    let mut static_crt = false;
    let mut backend = backend_args::BackendArgs::default();
    let mut opt = "2";
    while let Some(arg) = args.next() {
        let flag = arg.to_str().unwrap_or("");
        if backend.parse(flag, &mut args)? {
            continue;
        }
        match flag {
            "--help" | "-h" => {
                println!(
                    "Usage: axc <source> [--output/-o <path>] [--target/-t <target>] [-O0|-O1|-O2|-O3] [backend options]\n\
                     Default optimization: -O2\n\
                     --target/-t <name>  Select a target by its Rust target name (default: host)\n\
                     --static-crt        Bundle the CRT for native Windows MSVC builds\n\
                     --driver-arg <arg>  Pass an argument to clang or zig cc\n\
                     --llvm-arg <arg>    Pass an argument through the driver's -mllvm option\n\
                     --linker-arg <arg>  Pass an argument to the linker\n\
                     --opt-arg <arg>     Run LLVM opt with the supplied arguments\n\
                     --llc-arg <arg>     Run LLVM llc with the supplied arguments\n\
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
            "-O0" => opt = "0",
            "-O1" => opt = "1",
            "-O2" => opt = "2",
            "-O3" => opt = "3",
            "--static-crt" => static_crt = true,
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            _ if file.is_none() => file = Some(PathBuf::from(arg)),
            _ => return Err("expected exactly one source file".into()),
        }
    }
    let file = file.ok_or("expected a source file. See axc --help")?;
    let rust_target = rust_target_name(target.as_deref())?;
    let native = rust_target == HOST;
    let zig_target = if native {
        None
    } else {
        Some(zig_target_name(rust_target)?)
    };
    let source = fs::read_to_string(&file).map_err(|err| format!("{}: {err}", file.display()))?;
    let source = syntax::normalize(&source);
    let diagnostics = diagnostic::Source::new(&file, &source);
    let report = |error: syntax::Error| diagnostics.render("error", &error);
    let ast = parser::parse(&source).map_err(report)?;
    let arch = rust_target.split('-').next().unwrap_or_default();
    let wide = arch.contains("64") || matches!(arch, "s390x" | "sparcv9" | "bpfel" | "bpfeb");
    let narrow_abi = rust_target.ends_with("x32") || rust_target.ends_with("ilp32");
    let pointer_bits = if wide && !narrow_abi { 64 } else { 32 };
    let (mut functions, types, warnings) =
        sema::compile_for(&ast, pointer_bits, rust_target).map_err(report)?;
    for warning in warnings {
        eprintln!("{}", diagnostics.render("warning", &warning));
    }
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
    let module = ir::emit(&mut functions, &types, literal_output, opt != "0", wasi);
    if std::env::var_os("AXC_DUMP_IR").is_some() {
        eprintln!("{}", module.text);
    }
    let output_extension = if rust_target.contains("-windows-") {
        "exe"
    } else if wasi {
        "wasm"
    } else {
        ""
    };
    let windows = output_extension == "exe";
    let output = output_path(&file, requested_output, output_extension)?;
    let directory = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(directory).map_err(|err| format!("{}: {err}", directory.display()))?;
    if same_path(&file, &output) {
        return Err("the output path resolves to the source file".into());
    }
    if output.is_dir() {
        return Err(format!("{}: output path is a directory", output.display()));
    }
    let scratch = Scratch::new(directory)?;
    let ir_file = scratch.0.join("program.ll");
    fs::write(&ir_file, module.text).map_err(|err| err.to_string())?;
    let code_input = backend.prepare_input(ir_file, &scratch.0, rust_target, opt, windows)?;
    let binary = scratch.0.join("program").with_extension(output_extension);
    let mut cc = if let Some(zig_target) = zig_target {
        let mut cc = Command::new(std::env::var_os("AXC_ZIG").unwrap_or_else(|| "zig".into()));
        cc.args(["cc", "-target"]).arg(zig_target);
        cc
    } else {
        Command::new(std::env::var_os("AXC_CLANG").unwrap_or_else(|| "clang".into()))
    };
    cc.arg(format!("-O{opt}"))
        .arg("-Wno-override-module")
        .arg(&code_input);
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
        ir::RuntimeKind::Full => {
            link_runtime(&mut cc, rust_target, native, static_crt, &module.runtime_symbols)?
        }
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
    let status = cc.status().map_err(|err| {
        format!(
            "could not run {}: {err}",
            if native { "clang" } else { "zig" }
        )
    })?;
    if !status.success() {
        return Err(format!(
            "{} failed with {status}",
            if native { "clang" } else { "zig" }
        ));
    }
    fs::rename(&binary, &output).map_err(|err| format!("{}: {err}", output.display()))?;
    Ok(())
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
        cc.args(["-lws2_32", "-luserenv", "-lbcrypt", "-lntdll"]);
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
            incompatible.push(format!("{} (missing {})", path.display(), missing.join(", ")));
            continue;
        }
        return Ok(path);
    }
    if incompatible.is_empty() {
        Err(format!("the precompiled Rust runtime for {target} is missing. Place {library} next to axc in {}", dir.display()))
    } else {
        Err(format!("no compatible Rust runtime for {target}. Rebuild it with scripts/package.ps1 or scripts/build-runtime-min.ps1 -Install. Checked: {}", incompatible.join(" | ")))
    }
}

fn rust_target_name(requested: Option<&str>) -> Result<&str, String> {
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

struct Scratch(PathBuf);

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
        Ok(Self(path))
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
                "program.exp",
                "windows_output.obj",
            ] {
                let _ = fs::remove_file(self.0.join(name));
            }
            let _ = fs::remove_dir(&self.0);
        }
    }
}
