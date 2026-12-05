use axc::{
    ast::{ExprKind, Stmt, StmtKind},
    diagnostic, parser, sema, syntax,
};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[cfg(any(unix, windows))]
mod terminal;

use syntax::{
    REPL_CONTINUATION_PROMPT as CONTINUATION_PROMPT, REPL_INPUT_PROMPT as INPUT_PROMPT,
    strip_repl_prompts as strip_prompts,
};

fn read_stream(prompt: &str) -> io::Result<Option<String>> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut input = String::new();
    Ok((io::stdin().read_line(&mut input)? != 0).then_some(input))
}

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
    let mut pasted_prompts = false;
    let mut line = session
        .transcript
        .bytes()
        .filter(|&byte| byte == b'\n')
        .count()
        + 1;
    let mut start = line;
    #[cfg(any(unix, windows))]
    let mut terminal = terminal::Input::open();
    loop {
        let prompt = if pending.is_some() {
            CONTINUATION_PROMPT
        } else {
            INPUT_PROMPT
        };
        #[cfg(any(unix, windows))]
        let input = if let Some(terminal) = &mut terminal {
            terminal.read_line(prompt, || {
                if source.is_empty() || pasted_prompts {
                    return true;
                }
                let mut probe = source.clone();
                probe.push_str("... 0\n");
                parser::parse_interactive(&probe, start)
                    .is_err_and(|error| !error.incomplete && error.pos.line == line)
            })
        } else {
            read_stream(prompt)
        };
        #[cfg(not(any(unix, windows)))]
        let input = read_stream(prompt);
        let input = match input {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return Ok(130),
            other => other.map_err(|error| error.to_string())?,
        };
        let Some(input) = input else {
            println!();
            if let Some(error) = pending {
                eprintln!(
                    "{}",
                    diagnostic::Source::new(path, &session.transcript).render("error", &error)
                );
                return Ok(1);
            }
            return Ok(0);
        };
        let normalized = syntax::normalize(&input);
        let input = normalized.as_ref();
        let stripped = strip_prompts(input);
        let has_prompts = stripped.len() != input.len();
        if source.is_empty() {
            start = line;
            if stripped.trim().is_empty() {
                pasted_prompts = false;
                continue;
            }
            pasted_prompts = has_prompts;
        }
        let offset = source.len();
        let code = if pasted_prompts { stripped } else { input };
        source.push_str(code);
        let mut parsed = parser::parse_interactive(&source, start);
        // A copied continuation can also follow a manually entered block header.
        // Try the original input first so prompt-like text in literals stays intact.
        if !pasted_prompts
            && has_prompts
            && parsed
                .as_ref()
                .is_err_and(|error| !error.incomplete && error.pos.line == line)
        {
            source.truncate(offset);
            source.push_str(stripped);
            parsed = parser::parse_interactive(&source, start);
            pasted_prompts = true;
        }
        session.transcript.push_str(&source[offset..]);
        if !input.ends_with('\n') {
            session.transcript.push('\n');
        }
        line += 1;
        match parsed {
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
                        "Enter Axtra statements or expressions. You can paste code with its REPL prompts. Close multiline blocks with end. Enter exit or exit(), or send EOF to quit."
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
        pasted_prompts = false;
        source.clear();
    }
}
