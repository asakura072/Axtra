use std::borrow::Cow;
use std::collections::HashMap;

use crate::ast::*;
use crate::syntax::{self, At, Error, Pos, Result, Token};

struct Parser {
    input: Vec<char>,
    tokens: Vec<At>,
    source_prompts: bool,
    next: usize,
    blocks: Vec<(Cow<'static, str>, Pos)>,
    jump_points: HashMap<String, Pos>,
    jumps: Vec<(String, Pos)>,
    gui_dimension: bool,
    gui_children: bool,
}

const KEYWORDS: &[&str] = &[
    "def", "end", "var", "val", "fin", "mv", "struct", "impl", "enum", "if", "else", "while",
    "for", "in", "range", "loop", "break", "skip", "switch", "case", "try", "except", "and", "or",
    "not", "xor", "as", "use", "macro", "tparam", "extend", "from", "opt", "goto", "prec", "null",
    "unsafe",
];

pub fn parse(source: &str) -> Result<Vec<Stmt>> {
    parse_at(source, 1)
}

pub(crate) fn parse_at(source: &str, line: usize) -> Result<Vec<Stmt>> {
    Parser::new(source, Pos { line, col: 1 }, true).program()
}

pub fn parse_interactive(source: &str, line: usize) -> Result<Vec<Stmt>> {
    let source = syntax::normalize(source);
    let source = source.strip_suffix('\n').unwrap_or(&source);
    let mut p = Parser::new(source, Pos { line, col: 1 }, false);
    p.program().map_err(|err| {
        let eof = p.tokens.last().unwrap().pos;
        // The lexer also emits an EOF token when it stops on a bad token.
        // That token's position alone cannot tell us that more input will help.
        let lex_failed = p.tokens.iter().rev().nth(1)
            .is_some_and(|at| matches!(at.token, Token::Error(_)));
        let incomplete = err.incomplete || !lex_failed && p.eof() && err.pos == eof;
        err.at_eof(incomplete)
    })
}

pub fn parse_expression(source: &str, pos: Pos) -> Result<Expr> {
    let mut p = Parser::new(source, pos, false);
    p.lines();
    let expr = p.expr(0)?;
    p.lines();
    if !p.eof() {
        return p.error("unexpected token in interpolation");
    }
    Ok(expr)
}

impl Parser {
    fn new(source: &str, pos: Pos, source_prompts: bool) -> Self {
        let input: Vec<char> = syntax::normalize(source).chars().collect();
        let tokens = syntax::lex(&input, 0, pos, source_prompts);
        Self {
            input,
            tokens,
            source_prompts,
            next: 0,
            blocks: vec![],
            jump_points: HashMap::new(),
            jumps: vec![],
            gui_dimension: false,
            gui_children: false,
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

    fn jump_name(&mut self) -> Result<String> {
        let at = self.bump();
        match at.token {
            Token::Word(name)
                if !KEYWORDS.contains(&name.as_str())
                    && !matches!(
                        name.as_str(),
                        "start" | "extern" | "args" | "self" | "of" | "inf" | "_"
                            | "argument" | "option" | "flag" | "type" | "short" | "default" | "required"
                    ) =>
            {
                Ok(name)
            }
            Token::Word(_) | Token::Bool(_) => {
                Err(Error::new(at.pos, "a jump target cannot use a language keyword or literal"))
            }
            Token::Error(error) => Err(error),
            _ => Err(Error::new(at.pos, "expected a jump target name")),
        }
    }

    fn jump_point(&mut self, name: &str, pos: Pos) -> Result<()> {
        if let Some(previous) = self.jump_points.insert(name.to_owned(), pos) {
            return Err(Error::new(pos, format!("duplicate label {name}"))
                .related(previous, "first jump target is here"));
        }
        Ok(())
    }

    fn program(&mut self) -> Result<Vec<Stmt>> {
        let items = self.body()?;
        for (name, at) in &self.jumps {
            if let Some(&target) = self.jump_points.get(name)
                && target.line <= at.line
            {
                return Err(Error::new(*at, "goto can only jump downward")
                    .related(target, "jump target is here"));
            }
        }
        Ok(items)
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
            if self.word("extern")
                && (matches!(self.look(1), Token::Text(_)) || self.word_at(1) == Some("c"))
            {
                self.foreign_declarations(&mut items)?;
            } else {
                items.push(self.statement(true)?);
            }
            self.finish()?;
        }
        Ok(items)
    }

    fn open(&mut self, kind: impl Into<Cow<'static, str>>, pos: Pos) -> Result<()> {
        self.finish()?;
        self.blocks.push((kind.into(), pos));
        Ok(())
    }

    fn close(&mut self, allow_omission: bool) -> Result<()> {
        let (kind, start) = self.blocks.pop().unwrap();
        if self.word("end") && self.word_at(1) == Some(kind.as_ref()) {
            self.bump();
            self.bump();
            return Ok(());
        }
        let matches_outer = if self.word("end") {
            self.blocks
                .iter()
                .any(|(k, _)| self.word_at(1) == Some(k.as_ref()))
        } else {
            let owner = match self.word_at(0) {
                Some("else") => "if",
                Some("case") => "switch",
                Some("except") => "try",
                _ => "",
            };
            self.blocks.iter().any(|(k, _)| k.as_ref() == owner)
        };
        if allow_omission && matches_outer {
            return Ok(());
        }
        Err(Error::new(self.at().pos, format!("expected end {kind}"))
            .related(start, format!("{kind} block starts here")))
    }

    fn statement(&mut self, allow_return: bool) -> Result<Stmt> {
        let pos = self.at().pos;
        let kind = match self.word_at(0) {
            Some("create") if self.word_at(1).is_some_and(crate::gui::component_kind) => {
                let (component, parent, index) = self.gui_declaration(true)?;
                StmtKind::GuiCreate(component, parent, index)
            }
            Some(_) if self.gui_children && self.gui_header() => {
                let (component, parent, index) = self.gui_declaration(false)?;
                StmtKind::GuiCreate(component, parent, index)
            }
            Some("window" | "dialog") if self.gui_header() => StmtKind::Gui(self.gui_declaration(false)?.0),
            Some("var" | "val" | "fin") if self.look(1) == &Token::Symbol("(") => {
                let binding = self.binding().unwrap();
                let names = self.multi_binding_names()?;
                self.need("=")?;
                StmtKind::MultiDecl(binding, names, self.expr(0)?)
            }
            Some("var" | "val" | "fin") => StmtKind::Decl(self.declaration()?),
            Some("args")
                if self.word_at(1).is_some_and(|name| !KEYWORDS.contains(&name)) =>
            {
                self.cli_configuration(pos)?
            }
            Some("if") => {
                self.bump();
                let condition = self.expr(0)?;
                self.open("if", pos)?;
                let mut branches = vec![(condition, self.body()?)];
                let mut fallback = vec![];
                while self.word("else") {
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
                while self.word("case") {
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
            Some("start") if matches!(self.look(1), Token::Word(_) | Token::Bool(_)) => {
                self.bump();
                let name = self.jump_name()?;
                self.jump_point(&name, pos)?;
                self.open(name.clone(), pos)?;
                let body = self.body()?;
                self.close(false)?;
                StmtKind::JumpBlock(name, body)
            }
            Some("try") => {
                self.bump();
                self.open("try", pos)?;
                let body = self.body()?;
                let mut handlers = vec![];
                while self.word("except") {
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
                    let name = self.jump_name()?;
                    self.jumps.push((name.clone(), pos));
                    StmtKind::Goto(name)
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
            Some("def") => StmtKind::Function(self.function(false, None)?),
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
                    let dimensions = self.array_dimensions()?;
                    fields.push(Field {
                        pos,
                        opt,
                        ty,
                        name,
                        dimensions,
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
                    methods.push(self.function(true, None)?);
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
                let name = self.jump_name()?;
                if pos.line == self.at().pos.line && !self.eof() && self.look(0) != &Token::Line {
                    return self.error("a label must occupy its own line");
                }
                self.jump_point(&name, pos)?;
                StmtKind::Label(name)
            }
            _ if self.looks_typed() => StmtKind::Decl(self.declaration()?),
            _ => self.simple(allow_return)?,
        };
        Ok(Stmt { pos, kind })
    }

    fn gui_header(&self) -> bool {
        self.word_at(0).is_some_and(crate::gui::component_kind)
            && (self.word_at(1).is_some()
                || matches!(self.look(1), Token::Line | Token::Eof | Token::Symbol(";" | "[")))
    }

    fn gui_declaration(&mut self, explicit: bool) -> Result<(GuiComponent, Option<Expr>, Option<Expr>)> {
        let pos = self.at().pos;
        if explicit {
            self.bump();
        }
        let kind = self.name()?;
        let name = if self.word_at(0).is_some() && !(explicit && self.word("in")) {
            self.name()?
        } else {
            String::new()
        };
        let index = if self.eat("[") {
            if name.is_empty() {
                return self.error("an indexed component needs a name");
            }
            let index = self.expr(0)?;
            self.need("]")?;
            if !self.gui_children && !explicit { return self.error("a window declaration cannot have an index"); }
            Some(index)
        } else { None };
        let parent = if explicit {
            self.need_word("in")?;
            Some(self.expr(0)?)
        } else { None };
        let block = if explicit { Cow::Borrowed("create") } else { Cow::Owned(kind.clone()) };
        self.open(block, pos)?;
        let mut members = Vec::new();
        while !self.eof() && !self.boundary() {
            let pos = self.at().pos;
            if self.eat_word("on") {
                let event = self.name()?;
                let mut parameters = Vec::new();
                if self.eat("(") && !self.eat(")") {
                    loop {
                        parameters.push(self.name()?);
                        if self.eat(")") { break; }
                        self.need(",")?;
                    }
                }
                self.open("on", pos)?;
                let previous = std::mem::replace(&mut self.gui_children, false);
                let body = self.body();
                self.gui_children = previous;
                let body = body?;
                self.close(true)?;
                members.push(GuiMember::Event { name: event, parameters, body });
            } else if matches!(self.word_at(0), Some("if" | "for")) {
                let previous = std::mem::replace(&mut self.gui_children, true);
                let statement = self.statement(false);
                self.gui_children = previous;
                members.push(GuiMember::Build(statement?));
            } else if self.gui_header() {
                let (child, _, index) = self.gui_declaration(false)?;
                if index.is_some() { return Err(Error::new(pos, "an indexed component belongs in a conditional or loop declaration")); }
                members.push(GuiMember::Child(child));
            } else {
                let binding = self.eat_word("bind");
                let property = self.name()?;
                let dimension = matches!(property.as_str(), "pos" | "size");
                let previous = std::mem::replace(&mut self.gui_dimension, dimension);
                let value = self.expr(0);
                self.gui_dimension = previous;
                let mut values = vec![value?];
                if dimension {
                    self.need(",")?;
                    self.gui_dimension = true;
                    let value = self.expr(0);
                    self.gui_dimension = previous;
                    values.push(value?);
                }
                members.push(GuiMember::Property { name: property, values, binding });
            }
            self.finish()?;
        }
        self.close(true)?;
        Ok((GuiComponent { pos, kind, name, members }, parent, index))
    }

    fn for_stmt(&mut self, pos: Pos) -> Result<StmtKind> {
        self.need_word("for")?;
        let initial = self.at().pos;
        if self.symbol("(") {
            let names = self.multi_binding_names()?;
            self.need("=")?;
            let values = self.expr(0)?;
            let init = StmtKind::MultiDecl(Binding::Var, names, values);
            return self.three_part_for(pos, Stmt { pos: initial, kind: init });
        }
        let declared = if self.looks_typed() {
            Some(self.ty()?)
        } else {
            None
        };
        let name = self.name()?;
        if self.eat("=") {
            let value = self.expr(0)?;
            let init = StmtKind::Decl(Decl {
                binding: Binding::Var,
                moved: false,
                ty: declared,
                targets: vec![(name, vec![])],
                value: Some(value),
            });
            return self.three_part_for(pos, Stmt { pos: initial, kind: init });
        }
        self.need_word("in")?;
        let iter = self.for_source(declared)?;
        self.open("for", pos)?;
        let body = self.body()?;
        self.close(true)?;
        Ok(StmtKind::For(name, Box::new(iter), body))
    }

    fn three_part_for(&mut self, pos: Pos, init: Stmt) -> Result<StmtKind> {
        self.need("||")?;
        let cond = self.expr(0)?;
        self.need("||")?;
        let next = Box::new(self.statement(false)?);
        self.open("for", pos)?;
        let body = self.body()?;
        self.close(true)?;
        Ok(StmtKind::ThreePartFor { init: Box::new(init), cond, next, body })
    }

    fn multi_binding_names(&mut self) -> Result<Vec<String>> {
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
        Ok(names)
    }

    fn for_source(&mut self, declared: Option<TypeName>) -> Result<Iter> {
        Ok(if self.symbol("{") && self.word_at(1) == Some("var") {
            self.bump();
            self.need_word("var")?;
            let counter = self.name()?;
            self.need("|")?;
            let initial = self.at().pos;
            let init = self.simple(true)?;
            self.need(";")?;
            let cond = self.expr(0)?;
            self.need(";")?;
            let advance = self.at().pos;
            let next = self.simple(true)?;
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
        })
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
        self.bump();
        let name = self.name()?;
        self.open("args", pos)?;
        let mut fields = Vec::new();
        while !self.eof() && !self.boundary() {
            let field_pos = self.at().pos;
            let (keyword, kind) = match self.word_at(0) {
                Some("argument") => ("argument", CliKind::Argument),
                Some("option") => ("option", CliKind::Option),
                Some("flag") => ("flag", CliKind::Flag),
                _ => {
                    return self
                        .error("expected argument, option, flag, or end args");
                }
            };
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
        self.close(false)?;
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
            && (self.word_at(self.type_head_width()).is_some_and(|w| !KEYWORDS.contains(&w))
                || self
                    .after_type_brackets()
                    .is_some_and(|n| self.word_at(n).is_some_and(|word| !KEYWORDS.contains(&word))))
    }

    fn after_type_brackets(&self) -> Option<usize> {
        let path = self.type_head_width();
        if self.look(path) != &Token::Symbol("[") {
            return None;
        }
        let mut depth = 0;
        for (n, at) in self.tokens[self.next + path..].iter().enumerate() {
            match at.token {
                Token::Symbol("[") => depth += 1,
                Token::Symbol("]") => {
                    depth -= 1;
                    let after = n + path + 1;
                    if depth == 0 && self.look(after) != &Token::Symbol("[") {
                        return Some(after);
                    }
                }
                Token::Line | Token::Eof => return None,
                _ => {}
            }
        }
        None
    }

    fn type_path_width(&self) -> usize {
        let mut width = 1;
        let mut next = 1;
        while matches!(self.look(next), Token::Symbol(".")) {
            let Some(part) = self.word_at(next + 1) else { break };
            if part.chars().next().is_some_and(char::is_uppercase) {
                width = next + 2;
            }
            next += 2;
        }
        width
    }

    fn type_head_width(&self) -> usize {
        if matches!(self.word_at(0), Some("int" | "uint" | "dec"))
            && self.look(1) == &Token::Symbol("(")
        {
            let mut depth = 1;
            for (offset, at) in self.tokens[self.next + 2..].iter().enumerate() {
                match at.token {
                    Token::Symbol("(") => depth += 1,
                    Token::Symbol(")") => {
                        depth -= 1;
                        if depth == 0 {
                            return offset + 3;
                        }
                    }
                    Token::Line | Token::Eof => break,
                    _ => {}
                }
            }
        }
        self.type_path_width()
    }

    fn pointer_before_name(&self, mut offset: usize) -> bool {
        let start = offset;
        while matches!(self.look(offset), Token::Symbol("*" | "**")) {
            offset += 1;
        }
        if offset == start {
            return false;
        }
        while self.look(offset) == &Token::Symbol("[") {
            offset += 1 + usize::from(matches!(self.look(offset + 1), Token::Num(_)));
            if self.look(offset) != &Token::Symbol("]") {
                return false;
            }
            offset += 1;
        }
        self.word_at(offset).is_some_and(|w| !KEYWORDS.contains(&w))
    }

    fn ty(&mut self) -> Result<TypeName> {
        self.type_name(false)
    }

    fn type_name(&mut self, cast: bool) -> Result<TypeName> {
        let end = self.next + self.type_path_width();
        let mut name = self.name()?;
        while self.next < end {
            self.need(".")?;
            name.push('.');
            name.push_str(&self.name()?);
        }
        if matches!(name.as_str(), "int" | "uint" | "dec") && self.eat("(") {
            let width = self.small_number()? as usize;
            if !(1..=crate::abi::MAX_NUMERIC_WIDTH).contains(&width) {
                return self.error(format!("numeric bit width must be in 1..={}", crate::abi::MAX_NUMERIC_WIDTH));
            }
            self.need(")")?;
            name = format!("{name}({width})");
        }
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
            dimensions: self.array_dimensions()?,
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

    fn array_dimensions(&mut self) -> Result<Vec<Option<usize>>> {
        let mut dimensions = vec![];
        while self.eat("[") {
            if self.eat("]") {
                dimensions.push(None);
            } else {
                dimensions.push(Some(self.small_number()? as usize));
                self.need("]")?;
            }
        }
        Ok(dimensions)
    }

    fn declaration(&mut self) -> Result<Decl> {
        let binding = self.binding();
        let moved = self.eat_word("mv");
        let ty = if self.looks_typed()
            || binding.is_some()
                && self.word_at(0).is_some()
                && (self.pointer_before_name(self.type_head_width())
                    || self
                        .after_type_brackets()
                        .is_some_and(|n| self.pointer_before_name(n)))
        {
            Some(self.ty()?)
        } else {
            None
        };
        let name = self.name()?;
        if self.eat("(") {
            let pos = self.at().pos;
            let mut args = self.argument_list(")", false)?;
            self.need("=")?;
            let source = self.expr(0)?;
            let ExprKind::Call(callee, formula) = source.kind else {
                return Err(Error::new(source.pos, "a symbolic declaration takes expr(formula)"));
            };
            let mut head = callee.as_ref();
            let mut path = Vec::new();
            while let ExprKind::Field(parent, field) = &head.kind {
                path.push(field.as_str());
                head = parent;
            }
            if let ExprKind::Name(name) = &head.kind { path.push(name); }
            if !matches!(path.as_slice(), ["expr"] | ["expr", "math"] | ["expr", "math", "std"]) || formula.len() != 1 {
                return Err(Error::new(source.pos, "a symbolic declaration takes expr(formula)"));
            }
            args.insert(0, formula.into_iter().next().unwrap());
            return Ok(Decl {
                binding: binding.unwrap_or(Binding::Var),
                moved,
                ty,
                targets: vec![(name, vec![])],
                value: Some(Expr {
                    pos,
                    kind: ExprKind::Call(Box::new(Expr { pos, kind: ExprKind::Name("#ax-expr".into()) }), args),
                }),
            });
        }
        let mut targets = vec![(name, self.array_dimensions()?)];
        while self.eat(",") {
            targets.push((self.name()?, self.array_dimensions()?));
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

    fn foreign_declarations(&mut self, items: &mut Vec<Stmt>) -> Result<()> {
        let opening = self.bump().pos;
        let c_source = self.eat_word("c");
        let source_pos = self.at().pos;
        let Token::Text(source) = self.look(0) else {
            return self.error("expected a quoted native library name or a .c path after extern c");
        };
        let source = if c_source {
            ForeignSource::C(source.text.clone())
        } else {
            ForeignSource::Library(source.text.clone())
        };
        self.bump();
        if self.word("def") {
            let function = self.function(false, Some((source, source_pos)))?;
            items.push(Stmt {
                pos: opening,
                kind: StmtKind::Function(function),
            });
            return Ok(());
        }

        self.open("extern", opening)?;
        let start = items.len();
        while self.word("def") {
            let function = self.function(false, Some((source.clone(), source_pos)))?;
            items.push(Stmt {
                pos: function.pos,
                kind: StmtKind::Function(function),
            });
            self.finish()?;
        }
        if !self.eof() && !self.boundary() {
            return self.error("an extern block only accepts def declarations");
        }
        self.close(false)?;
        if items.len() == start {
            return Err(Error::new(opening, "an extern block needs at least one def declaration"));
        }
        Ok(())
    }

    fn function(&mut self, method: bool, foreign: Option<(ForeignSource, Pos)>) -> Result<Function> {
        let pos = self.at().pos;
        self.need_word("def")?;
        let start = self.next;
        // `def dec(...)` may also be a procedure declaration.
        let width_procedure = matches!(self.word_at(0), Some("int" | "uint" | "dec"))
            && self.look(1) == &Token::Symbol("(")
            && !matches!(self.look(2), Token::Num(_))
            && self.word_at(self.type_head_width()).is_none();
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
            Some(TypeName { name: String::new(), args, pointers: 0, dimensions: vec![] })
        } else if self.word_at(0).is_some() && !width_procedure {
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
                let mut dimensions = self.array_dimensions()?;
                if !dimensions.is_empty() {
                    let spec = ty
                        .as_mut()
                        .ok_or_else(|| Error::new(pos, "self cannot be an array parameter"))?;
                    dimensions.append(&mut spec.dimensions);
                    spec.dimensions = dimensions;
                }
                let default = if self.eat("=") {
                    if ty.is_none() {
                        return Err(Error::new(pos, "self cannot have a default"));
                    }
                    self.lines();
                    Some(self.expr(0)?)
                } else {
                    None
                };
                params.push(Param {
                    pos,
                    binding,
                    moved,
                    ty,
                    name,
                    default,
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
        let (body, foreign) = if let Some((source, pos)) = foreign {
            let symbol = if self.eat_word("as") {
                let at = self.bump();
                let Token::Text(symbol) = at.token else {
                    return Err(Error::new(at.pos, "expected a quoted foreign symbol name"));
                };
                symbol.text
            } else {
                name.clone()
            };
            (Vec::new(), Some(ForeignImport { source, symbol, pos }))
        } else {
            self.open("def", pos)?;
            let body = self.body()?;
            self.close(true)?;
            (body, None)
        };
        Ok(Function {
            pos,
            name,
            result,
            params,
            body,
            foreign,
        })
    }

    fn simple(&mut self, allow_return: bool) -> Result<StmtKind> {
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
            ExprKind::Group(inner) if allow_return => StmtKind::Return(Some(*inner)),
            ExprKind::Multi(ref elements) if allow_return && elements.is_empty() => {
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
            Token::Word(w) if w == "range" => ExprKind::Range(Box::new(self.range(None)?)),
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
            let kind = if min <= 16 && self.gui_dimension && self.eat("%") {
                ExprKind::Call(Box::new(Expr { pos, kind: ExprKind::Name("#gui-percent".into()) }), vec![lhs])
            } else if min <= 16 && self.eat("(") {
                let args = self.call_arguments(&lhs)?;
                ExprKind::Call(Box::new(lhs), args)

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
                    "and" | "before" | "after" => 3,
                    "|" => 4,
                    "^" => 5,
                    "&" => 6,
                    "==" | "!=" => 7,
                    "<" | "<=" | ">" | ">=" => 8,
                    "<<" | ">>" => 9,
                    "+" | "-" => 10,
                    "*" | "/" | "%" => 11,
                    ".." | "in" => 13,
                    "**" => 14,
                    _ => break,
                };
                if precedence < min || (stop_at_pipe && op == "|") {
                    break;
                }
                let op = op.to_owned();
                self.bump();
                if op == "in" {
                    let encoding = self.encoding_label()?;
                    let index = if self.eat("[") {
                        let index = self.expr(0)?;
                        self.need("]")?;
                        Some(Box::new(index))
                    } else {
                        None
                    };
                    ExprKind::EncodedPattern(Box::new(lhs), encoding, index)
                } else {
                    if op == ".." && matches!(&lhs.kind, ExprKind::Name(n) if n == "std") {
                        return Err(Error::new(pos, "use . for namespace and member access"));
                    }
                    let rhs = self.expression(precedence + u8::from(op != "**"), stop_at_pipe)?;
                    ExprKind::Binary(op, Box::new(lhs), Box::new(rhs))
                }
            };
            lhs = Expr { kind, pos };
        }
        Ok(lhs)
    }

    fn encoding_label(&mut self) -> Result<String> {
        let mut label = match self.bump() {
            At { token: Token::Word(word), .. } => word,
            at => return Err(Error::new(at.pos, "expected an encoding name after in")),
        };
        while self.symbol("-") && matches!(self.look(1), Token::Word(_) | Token::Num(_)) {
            self.bump();
            match self.bump().token {
                Token::Word(part) | Token::Num(part) => {
                    label.push('-');
                    label.push_str(&part);
                }
                _ => unreachable!(),
            }
        }
        let label = label.to_ascii_lowercase().replace('_', "-");
        Ok(if label == "windows-949" { "cp949".into() } else { label })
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
                && (ty.pointers != 0 || !ty.dimensions.is_empty() || !ty.args.is_empty() || ty.name.ends_with(')'))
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
                        arguments.extend(self.argument_list(")", true)?);
                    }
                    return Ok(arguments);
                }
            }
            self.next = start;
        }
        let start = self.next;
        match self.argument_list(")", true) {
            Ok(args) => Ok(args),
            Err(error) => self.retry_template_argument(start, error),
        }
    }

    /// A format argument can contain a quoted expression within its braces.
    /// Ordinary argument syntax wins when it parses successfully.
    fn retry_template_argument(&mut self, start: usize, original: Error) -> Result<Vec<Expr>> {
        let mut first = start;
        while matches!(self.tokens[first].token, Token::Line) {
            first += 1;
        }
        if matches!(self.tokens[first].token, Token::Word(_))
            && matches!(self.tokens.get(first + 1).map(|at| &at.token), Some(Token::Symbol("=")))
        {
            first += 2;
        }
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
        self.tokens.extend(syntax::lex(&self.input, end, end_pos, self.source_prompts));
        self.next = start;
        match self.argument_list(")", true) {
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
        self.argument_list(close, false)
    }

    fn argument_list(&mut self, close: &str, call: bool) -> Result<Vec<Expr>> {
        self.lines();
        let mut values = vec![];
        if !self.eat(close) {
            loop {
                let value = if call && matches!(self.look(1), Token::Symbol("=")) && let Some(name) = self.word_at(0).map(str::to_owned) {
                    let pos = self.bump().pos;
                    self.bump();
                    self.lines();
                    Expr { pos, kind: ExprKind::NamedArgument(name, Box::new(self.expr(0)?)) }
                } else {
                    self.expr(0)?
                };
                values.push(value);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extern_blocks_keep_each_signature_and_its_source() {
        let items = parse_at(
            concat!(
                "extern c \"native/a.c\"\n",
                "    def c_int add(c_int a, c_int b) as \"native_add\"\n",
                "    def c_void clear()\n",
                "end extern\n",
                "extern \"vendor\"\n",
                "    def i32 call(i32 value) as \"VendorCall\"\n",
                "end extern\n",
                "extern \"vendor\" def i32 count()\n",
            ),
            10,
        )
        .unwrap();
        assert_eq!(items.len(), 4);
        for (item, (name, symbol, header, signature)) in items.iter().zip([
            ("add", "native_add", 10, 11),
            ("clear", "clear", 10, 12),
            ("call", "VendorCall", 14, 15),
            ("count", "count", 17, 17),
        ]) {
            let StmtKind::Function(function) = &item.kind else {
                panic!("expected a function declaration");
            };
            let foreign = function.foreign.as_ref().unwrap();
            assert_eq!(function.name, name);
            assert_eq!(foreign.symbol, symbol);
            assert_eq!(foreign.pos.line, header);
            assert_eq!(function.pos.line, signature);
            match &foreign.source {
                ForeignSource::C(path) if header == 10 => assert_eq!(path, "native/a.c"),
                ForeignSource::Library(name) if header != 10 => assert_eq!(name, "vendor"),
                source => panic!("unexpected source {source:?}"),
            }
        }
    }

    #[test]
    fn extern_blocks_require_signatures_and_a_matching_end() {
        let illegal = parse("extern \"vendor\"\n    val n = 1\nend extern").unwrap_err();
        assert!(illegal.message.contains("only accepts def declarations"));
        let empty = parse("extern \"vendor\"\nend extern").unwrap_err();
        assert!(empty.message.contains("at least one def declaration"));
        let missing = parse_interactive("extern \"vendor\"\n    def i32 count()", 1).unwrap_err();
        assert!(missing.incomplete);
        assert_eq!(missing.message, "expected end extern");
    }

    #[test]
    fn interactive_distinguishes_pasted_prompt_from_continuation() {
        let error = parse_interactive("for i in range [2,8]\n    ... end for\n", 3).unwrap_err();
        assert!(!error.incomplete);
        assert_eq!(error.pos.line, 4);
        assert_eq!(error.message, "only whitespace or a comment may follow ...");

        let partial = "val n = 1 + ...\n";
        assert!(parse_interactive(partial, 1).unwrap_err().incomplete);
        assert!(parse_interactive(&format!("{partial}    2\n"), 1).is_ok());
    }

    #[test]
    fn source_prompts_keep_physical_locations() {
        let source = ">>> if true\n... >>> val n = 1 + ...\n...         2\n    end if\n... >>>";
        let parsed = parse(source).unwrap();
        assert_eq!(parsed[0].pos, Pos { line: 1, col: 5 });

        let mismatched = parse(">>> if true\n...     end for").unwrap_err();
        assert_eq!(mismatched.pos, Pos { line: 2, col: 9 });
        assert_eq!(mismatched.message, "expected end if");

        assert!(parse(">>> ... args Options\n    flag help\n... ...     end flag\nend args").is_ok());
    }
}
