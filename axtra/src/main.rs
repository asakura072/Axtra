mod program;
mod repl;

use axc::{bytecode, diagnostic, parser, sema, syntax};
use program::execute;
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};

const COMMAND_NAME: &str = env!("CARGO_BIN_NAME");

fn main() {
    match run() {
        Ok(0) => {}
        Ok(status) => std::process::exit(status),
        Err(error) => {
            eprintln!("{COMMAND_NAME}: {error}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<i32, String> {
    let mut args = std::env::args_os().skip(1);
    let mut interactive = false;
    let input = loop {
        match args.next() {
            Some(arg) if arg == "-h" || arg == "--help" => {
                print_help();
                return Ok(0);
            }
            Some(arg) if arg == "-V" || arg == "--version" => {
                println!("{COMMAND_NAME} {}", env!("CARGO_PKG_VERSION"));
                return Ok(0);
            }
            Some(arg) if arg == "-i" => interactive = true,
            Some(arg) if (arg == "-e" || arg == "--emit-bytecode") && !interactive => {
                let source = args
                    .next()
                    .ok_or("--emit-bytecode requires a source filename")?;
                let (path, text) = if source == "-" {
                    read_stdin()?
                } else {
                    read_file(source)?
                };
                let output = match args.next() {
                    Some(flag) if flag == "-o" || flag == "--output" => {
                        PathBuf::from(args.next().ok_or("expected a bytecode output path")?)
                    }
                    None if path != Path::new("<stdin>") => path.with_extension("axb"),
                    _ => return Err("usage: axtra --emit-bytecode <source> [-o <output>]".into()),
                };
                if args.next().is_some() {
                    return Err("unexpected argument after bytecode output".into());
                }
                if output == path
                    || fs::canonicalize(&output).is_ok_and(|file| {
                        fs::canonicalize(&path).is_ok_and(|source| file == source)
                    })
                {
                    return Err("the bytecode output path resolves to the source file".into());
                }
                let (functions, types) = compile_source(&path, &text)?;
                bytecode::write(
                    &output,
                    &functions,
                    &types,
                    bytecode::Format::Bytecode,
                )?;
                return Ok(0);
            }
            Some(arg)
                if !interactive && (arg == "-b" || arg == "--bytecode" || arg == "-a" || arg == "--archive") =>
            {
                let format = if arg == "-b" || arg == "--bytecode" {
                    bytecode::Format::Bytecode
                } else {
                    bytecode::Format::Archive
                };
                let path = PathBuf::from(
                    args.next()
                        .ok_or("expected a bytecode or archive filename")?,
                );
                let (functions, types) = bytecode::read(&path, axc::driver::HOST, format)?;
                axrt::interpreter::set_arguments(args.collect());
                axrt::ax_enter(0);
                return Ok(execute(functions, types, false));
            }
            Some(arg) if arg == "--project-input" && !interactive => {
                let file = args.next().ok_or("expected a file after --project-input")?;
                if args.next().is_some_and(|arg| arg != "--") {
                    return Err("use -- before project arguments".into());
                }
                let (_, text) = read_file(file)?;
                let sources = axc::project::Sources::read_compiler_input(&text)?;
                if sources.target() != axc::driver::HOST {
                    return Err("interpreting a project requires the host target".into());
                }
                let (functions, types) = sources.analyze_interpreted()?;
                axrt::interpreter::set_arguments(args.collect());
                axrt::ax_enter(0);
                return Ok(program::execute(functions, types, false));
            }
            Some(arg) if arg == "-c" => {
                let source = args.next().ok_or("-c requires a source string")?;
                let source = source
                    .into_string()
                    .map_err(|_| "-c requires Unicode source")?;
                break Some((PathBuf::from("<command>"), source));
            }
            Some(arg) if arg == "-" => break Some(read_stdin()?),
            Some(arg) if arg == "--" => break args.next().map(read_file).transpose()?,
            Some(arg) if arg.as_encoded_bytes().starts_with(b"-") => {
                return Err(format!(
                    "unknown option {}. See {COMMAND_NAME} --help",
                    arg.to_string_lossy()
                ));
            }
            Some(arg) => break Some(read_file(arg)?),
            None if interactive || io::stdin().is_terminal() => break None,
            None => break Some(read_stdin()?),
        }
    };
    axrt::interpreter::set_arguments(args.collect());
    axrt::ax_enter(0);
    if interactive || input.is_none() {
        return repl::run(input);
    }
    let (path, source) = input.unwrap();
    execute_source(&path, &source)
}

fn execute_source(path: &Path, source: &str) -> Result<i32, String> {
    let (functions, types) = compile_source(path, source)?;
    Ok(program::execute(functions, types, false))
}

fn compile_source(
    path: &Path,
    source: &str,
) -> Result<(Vec<axc::ir::Function>, axc::ir::TypeTable), String> {
    let source = syntax::normalize(source);
    let diagnostics = diagnostic::Source::new(path, &source);
    let report = |error: syntax::Error| diagnostics.render("error", &error);
    let ast = parser::parse(&source).map_err(report)?;
    let (functions, types, warnings) = sema::compile(&ast, usize::BITS).map_err(report)?;
    for warning in warnings {
        eprintln!("{}", diagnostics.render("warning", &warning));
    }
    Ok((functions, types))
}

fn read_file(arg: std::ffi::OsString) -> Result<(PathBuf, String), String> {
    let path = PathBuf::from(arg);
    let source = fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    Ok((path, source))
}

fn read_stdin() -> Result<(PathBuf, String), String> {
    let mut source = String::new();
    io::stdin()
        .read_to_string(&mut source)
        .map_err(|err| format!("<stdin>: {err}"))?;
    Ok((PathBuf::from("<stdin>"), source))
}

fn print_help() {
    println!(
        "Usage: {COMMAND_NAME} [-i] [file | -c code | -] [program arguments...]\n\
         \n\
         With no source, open the interactive prompt in a terminal or read piped source."
    );
    for (option, description) in [
        ("-c code", "Execute Axtra code supplied as one argument."),
        (
            "-e, --emit-bytecode <source> [-o <output>]",
            "Write VM bytecode (.axb).",
        ),
        ("-b, --bytecode <file> [arguments...]", "Run a bytecode file."),
        (
            "-a, --archive <file> [arguments...]",
            "Run an Axship archive (.axz).",
        ),
        ("-", "Read Axtra source from standard input."),
        (
            "-i",
            "Open the interactive prompt, after running any supplied source.",
        ),
        ("-h, --help", "Show this help."),
        ("-V, --version", "Show the interpreter version."),
        ("--", "Treat the next argument as a filename."),
    ] {
        println!("{option:44} {description}");
    }
    println!("Arguments after the source are passed to the Axtra program.");
}
