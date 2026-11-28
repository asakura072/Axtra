use crate::ast::*;
use crate::syntax::{self, At, Error, Pos, Result, Token};

struct Parser {
    input: Vec<char>,
    tokens: Vec<At>,
    next: usize,
    blocks: Vec<(&'static str, Pos)>,
}

const KEYWORDS: &[&str] = &[
    "def", "end", "var", "val", "fin", "mv", "struct", "impl", "enum", "if", "else", "while",
    "for", "in", "range", "loop", "break", "skip", "switch", "case", "try", "except", "and", "or",
    "not", "xor", "as", "use", "macro", "tparam", "extend", "from", "opt", "goto", "prec", "null",
    "unsafe",
];

pub fn parse(source: &str) -> Result<Vec<Stmt>> {
    let mut p = Parser::new(source, Pos { line: 1, col: 1 });
    p.body()
}

pub fn parse_interactive(source: &str, line: usize) -> Result<Vec<Stmt>> {
    let source = syntax::normalize(source);
    let source = source.strip_suffix('\n').unwrap_or(&source);
    let mut p = Parser::new(source, Pos { line, col: 1 });
    p.body().map_err(|err| {
        let eof = p.tokens.last().unwrap().pos;
        let incomplete = err.incomplete || p.eof() && err.pos == eof;
        err.at_eof(incomplete)
    })
}

pub fn parse_expression(source: &str, pos: Pos) -> Result<Expr> {
    let mut p = Parser::new(source, pos);
    p.lines();
    let expr = p.expr(0)?;
    p.lines();
    if !p.eof() {
        return p.error("unexpected token in interpolation");
    }
    Ok(expr)
}

impl Parser {
    fn new(source: &str, pos: Pos) -> Self {
        let input: Vec<char> = syntax::normalize(source).chars().collect();
        let tokens = syntax::lex(&input, 0, pos);
        Self {
            input,
            tokens,
            next: 0,
            blocks: vec![],
        }
    }

    fn at(&self) -> &At {
        &self.tokens[self.next]
    }

    fn look(&self, offset: usize) -> &Token {
        &self.tokens[(self.next + offset).min(self.tokens.len() - 1)].token
    }

    fn word_at(&self, offset: usize) -> Option<&str> {
        match self.look(offset) {
            Token::Word(w) => Some(w),
            _ => None,
        }
    }

    fn word(&self, word: &str) -> bool {
        self.word_at(0) == Some(word)
    }
    fn symbol(&self, s: &str) -> bool {
        matches!(self.look(0), Token::Symbol(x) if *x == s)
    }
    fn eof(&self) -> bool {
        matches!(self.look(0), Token::Eof)
    }

    fn bump(&mut self) -> At {
        let at = self.at().clone();
        if !self.eof() {
            self.next += 1;
        }
        at
    }

    fn eat_word(&mut self, w: &str) -> bool {
        if self.word(w) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat(&mut self, s: &str) -> bool {
        if self.symbol(s) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn need_word(&mut self, w: &str) -> Result<()> {
        if self.eat_word(w) {
            Ok(())
        } else {
            self.error(format!("expected {w}"))
        }
    }

    fn need(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            self.error(format!("expected {s}"))
        }
    }

    fn error<T>(&self, message: impl Into<String>) -> Result<T> {
        Err(match &self.at().token {
            Token::Error(error) => error.clone(),
            _ => Error::new(self.at().pos, message),
        })
    }

    fn name(&mut self) -> Result<String> {
        let at = self.bump();
        match at.token {
            Token::Word(word) if !KEYWORDS.contains(&word.as_str()) => Ok(word),
            Token::Error(error) => Err(error),
            _ => Err(Error::new(at.pos, "expected an identifier")),
        }
    }

    fn lines(&mut self) {
        while matches!(self.look(0), Token::Line) {
            self.bump();
        }
    }

    fn separators(&mut self) {
        while matches!(self.look(0), Token::Line | Token::Symbol(";")) {
            self.bump();
        }
    }

    fn done(&self) -> bool {
        matches!(self.look(0), Token::Line | Token::Eof | Token::Symbol(";"))
    }

    fn finish(&mut self) -> Result<()> {
        let omitted_boundary = self.boundary()
            && !self.blocks.is_empty()
            && self.next > 0
            && matches!(
                self.tokens[self.next - 1].token,
                Token::Line | Token::Symbol(";")
            );
        if !self.done() && !omitted_boundary {
            return self.error("expected a newline or semicolon");
        }
        self.separators();
        Ok(())
    }

    fn boundary(&self) -> bool {
        self.word("end") || self.word("else") || self.word("case") || self.word("except")
    }

    fn body(&mut self) -> Result<Vec<Stmt>> {
        self.separators();
        let mut items = vec![];
        while !self.eof() {
            if self.boundary() {
                if self.blocks.is_empty() {
                    return self.error("unmatched block boundary");
                }
                break;
            }
            items.push(self.statement()?);
            self.finish()?;
        }
        Ok(items)
    }

    fn open(&mut self, kind: &'static str, pos: Pos) -> Result<()> {
        self.finish()?;
        self.blocks.push((kind, pos));
        Ok(())
    }

    fn branch_here(&self, branch: &str, kind: &str) -> bool {
        if !self.word(branch) {
            return false;
        }
        let col = self.at().pos.col;
        let (_, current) = self.blocks[self.blocks.len() - 1];
        col == current.col
            || !self.blocks[..self.blocks.len() - 1]
                .iter()
                .any(|(k, p)| *k == kind && p.col == col)
    }

    fn close(&mut self, allow_omission: bool) -> Result<()> {
        let (kind, start) = self.blocks.pop().unwrap();
        let col = self.at().pos.col;
        if self.word("end") && self.word_at(1) == Some(kind) && col == start.col {
            self.bump();
            self.bump();
            return Ok(());
        }
        let matches_outer = if self.word("end") {
            self.blocks
                .iter()
                .any(|(k, p)| self.word_at(1) == Some(k) && p.col == col)
        } else {
            let owner = match self.word_at(0) {
                Some("else") => "if",
                Some("case") => "switch",
                Some("except") => "try",
                _ => "",
            };
            self.blocks.iter().any(|(k, _)| *k == owner)
        };
        if allow_omission && matches_outer {
            return Ok(());
        }
        if self.word("end") && self.word_at(1) == Some(kind) {
            return Err(Error::new(
                self.at().pos,
                format!(
                    "end {kind} must align with its opening keyword at column {}",
                    start.col
                ),
            )
            .related(start, format!("{kind} block starts here"))
            .help(format!("move end {kind} to column {}", start.col)));
        }
        Err(Error::new(self.at().pos, format!("expected end {kind}"))
            .related(start, format!("{kind} block starts here")))
    }

    fn statement(&mut self) -> Result<Stmt> {
        let pos = self.at().pos;
        let kind = match self.word_at(0) {
            Some("var" | "val" | "fin") if self.look(1) == &Token::Symbol("(") => {
                let binding = self.binding().unwrap();
                self.need("(")?;
                self.lines();
                let mut names = vec![self.name()?];
                while self.eat(",") {
                    self.lines();
                    names.push(self.name()?);
                }
                if names.len() < 2 {
                    return self.error("a multi-value declaration needs at least two names");
                }
                self.need(")")?;
                self.need("=")?;
                StmtKind::MultiDecl(binding, names, self.expr(0)?)
            }
            Some("var" | "val" | "fin") => StmtKind::Decl(self.declaration()?),
            Some(name)
                if name.chars().next().is_some_and(char::is_uppercase)
                    && self.look(1) == &Token::Symbol("=")
                    && self.look(2) == &Token::Line =>
            {
                self.cli_configuration(pos)?
            }
            Some("if") => {
                self.bump();
                let condition = self.expr(0)?;
                self.open("if", pos)?;
                let mut branches = vec![(condition, self.body()?)];
                let mut fallback = vec![];
                while self.branch_here("else", "if") {
                    self.bump();
                    if self.eat_word("if") {
                        let condition = self.expr(0)?;
                        self.finish()?;
                        branches.push((condition, self.body()?));
                    } else {
                        self.finish()?;
                        fallback = self.body()?;
                        break;
                    }
                }
                self.close(true)?;
                StmtKind::If(branches, fallback)
            }
            Some("while") => {
                self.bump();
                let condition = self.expr(0)?;
                self.open("while", pos)?;
                let body = self.body()?;
                self.close(true)?;
                StmtKind::While(condition, body)
            }
            Some("loop") => {
                self.bump();
                self.open("loop", pos)?;
                let body = self.body()?;
                self.close(true)?;
                StmtKind::Loop(body)
            }
            Some("for") => self.for_stmt(pos)?,
            Some("switch") => {
                self.bump();
                let value = self.expr(0)?;
                self.open("switch", pos)?;
                let mut cases = vec![];
                while self.branch_here("case", "switch") {
                    self.bump();
                    let mut values = vec![];
                    if self.eat_word("_") {
                        self.eat(":");
                    } else {
                        loop {
                            values.push(self.expr(0)?);
                            if !self.eat(",") {
                                break;
                            }
                        }
                    }
                    self.finish()?;
                    cases.push((values, self.body()?));
                }
                if cases.is_empty() {
                    return self.error("switch requires at least one case");
                }
                self.close(true)?;
                StmtKind::Switch(value, cases)
            }
            Some("unsafe") => {
                self.bump();
                self.open("unsafe", pos)?;
                let body = self.body()?;
                self.close(true)?;
                StmtKind::Unsafe(body)
            }
            Some("try") => {
                self.bump();
                self.open("try", pos)?;
                let body = self.body()?;
                let mut handlers = vec![];
                while self.branch_here("except", "try") {
                    self.bump();
                    let ty = self.ty()?;
                    let name = self.eat_word("as").then(|| self.name()).transpose()?;
                    self.finish()?;
                    handlers.push(ExceptionHandler {
                        ty,
                        name,
                        body: self.body()?,
                    });
                }
                if handlers.is_empty() {
                    return self.error("try requires at least one except");
                }
                self.close(true)?;
                StmtKind::Try(body, handlers)
            }
            Some("break" | "skip" | "goto") => {
                let cmd = self.word_at(0).unwrap().to_string();
                self.bump();
                if cmd == "goto" {
                    StmtKind::Goto(self.name()?)
                } else {
                    self.eat("@");
                    let target = if self.done() {
                        None
                    } else {
                        Some(self.name()?)
                    };
                    if cmd == "break" {
                        StmtKind::Break(target)
                    } else {
                        StmtKind::Skip(target)
                    }
                }
            }
            Some("def") => StmtKind::Function(self.function(false)?),
            Some("struct") => {
                self.bump();
                let name = self.name()?;
                self.open("struct", pos)?;
                let mut fields = vec![];
                while !self.eof() && !self.boundary() {
                    let pos = self.at().pos;
                    let opt = self.eat_word("opt");
                    let ty = self.ty()?;
                    let name = self.name()?;
                    let array = self.array_suffix()?;
                    fields.push(Field {
                        pos,
                        opt,
                        ty,
                        name,
                        array,
                    });
                    self.finish()?;
                }
                self.close(true)?;
                StmtKind::Structure(name, fields)
            }
            Some("impl" | "extend") => {
                let extended = self.eat_word("extend");
                if extended {
                    self.need_word("from")?;
                    self.need_word("struct")?;
                } else {
                    self.need_word("impl")?;
                }
                let ty = self.ty()?;
                self.open(if extended { "extend" } else { "impl" }, pos)?;
                let mut methods = vec![];
                while self.word("def") {
                    methods.push(self.function(true)?);
                    self.finish()?;
                }
                self.close(true)?;
                StmtKind::Impl(ty, methods)
            }
            Some("prec") => {
                self.bump();
                let digits = self.small_number()?;
                let base = if self.eat(",") {
                    self.small_number()?
                } else {
                    10
                };
                StmtKind::Precision(digits, base)
            }
            Some("tparam") => {
                self.bump();
                StmtKind::TParam(self.name()?)
            }
            Some("enum") => {
                self.bump();
                let name = self.name()?;
                let ty = if self.eat_word("of") {
                    Some(self.ty()?)
                } else {
                    None
                };
                self.need("=")?;
                let mut values = vec![self.expr(5)?];
                while self.eat("|") {
                    values.push(self.expr(5)?);
                }
                StmtKind::Enum(name, ty, values)
            }
            Some("use") => {
                self.bump();
                let mut paths = vec![];
                self.use_path(vec![], &mut paths)?;
                StmtKind::Use(paths)
            }
            Some("macro") => {
                self.bump();
                let name = self.name()?;
                self.need("(")?;
                let mut args = vec![];
                if !self.eat(")") {
                    loop {
                        args.push(self.name()?);
                        if self.eat(")") {
                            break;
                        }
                        self.need(",")?;
                    }
                }
                self.open("macro", pos)?;
                let body = self.body()?;
                self.close(true)?;
                StmtKind::Macro(name, args, body)
            }
            _ if self.symbol("@") => {
                self.bump();
                let name = self.name()?;
                if pos.line == self.at().pos.line && !self.eof() && self.look(0) != &Token::Line {
                    return self.error("a label must occupy its own line");
                }
                StmtKind::Label(name)
            }
            _ if self.looks_typed() => StmtKind::Decl(self.declaration()?),
            _ => self.simple()?,
        };
        Ok(Stmt { pos, kind })
    }

    fn for_stmt(&mut self, pos: Pos) -> Result<StmtKind> {
        self.need_word("for")?;
        let declared = if self.looks_typed() {
            Some(self.ty()?)
        } else {
            None
        };
        let name = self.name()?;
        self.need_word("in")?;
        let iter = if self.symbol("{") && self.word_at(1) == Some("var") {
            self.bump();
            self.need_word("var")?;
            let counter = self.name()?;
            self.need("|")?;
            let initial = self.at().pos;
            let init = self.simple()?;
            self.need(";")?;
            let cond = self.expr(0)?;
            self.need(";")?;
            let advance = self.at().pos;
            let next = self.simple()?;
            self.need("}")?;
            Iter::Custom {
                counter,
                init: Box::new(Stmt {
                    kind: init,
                    pos: initial,
                }),
                cond,
                next: Box::new(Stmt {
                    kind: next,
                    pos: advance,
                }),
            }
        } else if self.eat_word("range") {
            self.range(declared)?
        } else {
            // `[...]` is an array literal: `for int i in [1, 5]` walks two
            // elements, while `for i in range [1, 5)` walks a numeric range.
            Iter::Array(self.expr(0)?, declared)
        };
        self.open("for", pos)?;
        let body = self.body()?;
        self.close(true)?;
        Ok(StmtKind::For(name, Box::new(iter), body))
    }

    fn range(&mut self, ty: Option<TypeName>) -> Result<Iter> {
        let left_open = self.eat("(");
        if !left_open {
            self.need("[")?;
        }
        let left = self.expr(0)?;
        self.need(",")?;
        let right = if self.eat_word("inf") {
            RangeEnd::Infinity
        } else if matches!(self.look(0), Token::Symbol("," | ")" | "]")) {
            RangeEnd::Omitted
        } else {
            RangeEnd::Finite(self.expr(0)?)
        };
        let step = if self.eat(",") {
            Some(self.expr(0)?)
        } else {
            None
        };
        let right_open = self.eat(")");
        if !right_open {
            self.need("]")?;
        }
        Ok(Iter::Range {
            ty,
            left,
            right,
            step,
            left_open,
            right_open,
        })
    }

    fn cli_configuration(&mut self, pos: Pos) -> Result<StmtKind> {
        let name = self.name()?;
        self.need("=")?;
        self.finish()?;
        let mut fields = Vec::new();
        while !self.word("end") {
            let field_pos = self.at().pos;
            let (keyword, kind) = match self.word_at(0) {
                Some("argument") => ("argument", CliKind::Argument),
                Some("option") => ("option", CliKind::Option),
                Some("flag") => ("flag", CliKind::Flag),
                _ => {
                    return self
                        .error("expected argument, option, flag, or end in CLI configuration");
                }
            };
            if field_pos.col <= pos.col {
                return self.error("CLI fields must be indented under the configuration");
            }
            self.bump();
            let field_name = self.name()?;
            self.open(keyword, field_pos)?;
            let mut field = CliField {
                pos: field_pos,
                kind,
                name: field_name,
                ty: None,
                short: None,
                required: false,
                default: None,
            };
            while !self.boundary() {
                match self.word_at(0) {
                    Some("type") if field.ty.is_none() => {
                        self.bump();
                        field.ty = Some(self.ty()?);
                    }
                    Some("short") if field.short.is_none() => {
                        self.bump();
                        let at = self.bump();
                        let Token::Text(text) = at.token else {
                            return Err(Error::new(at.pos, "short expects one ASCII letter"));
                        };
                        let bytes = text.text.as_bytes();
                        if bytes.len() != 1 || !bytes[0].is_ascii_alphabetic() {
                            return Err(Error::new(at.pos, "short expects one ASCII letter"));
                        }
                        field.short = Some(char::from(bytes[0]));
                    }
                    Some("required") if !field.required => {
                        self.bump();
                        field.required = true;
                    }
                    Some("default") if field.default.is_none() => {
                        self.bump();
                        field.default = Some(self.expr(0)?);
                    }
                    _ => {
                        return self.error(
                            "expected a unique CLI property: type, short, required, or default",
                        );
                    }
                }
                self.finish()?;
            }
            self.close(false)?;
            self.finish()?;
            fields.push(field);
        }
        if self.at().pos.col != pos.col {
            return self.error("CLI configuration end must align with its name");
        }
        self.bump();
        Ok(StmtKind::Cli(name, fields))
    }

    fn use_path(
        &mut self,
        prefix: Vec<String>,
        out: &mut Vec<(Vec<String>, Option<String>)>,
    ) -> Result<()> {
        if self.eat("{") {
            self.lines();
            loop {
                self.use_path(prefix.clone(), out)?;
                self.lines();
                if self.eat("}") {
                    return Ok(());
                }
                self.need(",")?;
                self.lines();
                if self.eat("}") {
                    return Ok(());
                }
            }
        }
        let mut path = prefix;
        path.push(self.path_component()?);
        if self.symbol("..") {
            return self.error("use . for namespace and member access");
        }
        if self.eat(".") {
            return self.use_path(path, out);
        }
        let alias = if self.eat_word("as") {
            Some(self.name()?)
        } else {
            None
        };
        out.push((path, alias));
        Ok(())
    }

    fn binding(&mut self) -> Option<Binding> {
        if self.eat_word("var") {
            Some(Binding::Var)
        } else if self.eat_word("val") {
            Some(Binding::Val)
        } else if self.eat_word("fin") {
            Some(Binding::Fin)
        } else {
            None
        }
    }

    fn looks_typed(&self) -> bool {
        self.word_at(0).is_some_and(|w| !KEYWORDS.contains(&w))
            && (self.word_at(1).is_some_and(|w| !KEYWORDS.contains(&w))
                || self
                    .after_generic()
                    .is_some_and(|n| self.word_at(n).is_some()))
    }

    fn after_generic(&self) -> Option<usize> {
        if self.look(1) != &Token::Symbol("[") {
            return None;
        }
        let mut depth = 0;
        for (n, at) in self.tokens[self.next + 1..].iter().enumerate() {
            match at.token {
                Token::Symbol("[") => depth += 1,
                Token::Symbol("]") => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(n + 2);
                    }
                }
                Token::Line | Token::Eof => return None,
                _ => {}
            }
        }
        None
    }

    fn pointer_before_name(&self, mut offset: usize) -> bool {
        let start = offset;
        while matches!(self.look(offset), Token::Symbol("*" | "**")) {
            offset += 1;
        }
        if offset == start {
            return false;
        }
        if self.look(offset) == &Token::Symbol("[") {
            offset += if matches!(self.look(offset + 1), Token::Num(_)) {
                3
            } else {
                2
            };
        }
        self.word_at(offset).is_some_and(|w| !KEYWORDS.contains(&w))
    }

    fn ty(&mut self) -> Result<TypeName> {
        self.type_name(false)
    }

    fn type_name(&mut self, cast: bool) -> Result<TypeName> {
        let name = self.name()?;
        let mut args = vec![];
        if self.symbol("[") && self.word_at(1).is_some() {
            self.bump();
            loop {
                args.push(self.ty()?);
                if self.eat("]") {
                    break;
                }
                self.need(",")?;
            }
        }
        let mut pointers = 0;
        while let Token::Symbol(op @ ("*" | "**")) = self.look(0) {
            if cast {
                let previous = &self.tokens[self.next - 1];
                let width = match &previous.token {
                    Token::Word(word) => word.chars().count(),
                    Token::Symbol(symbol) => symbol.len(),
                    _ => 0,
                };
                let star = self.at();
                let adjacent =
                    star.pos.line == previous.pos.line && star.pos.col == previous.pos.col + width;
                let operand_follows = matches!(
                    self.look(1),
                    Token::Num(_) | Token::Text(_) | Token::Char(_) | Token::Symbol("(")
                ) || self
                    .word_at(1)
                    .is_some_and(|word| !KEYWORDS.contains(&word));
                if !adjacent || operand_follows {
                    break;
                }
            }
            pointers += op.len();
            self.bump();
        }
        Ok(TypeName {
            name,
            args,
            pointers,
            array: self.array_suffix()?,
        })
    }

    fn small_number(&mut self) -> Result<u32> {
        let at = self.bump();
        if let Token::Num(s) = at.token
            && let Ok(n) = s.parse::<u32>()
        {
            return Ok(n);
        }
        Err(Error::new(at.pos, "expected a nonnegative decimal integer"))
    }

    fn array_suffix(&mut self) -> Result<Option<Option<usize>>> {
        if !self.eat("[") {
            return Ok(None);
        }
        if self.eat("]") {
            return Ok(Some(None));
        }
        let size = self.small_number()? as usize;
        self.need("]")?;
        Ok(Some(Some(size)))
    }

    fn declaration(&mut self) -> Result<Decl> {
        let binding = self.binding();
        let moved = self.eat_word("mv");
        let ty = if self.looks_typed()
            || binding.is_some()
                && self.word_at(0).is_some()
                && (self.pointer_before_name(1)
                    || self
                        .after_generic()
                        .is_some_and(|n| self.pointer_before_name(n)))
        {
            Some(self.ty()?)
        } else {
            None
        };
        let mut targets = vec![(self.name()?, self.array_suffix()?)];
        while self.eat(",") {
            targets.push((self.name()?, self.array_suffix()?));
        }
        let value = if self.eat("=") {
            Some(self.expr(0)?)
        } else {
            None
        };
        Ok(Decl {
            binding: binding.unwrap_or(Binding::Var),
            moved,
            ty,
            targets,
            value,
        })
    }

    fn function(&mut self, method: bool) -> Result<Function> {
        let pos = self.at().pos;
        self.need_word("def")?;
        let start = self.next;
        let result = if self.eat("(") {
            self.lines();
            let mut args = vec![self.ty()?];
            while self.eat(",") {
                self.lines();
                args.push(self.ty()?);
            }
            self.lines();
            self.need(")")?;
            if args.len() < 2 {
                return self.error("a multi-value return type needs at least two types");
            }
            Some(TypeName { name: String::new(), args, pointers: 0, array: None })
        } else if self.word_at(0).is_some() {
            let ty = self.ty()?;
            if method && self.symbol("(") && ty.pointers > 0 {
                self.next -= 1;
                let mut result = ty;
                if let Token::Symbol(op) = self.look(0) {
                    result.pointers -= op.len();
                }
                Some(result)
            } else if self.symbol("(") {
                self.next = start;
                None
            } else {
                Some(ty)
            }
        } else {
            None
        };
        let name = if method && matches!(self.look(0), Token::Symbol(s) if is_operator(s)) {
            match self.bump().token {
                Token::Symbol(s) => s.to_owned(),
                _ => unreachable!(),
            }
        } else {
            if method && matches!(self.word_at(0), Some("and" | "or" | "xor" | "not")) {
                self.word_at(0)
                    .map(str::to_owned)
                    .inspect(|_| {
                        self.bump();
                    })
                    .unwrap()
            } else {
                self.name()?
            }
        };
        self.need("(")?;
        self.lines();
        let mut params = vec![];
        if !self.eat(")") {
            loop {
                let pos = self.at().pos;
                let binding = self.binding().unwrap_or(Binding::Val);
                if binding == Binding::Fin {
                    return self.error("a parameter cannot be fin");
                }
                let moved = self.eat_word("mv");
                let mut ty = if self.word("self") {
                    None
                } else {
                    Some(self.ty()?)
                };
                let name = self.name()?;
                if let Some(size) = self.array_suffix()? {
                    let spec = ty
                        .as_mut()
                        .ok_or_else(|| Error::new(pos, "self cannot be an array parameter"))?;
                    if spec.array.replace(size).is_some() {
                        return Err(Error::new(
                            pos,
                            "array size is already specified in the parameter type",
                        ));
                    }
                }
                params.push(Param {
                    pos,
                    binding,
                    moved,
                    ty,
                    name,
                });
                self.lines();
                if self.eat(")") {
                    break;
                }
                self.need(",")?;
                self.lines();
                if self.eat(")") {
                    break;
                }
            }
        }
        self.open("def", pos)?;
        let body = self.body()?;
        self.close(true)?;
        Ok(Function {
            pos,
            name,
            result,
            params,
            body,
        })
    }

    fn simple(&mut self) -> Result<StmtKind> {
        let expr = self.expr(0)?;
        if let Token::Symbol(
            op @ ("=" | "+=" | "-=" | "*=" | "/=" | "%=" | "**=" | "&=" | "|=" | "^=" | "<<="
            | ">>=" | "++" | "--"),
        ) = self.look(0)
        {
            let op = *op;
            self.bump();
            let rhs = if matches!(op, "++" | "--") {
                None
            } else {
                Some(self.expr(0)?)
            };
            return Ok(StmtKind::Assign(expr, op.to_owned(), rhs));
        }
        Ok(match expr.kind {
            ExprKind::Group(inner) => StmtKind::Return(Some(*inner)),
            ExprKind::Multi(ref elements) if elements.is_empty() => {
                StmtKind::Return(None)
            }
            _ => StmtKind::Expr(expr),
        })
    }

    fn expr(&mut self, min: u8) -> Result<Expr> {
        self.expression(min, false)
    }

    fn expression(&mut self, min: u8, stop_at_pipe: bool) -> Result<Expr> {
        let at = self.bump();
        let pos = at.pos;
        let first = match at.token {
            Token::Error(error) => return Err(error),
            Token::Num(n) => ExprKind::Number(n),
            Token::Text(s) => ExprKind::Text(s),
            Token::Char(c) => ExprKind::Char(c),
            Token::Bool(value) => ExprKind::Bool(value),
            Token::Word(w) if w == "null" => ExprKind::Null,
            Token::Word(w) if w == "not" => ExprKind::Unary(w, Box::new(self.expr(13)?)),
            Token::Word(w) if !KEYWORDS.contains(&w.as_str()) => ExprKind::Name(w),
            Token::Symbol(s @ ("-" | "+" | "~")) => {
                ExprKind::Unary(s.to_owned(), Box::new(self.expr(13)?))
            }
            Token::Symbol(op @ ("&" | "*" | "**")) => {
                let mut operand = self.expr(16)?;
                if op == "**" {
                    operand = Expr {
                        pos,
                        kind: ExprKind::Unary("*".into(), Box::new(operand)),
                    };
                }
                ExprKind::Unary(op[..1].into(), Box::new(operand))
            }
            Token::Symbol("(") => {
                self.lines();
                if self.eat(")") {
                    ExprKind::Multi(vec![])
                } else {
                    let first = self.expr(0)?;
                    self.lines();
                    if self.eat(",") {
                        let mut values = vec![first];
                        values.extend(self.expr_list(")")?);
                        ExprKind::Multi(values)
                    } else {
                        self.need(")")?;
                        ExprKind::Group(Box::new(first))
                    }
                }
            }
            Token::Symbol("[") => ExprKind::Array(self.expr_list("]")?),
            Token::Symbol("{") => {
                self.lines();
                self.braced_expression()?
            }
            _ => return Err(Error::new(pos, "expected an expression")),
        };
        let mut lhs = Expr { kind: first, pos };
        loop {
            let kind = if min <= 16 && self.eat("(") {
                let args = self.call_arguments(&lhs)?;
                ExprKind::Call(Box::new(lhs), args)
            } else if min <= 16 && self.symbol("..") {
                return self.error("use . for namespace and member access");
            } else if min <= 16 && self.eat(".") {
                ExprKind::Field(Box::new(lhs), self.path_component()?)
            } else if min <= 16 && self.eat("[") {
                let lo = self.expr(0)?;
                if self.eat(":") {
                    let hi = self.expr(0)?;
                    self.need("]")?;
                    ExprKind::Slice(Box::new(lhs), Box::new(lo), Box::new(hi))
                } else {
                    self.need("]")?;
                    ExprKind::Index(Box::new(lhs), Box::new(lo))
                }
            } else if min <= 15 && self.eat_word("as") {
                ExprKind::Cast(Box::new(lhs), self.type_name(true)?)
            } else {
                let op = match self.look(0) {
                    Token::Symbol(op) => *op,
                    Token::Word(op) => op.as_str(),
                    _ => break,
                };
                let precedence = match op {
                    "or" => 1,
                    "xor" => 2,
                    "and" => 3,
                    "|" => 4,
                    "^" => 5,
                    "&" => 6,
                    "==" | "!=" => 7,
                    "<" | "<=" | ">" | ">=" => 8,
                    "<<" | ">>" => 9,
                    "+" | "-" => 10,
                    "*" | "/" | "%" => 11,
                    "**" => 14,
                    _ => break,
                };
                if precedence < min || (stop_at_pipe && op == "|") {
                    break;
                }
                let op = op.to_owned();
                self.bump();
                let rhs = self.expression(precedence + u8::from(op != "**"), stop_at_pipe)?;
                ExprKind::Binary(op, Box::new(lhs), Box::new(rhs))
            };
            lhs = Expr { kind, pos };
        }
        Ok(lhs)
    }

    fn braced_expression(&mut self) -> Result<ExprKind> {
        if self.word_at(1) == Some("in") {
            let name = self.name()?;
            self.need_word("in")?;
            self.lines();
            let iter = Box::new(if self.eat_word("range") {
                self.range(None)?
            } else {
                Iter::Array(self.expression(0, true)?, None)
            });
            self.lines();
            let filter = if self.eat_word("if") {
                self.lines();
                let filter = Box::new(self.expression(0, true)?);
                self.lines();
                Some(filter)
            } else {
                None
            };
            self.need("|")?;
            self.lines();
            let value = Box::new(self.expr(0)?);
            self.lines();
            self.need("}")?;
            return Ok(ExprKind::Comprehension(Comprehension {
                name,
                iter,
                filter,
                value,
            }));
        }

        let mut fields = vec![];
        while !self.eat("}") {
            let name = self.name()?;
            self.need(":")?;
            fields.push((name, self.expr(0)?));
            self.lines();
            if self.eat("}") {
                break;
            }
            self.need(",")?;
            self.lines();
        }
        Ok(ExprKind::Object(fields))
    }

    fn path_component(&mut self) -> Result<String> {
        if self.eat("-") {
            let at = self.bump();
            if let Token::Num(n) = at.token {
                return Ok(format!("-{n}"));
            }
            return Err(Error::new(at.pos, "expected an integer enum variant"));
        }
        match self.look(0).clone() {
            Token::Num(n) => {
                self.bump();
                Ok(n)
            }
            Token::Text(literal) => {
                self.bump();
                Ok(literal.text)
            }
            _ => self.name(),
        }
    }

    fn call_arguments(&mut self, callee: &Expr) -> Result<Vec<Expr>> {
        if matches!(&callee.kind, ExprKind::Name(name)
            if matches!(name.as_str(), "size_of" | "align_of" | "offset_of"))
        {
            self.lines();
            let start = self.next;
            let pos = self.at().pos;
            if let Ok(ty) = self.ty()
                && (ty.pointers != 0 || ty.array.is_some() || !ty.args.is_empty())
            {
                self.lines();
                if self.symbol(")") || self.symbol(",") {
                    let type_end = self.next;
                    self.next = start;
                    let value = self.expr(0).ok();
                    self.lines();
                    let value = value.filter(|_| self.next == type_end).map(Box::new);
                    self.next = type_end;
                    let mut arguments = vec![Expr {
                        kind: ExprKind::LayoutType(ty, value),
                        pos,
                    }];
                    if !self.eat(")") {
                        self.need(",")?;
                        arguments.extend(self.expr_list(")")?);
                    }
                    return Ok(arguments);
                }
            }
            self.next = start;
        }
        let start = self.next;
        match self.expr_list(")") {
            Ok(args) => Ok(args),
            Err(error) => self.retry_template_argument(start, error),
        }
    }

    /// A format argument can contain a quoted expression within its braces.
    /// Ordinary argument syntax wins when it parses successfully.
    fn retry_template_argument(&mut self, start: usize, original: Error) -> Result<Vec<Expr>> {
        let mut first = start;
        while matches!(self.tokens[first].token, Token::Line | Token::Symbol("(")) {
            first += 1;
        }
        let At {
            token: Token::Text(text),
            pos,
            offset,
        } = &self.tokens[first]
        else {
            return Err(original);
        };
        if text.template_only || !text.text.contains('{') || self.input[*offset] != '"' {
            return Err(original);
        }
        let pos = *pos;
        let offset = *offset;
        let Ok((literal, end, end_pos)) = syntax::quoted_template(&self.input, offset, pos) else {
            return Err(original);
        };
        if literal.text == text.text {
            return Err(original);
        }
        let failure = self.next;
        let tail = self.tokens.split_off(first);
        self.tokens.push(At {
            token: Token::Text(literal),
            pos,
            offset,
        });
        self.tokens.extend(syntax::lex(&self.input, end, end_pos));
        self.next = start;
        match self.expr_list(")") {
            Ok(args) => Ok(args),
            Err(_) => {
                self.tokens.truncate(first);
                self.tokens.extend(tail);
                self.next = failure;
                Err(original)
            }
        }
    }

    fn expr_list(&mut self, close: &str) -> Result<Vec<Expr>> {
        self.lines();
        let mut values = vec![];
        if !self.eat(close) {
            loop {
                values.push(self.expr(0)?);
                self.lines();
                if self.eat(close) {
                    break;
                }
                self.need(",")?;
                self.lines();
                if self.eat(close) {
                    break;
                }
            }
        }
        Ok(values)
    }
}

fn is_operator(s: &str) -> bool {
    matches!(
        s,
        "+" | "-"
            | "*"
            | "/"
            | "%"
            | "**"
            | "=="
            | "!="
            | "<"
            | "<="
            | ">"
            | ">="
            | "&"
            | "|"
            | "^"
            | "<<"
            | ">>"
            | "~"
    )
}
