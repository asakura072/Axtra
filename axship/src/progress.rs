use axc::driver::Optimization;
use std::fmt;
use std::io::{self, IsTerminal, Write};
use std::time::Instant;

#[derive(Default)]
pub struct Progress {
    pub quiet: bool,
    pub color: Color,
}

#[derive(Default)]
pub enum Color {
    #[default]
    Auto,
    Always,
    Never,
}

impl Color {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "auto" => Ok(Self::Auto),
            "always" => Ok(Self::Always),
            "never" => Ok(Self::Never),
            _ => Err("expected auto, always, or never after --color".into()),
        }
    }
}

impl Progress {
    pub fn status(&self, label: &str, detail: impl fmt::Display) {
        if self.quiet {
            return;
        }
        let stderr = io::stderr();
        let color = match self.color {
            Color::Always => true,
            Color::Never => false,
            Color::Auto => {
                stderr.is_terminal()
                    && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
                    && std::env::var_os("TERM").is_none_or(|value| value != "dumb")
            }
        };
        let mut stderr = stderr.lock();
        // A closed or redirected status stream must not interrupt a build.
        if color {
            let _ = writeln!(stderr, "\x1b[1;32m{label:>12}\x1b[0m {detail}");
        } else {
            let _ = writeln!(stderr, "{label:>12} {detail}");
        }
    }

    pub fn finished(&self, profile: &str, optimization: Optimization, started: Instant) {
        let optimized = match optimization {
            Optimization::O0 => "unoptimized",
            _ => "optimized",
        };
        let elapsed = started.elapsed().as_secs_f64();
        self.status(
            "Finished",
            format_args!("`{profile}` profile [{optimized}] target(s) in {elapsed:.2}s"),
        );
    }
}
