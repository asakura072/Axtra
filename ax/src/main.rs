mod repl;
mod vm;

use axc::{diagnostic, parser, sema, syntax};
use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;
use std::sync::Arc;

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
    let source = syntax::normalize(&source);
    let diagnostics = diagnostic::Source::new(&path, &source);
    let report = |error: syntax::Error| diagnostics.render("error", &error);
    let ast = parser::parse(&source).map_err(report)?;
    let (functions, types, warnings) = sema::compile(&ast, usize::BITS).map_err(report)?;
    for warning in warnings {
        eprintln!("{}", diagnostics.render("warning", &warning));
    }
    Ok(execute(functions, types, false))
}

fn execute(functions: Vec<axc::ir::Function>, types: axc::ir::TypeTable, interactive: bool) -> i32 {
    let program = Arc::new(vm::Program::new(functions, types, interactive));
    axrt::interpreter::resize_globals(program.globals());
    program.execute(0, None);
    axrt::ax_finish()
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
         With no source, open the interactive prompt in a terminal or read piped source.\n\
           -c code       Execute Axtra code supplied as one argument.\n\
           -             Read Axtra source from standard input.\n\
           -i            Open the interactive prompt, after running any supplied source.\n\
           -h, --help    Show this help.\n\
           -V, --version Show the interpreter version.\n\
           --            Treat the next argument as a filename.\n\
         Arguments after the source are passed to the Axtra program."
    );
}
