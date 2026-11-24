mod abi;
mod ast;
mod backend_args;
mod diagnostic;
mod ir;
mod parser;
mod sema;
mod syntax;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const HOST: &str = env!("AXC_HOST");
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
    let source = fs::read_to_string(&file).map_err(|err| format!("{}: {err}", file.display()))?;
    let source = syntax::normalize(&source);
    let diagnostics = diagnostic::Source::new(&file, &source);
    let report = |error: syntax::Error| diagnostics.render("error", &error);
    let ast = parser::parse(&source).map_err(report)?;
    let (rust_target, zig_target) = match target {
        None => (HOST.into(), zig_name(HOST)),
        Some(target) => (rust_name(&target), zig_name(&target)),
    };
    let arch = rust_target.split('-').next().unwrap_or_default();
    let wide = arch.contains("64") || matches!(arch, "s390x" | "sparcv9" | "bpfel" | "bpfeb");
    let narrow_abi = rust_target.ends_with("x32") || rust_target.ends_with("ilp32");
    let pointer_bits = if wide && !narrow_abi { 64 } else { 32 };
    let (mut functions, types, warnings) =
        sema::compile(&ast, pointer_bits).map_err(report)?;
    for warning in warnings {
        eprintln!("{}", diagnostics.render("warning", &warning));
    }
    let native = rust_target == HOST;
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
    let module = ir::emit(&mut functions, &types, literal_output, opt != "0");
    if std::env::var_os("AXC_DUMP_IR").is_some() {
        eprintln!("{}", module.text);
    }
    let windows = rust_target.contains("windows");
    let output = output_path(&file, requested_output, windows)?;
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
    let code_input = backend.prepare_input(ir_file, &scratch.0, &rust_target, opt, windows)?;
    let binary = scratch
        .0
        .join(if windows { "program.exe" } else { "program" });
    let mut cc = if native {
        Command::new(std::env::var_os("AXC_CLANG").unwrap_or_else(|| "clang".into()))
    } else {
        let mut cc = Command::new(std::env::var_os("AXC_ZIG").unwrap_or_else(|| "zig".into()));
        cc.args(["cc", "-target", &zig_target]);
        cc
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
        ir::RuntimeKind::Full => link_runtime(&mut cc, &rust_target, native, static_crt)?,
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
) -> Result<(), String> {
    cc.arg(find_runtime(target)?);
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
        cc.args(["-lSystem", "-lresolv"]);
    } else if target.ends_with("-windows-gnu") {
        cc.args(["-lws2_32", "-luserenv", "-lbcrypt", "-lntdll"]);
    }
    Ok(())
}

fn output_path(
    source: &Path,
    requested: Option<PathBuf>,
    windows: bool,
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
        if windows
            && !name
                .as_encoded_bytes()
                .last_chunk::<4>()
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(b".exe"))
        {
            path.as_mut_os_string().push(".exe");
        }
        return Ok(path);
    }

    let output = source.with_extension(if windows { "exe" } else { "" });
    if !same_path(source, &output) {
        return Ok(output);
    }
    let mut name = source.file_name().unwrap_or_default().to_os_string();
    name.push(if windows { ".out.exe" } else { ".out" });
    Ok(source.with_file_name(name))
}

fn find_runtime(target: &str) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    let dir = exe
        .parent()
        .ok_or("unable to locate the compiler directory")?;
    let library = if target.ends_with("-msvc") {
        "axrt.lib"
    } else {
        "libaxrt.a"
    };
    let mut candidates = vec![];
    if let Some(root) = std::env::var_os("AXC_RUNTIME_DIR") {
        candidates.push(PathBuf::from(root).join(target).join(library));
    }
    candidates.push(dir.join("runtime").join(target).join(library));
    if target == HOST {
        candidates.push(dir.join(library));
    }
    candidates.into_iter().find(|p| p.is_file()).ok_or_else(|| format!(
        "the precompiled Rust runtime for {target} is missing. Place {library} in runtime/{target} next to axc"
    ))
}

fn zig_name(target: &str) -> String {
    target
        .replace("-unknown-linux-", "-linux-")
        .replace("-pc-windows-", "-windows-")
        .replace("-apple-darwin", "-macos")
}

fn rust_name(target: &str) -> String {
    if target.contains("-linux-") && !target.contains("-unknown-") {
        target.replacen("-linux-", "-unknown-linux-", 1)
    } else if target.contains("-windows-") && !target.contains("-pc-") {
        target.replacen("-windows-", "-pc-windows-", 1)
    } else if target.ends_with("-macos") {
        target.replace("-macos", "-apple-darwin")
    } else {
        target.into()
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
