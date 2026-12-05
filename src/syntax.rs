use std::borrow::Cow;
use std::fmt;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    pub pos: Pos,
    pub message: String,
    pub related: Vec<(Pos, String)>,
    pub help: Option<String>,
    pub incomplete: bool,
}

impl Error {
    pub fn new(pos: Pos, message: impl Into<String>) -> Self {
        Self {
            pos,
            message: message.into(),
            related: vec![],
            help: None,
            incomplete: false,
        }
    }

    pub fn related(mut self, pos: Pos, message: impl Into<String>) -> Self {
        self.related.push((pos, message.into()));
        self
    }

    pub fn help(mut self, message: impl Into<String>) -> Self {
        self.help = Some(message.into());
        self
    }

    pub(crate) fn at_eof(mut self, incomplete: bool) -> Self {
        self.incomplete = incomplete;
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.pos.line, self.pos.col, self.message)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn normalize(source: &str) -> Cow<'_, str> {
    let source = source.trim_start_matches('\u{feff}');
    if source.contains('\r') {
        Cow::Owned(source.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(source)
    }
}

pub const REPL_INPUT_PROMPT: &str = ">>> ";
pub const REPL_CONTINUATION_PROMPT: &str = "... ";

pub fn strip_repl_prompts(mut line: &str) -> &str {
    while let Some(rest) = line
        .strip_prefix(REPL_INPUT_PROMPT)
        .or_else(|| line.strip_prefix(REPL_CONTINUATION_PROMPT))
    {
        line = rest;
    }
    match line {
        ">>>\n" | "...\n" => "\n",
        ">>>" | "..." => "",
        _ => line,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLiteral {
    pub text: String,
    pub(crate) openings: Vec<(usize, Pos)>,
    pub(crate) template_only: bool,
}

impl From<String> for TextLiteral {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl TextLiteral {
    pub fn interpolation_start(&self, byte_offset: usize) -> Option<Pos> {
        let entry = self
            .openings
            .binary_search_by_key(&byte_offset, |(offset, _)| *offset)
            .ok()?;
        Some(self.openings[entry].1)
    }

    fn opening(&mut self, position: Pos) {
        self.openings.push((self.text.len(), position));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Word(String),
    Num(String),
    Text(TextLiteral),
    Char(char),
    Bool(bool),
    Symbol(&'static str),
    Line,
    Error(Error),
    Eof,
}

#[derive(Clone, Debug)]
pub struct At {
    pub token: Token,
    pub pos: Pos,
    pub(crate) offset: usize,
}

pub fn radix_literal(s: &str) -> Option<(&str, u32)> {
    let (digits, base) = s.rsplit_once('_')?;
    let base: u32 = base.parse().ok()?;
    if !(2..=36).contains(&base) || digits.is_empty() {
        return None;
    }
    let mut periods = 0;
    let mut count = 0;
    for c in digits.chars() {
        if c == '.' {
            periods += 1;
        } else if c.is_digit(base) {
            count += 1;
        } else {
            return None;
        }
    }
    (count > 0 && periods <= 1).then_some((digits, base))
}

struct Lexer<'a> {
    input: &'a [char],
    next: usize,
    pos: Pos,
    continued: Option<Pos>,
    tokens: Vec<At>,
}

impl<'a> Lexer<'a> {
    fn new(input: &'a [char], next: usize, pos: Pos) -> Self {
        Self {
            input,
            next,
            pos,
            continued: None,
            tokens: vec![],
        }
    }

    fn ch(&self, offset: usize) -> Option<char> {
        self.input.get(self.next + offset).copied()
    }

    fn starts(&self, prefix: &str) -> bool {
        prefix
            .chars()
            .enumerate()
            .all(|(n, c)| self.ch(n) == Some(c))
    }

    fn take(&mut self) -> Option<char> {
        let c = self.ch(0)?;
        self.next += 1;
        match c {
            '\n' => {
                self.pos.line += 1;
                self.pos.col = 1;
            }
            '\t' => self.pos.col += 4 - (self.pos.col - 1) % 4,
            _ => self.pos.col += 1,
        }
        Some(c)
    }

    fn skip(&mut self, count: usize) {
        for _ in 0..count {
            self.take();
        }
    }

    fn line(&mut self, pos: Pos) {
        if self.continued.take().is_none() {
            self.tokens.push(At {
                token: Token::Line,
                pos,
                offset: self.next - 1,
            });
        }
    }

    fn block_comment(&mut self, start: Pos) -> Result<()> {
        self.skip(2);
        let mut depth = 1;
        while let Some(c) = self.ch(0) {
            if self.starts("/*") {
                depth += 1;
                self.skip(2);
            } else if self.starts("*/") {
                depth -= 1;
                self.skip(2);
                if depth == 0 {
                    return Ok(());
                }
            } else {
                let pos = self.pos;
                self.take();
                if c == '\n' && self.continued.is_none() {
                    self.line(pos);
                }
            }
        }
        Err(Error::new(start, "unterminated block comment").at_eof(true))
    }

    fn raw(&mut self, start: Pos) -> Result<TextLiteral> {
        self.skip(1);
        let mut end = String::from("\"");
        while let Some(c) = self.ch(0) {
            if c == '"' {
                break;
            }
            if c.is_whitespace() {
                return Err(Error::new(start, "invalid raw string delimiter"));
            }
            end.push(c);
            self.take();
        }
        if self.take() != Some('"') {
            return Err(Error::new(start, "unterminated raw string delimiter"));
        }
        let mut output = TextLiteral::default();
        while let Some(c) = self.ch(0) {
            if self.starts(&end) {
                self.skip(end.chars().count());
                return Ok(output);
            }
            if c == '"' && end == "\"" {
                break;
            }
            self.take();
            if c == '{' {
                output.opening(self.pos);
            }
            output.text.push(c);
        }
        Err(Error::new(start, "unterminated raw string").at_eof(true))
    }

    fn quoted(
        &mut self,
        mark: char,
        multiline: bool,
        start: Pos,
        template: bool,
    ) -> Result<TextLiteral> {
        self.skip(if multiline { 3 } else { 1 });
        let mut out = TextLiteral::default();
        while let Some(c) = self.ch(0) {
            if multiline && self.starts("\"\"\"") {
                self.skip(3);
                return Ok(out);
            }
            if template && self.starts("{{") {
                self.skip(2);
                out.text.push_str("{{");
                continue;
            }
            if c == '{' {
                out.opening(Pos {
                    line: self.pos.line,
                    col: self.pos.col + 1,
                });
            }
            if template && c == '{' {
                let from = self.next;
                self.interpolation()?;
                out.text.extend(&self.input[from..self.next]);
                continue;
            }
            self.take();
            if !multiline && c == mark {
                return Ok(out);
            }
            if !multiline && c == '\n' {
                break;
            }
            if c != '\\' {
                out.text.push(c);
                continue;
            }
            let err = || Error::new(start, "invalid string escape");
            let decoded = match self.take().ok_or_else(err)? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                '\\' => '\\',
                '"' => '"',
                '\'' => '\'',
                'u' => {
                    let mut code = 0;
                    for i in 0..4 {
                        let Some(digit) = self.ch(0).and_then(|c| c.to_digit(16)) else {
                            if i == 2 { break; }
                            return Err(err());
                        };
                        self.take();
                        code = code * 16 + digit;
                    }
                    char::from_u32(code).ok_or_else(err)?
                }
                _ => return Err(err()),
            };
            if decoded == '{' {
                out.opening(self.pos);
            }
            out.text.push(decoded);
        }
        Err(Error::new(start, "unterminated quoted literal").at_eof(multiline))
    }

    fn interpolation(&mut self) -> Result<()> {
        let start = self.pos;
        self.skip(1);
        let mut depth = 1;
        while let Some(c) = self.ch(0) {
            match c {
                'r' if self.starts("r\"") || self.starts("r#") => {
                    self.raw(self.pos)?;
                }
                '"' | '\'' => {
                    self.quoted(c, self.starts("\"\"\""), self.pos, false)?;
                }
                '/' if self.starts("//") => {
                    while self.ch(0).is_some_and(|ch| ch != '\n') {
                        self.take();
                    }
                }
                '/' if self.starts("/*") => {
                    let token_count = self.tokens.len();
                    self.block_comment(self.pos)?;
                    self.tokens.truncate(token_count);
                }
                '{' => {
                    depth += 1;
                    self.take();
                }
                '}' => {
                    depth -= 1;
                    self.take();
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => {
                    self.take();
                }
            }
        }
        Err(Error::new(start, "unterminated interpolation"))
    }

    fn word_or_number(&mut self, numeric: bool) -> Token {
        let start = self.next;
        while self.ch(0).is_some_and(|c| c == '_' || c.is_alphanumeric()) {
            self.take();
        }
        if numeric
            && self.ch(0) == Some('.')
            && self.ch(1).is_some_and(|c| c.is_ascii_alphanumeric())
        {
            let mut tail = self.next + 1;
            while self
                .input
                .get(tail)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
            {
                tail += 1;
            }
            let full: String = self.input[start..tail].iter().collect();
            if self.ch(1).is_some_and(|c| c.is_ascii_digit())
                || radix_literal(&full).is_some()
                || ((full.starts_with("0x") || full.starts_with("0X"))
                    && self.ch(1).is_some_and(|c| c.is_ascii_hexdigit()))
            {
                self.skip(tail - self.next);
            }
        }
        let mut text: String = self.input[start..self.next].iter().collect();
        if numeric
            && !text.contains('_')
            && !text.starts_with("0x")
            && text.ends_with(['e', 'E'])
            && matches!(self.ch(0), Some('+' | '-'))
        {
            text.push(self.take().unwrap());
            while self.ch(0).is_some_and(|c| c.is_ascii_digit()) {
                text.push(self.take().unwrap());
            }
        }
        if numeric {
            Token::Num(text)
        } else if let Some(value) = crate::literal::boolean(&text) {
            Token::Bool(value)
        } else {
            Token::Word(text)
        }
    }

    fn scan(&mut self, source_prompts: bool) -> Result<()> {
        const SYMBOLS: &[&str] = &[
            "**=", "<<=", ">>=", "==", "!=", "<=", ">=", "++", "--", "**", "<<", ">>", "+=", "-=",
            "*=", "/=", "%=", "&=", "|=", "^=", "||", "..", "(", ")", "{", "}", "[", "]", ";", ",", ":",
            ".", "@", "=", "+", "-", "*", "/", "%", "&", "|", "^", "~", "<", ">",
        ];
        while let Some(c) = self.ch(0) {
            if source_prompts && self.pos.col == 1 {
                while self.starts(REPL_INPUT_PROMPT) || self.starts(REPL_CONTINUATION_PROMPT) {
                    self.skip(REPL_INPUT_PROMPT.len());
                }
                if (self.starts(">>>") || self.starts("...")) && matches!(self.ch(3), None | Some('\n')) {
                    self.skip(3);
                }
                if self.pos.col > 1 {
                    continue;
                }
            }
            let pos = self.pos;
            let offset = self.next;
            if c == '\n' {
                self.take();
                self.line(pos);
                continue;
            }
            if c.is_whitespace() {
                self.take();
                continue;
            }
            if self.starts("//") {
                while self.ch(0).is_some_and(|ch| ch != '\n') {
                    self.take();
                }
                continue;
            }
            if self.starts("/*") {
                self.block_comment(pos)?;
                continue;
            }
            if self.continued.is_some() {
                return Err(Error::new(
                    pos,
                    "only whitespace or a comment may follow ...",
                ));
            }
            if self.starts("...") {
                self.skip(3);
                self.continued = Some(pos);
                continue;
            }
            let token = if self.starts("r\"") || self.starts("r#") {
                Token::Text(self.raw(pos)?)
            } else if c == '"' {
                Token::Text(self.quoted('"', self.starts("\"\"\""), pos, false)?)
            } else if c == '\'' {
                let s = self.quoted('\'', false, pos, false)?;
                let mut chars = s.text.chars();
                let only = chars
                    .next()
                    .filter(|_| chars.next().is_none())
                    .ok_or_else(|| Error::new(pos, "a char literal must contain one character"))?;
                Token::Char(only)
            } else if c.is_ascii_digit() {
                self.word_or_number(true)
            } else if c.is_alphabetic() || c == '_' {
                self.word_or_number(false)
            } else {
                let symbol = SYMBOLS
                    .iter()
                    .copied()
                    .find(|s| self.starts(s))
                    .ok_or_else(|| Error::new(pos, format!("unexpected character {c:?}")))?;
                self.skip(symbol.len());
                Token::Symbol(symbol)
            };
            self.tokens.push(At { token, pos, offset });
        }
        if let Some(pos) = self.continued {
            return Err(Error::new(pos, "line continuation reaches end of file").at_eof(true));
        }
        Ok(())
    }
}

pub(crate) fn lex(
    input: &[char], offset: usize, pos: Pos, source_prompts: bool,
) -> Vec<At> {
    let mut lexer = Lexer::new(input, offset, pos);
    if let Err(error) = lexer.scan(source_prompts) {
        lexer.tokens.push(At {
            pos: error.pos,
            token: Token::Error(error),
            offset: lexer.next,
        });
    }
    lexer.tokens.push(At {
        token: Token::Eof,
        pos: lexer.pos,
        offset: lexer.next,
    });
    lexer.tokens
}

pub(crate) fn quoted_template(
    input: &[char],
    offset: usize,
    pos: Pos,
) -> Result<(TextLiteral, usize, Pos)> {
    let mut lexer = Lexer::new(input, offset, pos);
    let mut literal = lexer.quoted('"', lexer.starts("\"\"\""), pos, true)?;
    literal.template_only = true;
    Ok((literal, lexer.next, lexer.pos))
}
