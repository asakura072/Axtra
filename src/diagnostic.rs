use crate::syntax::{Error, Pos};
use std::fmt::Write;
use std::path::Path;
use unicode_width::UnicodeWidthStr;

pub struct Source<'a> {
    file: &'a Path,
    lines: Vec<&'a str>,
}

impl<'a> Source<'a> {
    pub fn new(file: &'a Path, source: &'a str) -> Self {
        Self {
            file,
            lines: source.split('\n').collect(),
        }
    }

    pub fn render(&self, severity: &str, diagnostic: &Error) -> String {
        render_with(severity, diagnostic, |out, pos, marker, label| {
            self.snippet(out, pos, marker, label)
        })
    }

    pub(crate) fn snippet(&self, out: &mut String, pos: Pos, marker: char, label: &str) {
        let arrow = if marker == '^' { "-->" } else { ":::" };
        let Some(line) = pos.line.checked_sub(1).and_then(|i| self.lines.get(i)) else {
            write!(out, "\n {arrow} {}", self.file.display()).unwrap();
            if !label.is_empty() {
                write!(out, "\n  = note: {label}").unwrap();
            }
            return;
        };
        let line = expand_tabs(line);
        let offset = line
            .char_indices()
            .nth(pos.col.saturating_sub(1))
            .map_or(line.len(), |(i, _)| i);
        let (before, suffix) = line.split_at(offset);
        let token: String = suffix
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let token_width = token.width().max(1);
        let columns = pos.line.to_string().len();
        let underline = marker.to_string().repeat(token_width);
        let indentation = " ".repeat(before.width());
        write!(out,
            "\n{space:>columns$} {arrow} {}:{}:{}\n{space:>columns$} |\n{number:>columns$} | {line}\n{space:>columns$} | {indentation}{underline}",
            self.file.display(), pos.line, pos.col, space = "", number = pos.line
        ).unwrap();
        if !label.is_empty() {
            write!(out, " {label}").unwrap();
        }
    }
}

pub(crate) fn render_with(
    severity: &str,
    diagnostic: &Error,
    mut snippet: impl FnMut(&mut String, Pos, char, &str),
) -> String {
    let mut out = format!("{severity}: {}", diagnostic.message);
    snippet(&mut out, diagnostic.pos, '^', "");
    for (pos, label) in &diagnostic.related {
        snippet(&mut out, *pos, '-', label);
    }
    if let Some(help) = &diagnostic.help {
        write!(out, "\n  = help: {help}").unwrap();
    }
    out
}

fn expand_tabs(line: &str) -> String {
    let mut text = String::new();
    let mut column = 0;
    for c in line.chars() {
        if c == '\t' {
            let spaces = 4 - column % 4;
            text.extend(std::iter::repeat_n(' ', spaces));
            column += spaces;
        } else {
            text.push(if c.is_control() { '�' } else { c });
            column += 1;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parser, sema, syntax};

    #[test]
    fn interpolation_points_to_the_original_source_after_an_escape() {
        let text = syntax::normalize("\tprintln(\"你好\\n {不存在}\")\r\n");
        let ast = parser::parse(&text).unwrap();
        let error = sema::compile(&ast, usize::BITS).err().unwrap();
        assert_eq!(error.pos, Pos { line: 1, col: 20 });

        let output = Source::new(Path::new("test.ax"), &text).render("error", &error);
        let underline = output.lines().last().unwrap().split_once(" | ").unwrap().1;
        assert_eq!(underline, format!("{}^^^^^^", " ".repeat(21)));
    }

    #[test]
    fn move_error_points_to_both_the_use_and_the_move() {
        let text = "var name = \"Ada\"\nval mv target = name\nprintln(\"{name}\")";
        let ast = parser::parse(text).unwrap();
        let error = sema::compile(&ast, usize::BITS).err().unwrap();
        let output = Source::new(Path::new("test.ax"), text).render("error", &error);
        assert!(output.contains("--> test.ax:3:11"));
        assert!(output.contains("::: test.ax:2:17"));
        assert!(output.contains("---- ownership moved here"));
        assert!(output.contains("help: copy the value"));
    }
}
