use axc::{
    ast::{ExprKind, Stmt, StmtKind},
    diagnostic, parser, sema, syntax,
};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Default)]
struct Session {
    history: Vec<(Vec<Stmt>, bool)>,
    transcript: String,
    globals: usize,
}

impl Session {
    fn submit(&mut self, statements: Vec<Stmt>, interactive: bool, start: usize, path: &Path) {
        let diagnostics = diagnostic::Source::new(path, &self.transcript);
        let entries = self
            .history
            .iter()
            .map(|(code, echo)| (code.as_slice(), *echo));
        let entries = entries.chain(std::iter::once((statements.as_slice(), interactive)));
        match sema::compile_entries(entries, usize::BITS) {
            Ok((functions, types, warnings)) => {
                for warning in warnings.iter().filter(|warning| warning.pos.line >= start) {
                    eprintln!("{}", diagnostics.render("warning", warning));
                }
                let globals = functions[0].globals;
                if super::execute(functions, types, true) == 0 {
                    self.history.push((statements, interactive));
                    self.globals = globals;
                } else {
                    axrt::interpreter::resize_globals(self.globals);
                }
            }
            Err(error) => eprintln!("{}", diagnostics.render("error", &error)),
        }
    }

    fn start_with(&mut self, path: &Path, source: &str) {
        let source = syntax::normalize(source);
        self.transcript.push_str(&source);
        if !self.transcript.ends_with('\n') {
            self.transcript.push('\n');
        }
        match parser::parse(&source) {
            Ok(code) => self.submit(code, false, 1, path),
            Err(error) => eprintln!(
                "{}",
                diagnostic::Source::new(path, &source).render("error", &error)
            ),
        }
    }
}

pub fn run(initial: Option<(PathBuf, String)>) -> Result<i32, String> {
    let mut session = Session::default();
    if let Some((path, source)) = initial {
        session.start_with(&path, &source);
    }
    println!(
        "Axtra {}. Enter help or help() for help.",
        env!("CARGO_PKG_VERSION")
    );
    let path = Path::new("<stdin>");
    let mut source = String::new();
    let mut pending = None;
    let mut line = session
        .transcript
        .bytes()
        .filter(|&byte| byte == b'\n')
        .count()
        + 1;
    let mut start = line;
    loop {
        print!("{}", if pending.is_some() { "... " } else { ">>> " });
        io::stdout().flush().map_err(|err| err.to_string())?;
        let mut input = String::new();
        let length = io::stdin()
            .read_line(&mut input)
            .map_err(|err| err.to_string())?;
        if length == 0 {
            println!();
            if let Some(error) = pending {
                eprintln!(
                    "{}",
                    diagnostic::Source::new(path, &session.transcript).render("error", &error)
                );
                return Ok(1);
            }
            return Ok(0);
        }
        let input = syntax::normalize(&input);
        if source.is_empty() {
            start = line;
            if input.trim().is_empty() {
                continue;
            }
        }
        source.push_str(&input);
        session.transcript.push_str(&input);
        if !input.ends_with('\n') {
            session.transcript.push('\n');
        }
        line += 1;
        match parser::parse_interactive(&source, start) {
            Ok(code) => {
                let command = if let [statement] = code.as_slice()
                    && let StmtKind::Expr(expr) = &statement.kind
                {
                    let target = match &expr.kind {
                        ExprKind::Call(callee, args) if args.is_empty() => callee.as_ref(),
                        _ => expr,
                    };
                    match &target.kind {
                        ExprKind::Name(name) => Some(name.as_str()),
                        _ => None,
                    }
                } else {
                    None
                };
                match command {
                    Some("exit") => return Ok(0),
                    Some("help") => println!(
                        "Enter Axtra statements or expressions. Close multiline blocks with end. Enter exit or exit(), or send EOF to quit."
                    ),
                    _ => session.submit(code, true, start, path),
                }
            }
            Err(error) if error.incomplete => {
                pending = Some(error);
                continue;
            }
            Err(error) => eprintln!(
                "{}",
                diagnostic::Source::new(path, &session.transcript).render("error", &error)
            ),
        }
        pending = None;
        source.clear();
    }
}
