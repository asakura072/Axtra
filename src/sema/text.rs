use crate::ast::ExprKind as E;

use super::*;

fn strings() -> Ty {
    Ty::Array(Box::new(STR_T), None)
}

pub(super) fn signature(path: &[String]) -> Option<u32> {
    let name = match path {
        [name] => name,
        [root, name] if root == "text" => name,
        [std, root, name] if std == "std" && root == "text" => name,
        _ => return None,
    };
    Some(match name.as_str() {
        "contains" => TEXT_CONTAINS,
        "starts_with" => TEXT_STARTS,
        "ends_with" => TEXT_ENDS,
        "find" => TEXT_FIND,
        "split" => TEXT_SPLIT,
        "replace" => TEXT_REPLACE,
        "remove" => TEXT_REMOVE,
        "remove_prefix" => TEXT_REMOVE_PREFIX,
        "remove_suffix" => TEXT_REMOVE_SUFFIX,
        "join" => TEXT_JOIN,
        "regex" => PAT_REGEX,
        _ => return None,
    })
}

pub(super) fn is_class(name: &str) -> bool {
    matches!(
        name,
        "letter" | "digit" | "whitespace" | "lowercase" | "uppercase" | "alphanumeric"
    )
}

fn unbound(env: &Scope, name: &str) -> bool {
    !env.names.contains_key(name)
        && !env.default_args.contains_key(name)
        && !env.macro_args.contains_key(name)
}

fn bare_scalar(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some() && chars.next().is_none()
}

fn implicit_letter(env: &Scope, expr: &Expr) -> bool {
    matches!(&expr.kind, E::Name(n) if unbound(env, n) && bare_scalar(n) && n.chars().any(char::is_uppercase))
}

fn any_mode(env: &Scope, expr: &Expr) -> Option<Result<&'static str>> {
    match &expr.kind {
        E::Name(name) if name == "any" && unbound(env, name) => Some(Ok("greedy")),
        E::Call(base, args) if matches!(&base.kind, E::Name(n) if n == "any" && unbound(env, n)) => {
            Some(match args.as_slice() {
                [
                    Expr {
                        kind: E::Name(n), ..
                    },
                ] if n == "greedy" => Ok("greedy"),
                [
                    Expr {
                        kind: E::Name(n), ..
                    },
                ] if n == "lazy" => Ok("lazy"),
                _ => Err(Error::new(expr.pos, "any expects greedy or lazy")),
            })
        }
        _ => None,
    }
}

fn composition(op: &str) -> bool {
    matches!(op, "+" | "before" | "after" | "or" | "and")
}

fn flatten<'a>(expr: &'a Expr, operands: &mut Vec<&'a Expr>, operators: &mut Vec<&'a str>) {
    if let E::Binary(op, a, b) = &expr.kind
        && composition(op)
    {
        flatten(a, operands, operators);
        operators.push(op);
        flatten(b, operands, operators);
    } else {
        operands.push(expr);
    }
}

impl Compiler {
    pub(super) fn pattern_syntax(&self, env: &Scope, expr: &Expr) -> bool {
        let literal_like = |e: &Expr| self.pattern_operand(env, e) || implicit_letter(env, e);
        match &expr.kind {
            E::EncodedPattern(..) => true,
            E::Name(n) => unbound(env, n) && (n == "any" || is_class(n)),
            E::Call(..) => any_mode(env, expr).is_some(),
            E::Group(inner) => self.pattern_syntax(env, inner),
            E::Unary(op, inner) if op == "not" => {
                literal_like(inner) || self.pattern_syntax(env, inner)
            }
            E::Binary(op, a, b) => match op.as_str() {
                ".." | "before" | "after" => true,
                "and" | "or" => {
                    literal_like(a)
                        || literal_like(b)
                        || self.pattern_syntax(env, a)
                        || self.pattern_syntax(env, b)
                }
                "*" => literal_like(a) || self.pattern_syntax(env, a),
                "+" => {
                    self.pattern_syntax(env, a)
                        || self.pattern_syntax(env, b)
                        || self.pattern_value_type(env, a) == Some(Ty::Pattern)
                        || self.pattern_value_type(env, b) == Some(Ty::Pattern)
                        || implicit_letter(env, a)
                        || implicit_letter(env, b)
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn pattern_value_type(&self, env: &Scope, expr: &Expr) -> Option<Ty> {
        if let E::Call(callee, _) = &expr.kind
            && let E::Name(name) = &callee.kind
            && env.names.get(name) == Some(&NameSource::Function)
        {
            let definition = &self.functions[env.funcs[name]];
            let result = definition.syntax.result.as_ref()?;
            return self
                .resolve_type(result, &definition.scope, expr.pos, false)
                .ok();
        }
        if let E::Call(callee, _) = &expr.kind
            && let Some(path) = super::expr::access_path(callee)
            && super::expr::namespace_root(env, &path[0])
            && signature(&super::expr::expand_path(env, &path)) == Some(PAT_REGEX)
        {
            return Some(Ty::Pattern);
        }
        self.obvious_type(env, expr)
    }

    fn pattern_operand(&self, env: &Scope, expr: &Expr) -> bool {
        match &expr.kind {
            E::Text(_) | E::Char(_) => true,
            E::Group(inner) => self.pattern_operand(env, inner),
            E::Binary(op, a, b) if op == "+" => {
                self.pattern_operand(env, a) && self.pattern_operand(env, b)
            }
            E::Name(name) if env.default_args.contains_key(name) => {
                matches!(
                    env.default_args[name].ty,
                    Ty::Pattern | Ty::Scalar(STR | CHAR)
                )
            }
            _ => matches!(
                self.pattern_value_type(env, expr),
                Some(Ty::Pattern | Ty::Scalar(STR | CHAR))
            ),
        }
    }

    fn character_atom(&mut self, l: &mut Lower, env: &mut Scope, expr: &Expr) -> Result<Value> {
        let spelling = match &expr.kind {
            E::Name(name) if unbound(env, name) && bare_scalar(name) => Some(name),
            E::Number(n) if n.len() == 1 && n.as_bytes()[0].is_ascii_digit() => Some(n),
            E::Group(inner) => return self.character_atom(l, env, inner),
            _ => None,
        };
        if let Some(spelling) = spelling {
            return self.literal(l, env, STR_T, spelling, expr.pos);
        }
        let value = self.expression(l, env, expr, None)?;
        if matches!(value.ty, Ty::Scalar(STR | CHAR)) {
            Ok(value)
        } else {
            Err(Error::new(
                expr.pos,
                "a character range requires single-character endpoints",
            ))
        }
    }

    fn pattern_count(&mut self, l: &mut Lower, env: &mut Scope, expr: &Expr) -> Result<Arg> {
        let value = self.expression(l, env, expr, Some(&Ty::Scalar(U64)))?;
        if value.ty.code() == INTEGER {
            Ok(l.value(
                PAT_COUNT,
                [value.arg, 0.into(), 0.into()],
                "",
                Ty::Scalar(U128),
            )
            .arg)
        } else if value.ty.integer() {
            Ok(value.arg)
        } else {
            Err(Error::new(
                expr.pos,
                "pattern count or byte index must be an integer",
            ))
        }
    }

    pub(super) fn pattern(&mut self, l: &mut Lower, env: &mut Scope, expr: &Expr) -> Result<Value> {
        self.pattern_value(l, env, expr, false)
    }

    fn pattern_value(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        expr: &Expr,
        allow_literal: bool,
    ) -> Result<Value> {
        let none = 0.into();
        let node = |l: &mut Lower, op, args, text: &str| l.value(op, args, text, Ty::Pattern);
        if let Some(mode) = any_mode(env, expr) {
            return Ok(node(l, PAT_ANY, [none; 3], mode?));
        }
        match &expr.kind {
            E::Group(inner) => return self.pattern_value(l, env, inner, allow_literal),
            E::Name(n) if unbound(env, n) && is_class(n) => {
                return Ok(node(l, PAT_CLASS, [none; 3], n));
            }
            E::Binary(op, ..) if composition(op) => {
                let mut operands = Vec::new();
                let mut operators = Vec::new();
                flatten(expr, &mut operands, &mut operators);
                let mut values = operands
                    .into_iter()
                    .map(|expr| self.pattern_value(l, env, expr, true))
                    .collect::<Result<Vec<_>>>()?;
                let mut previous = values.pop().unwrap();
                for (op, left) in operators.into_iter().zip(values).rev() {
                    previous = node(l, PAT_COMBINE, [left.arg, previous.arg, none], op);
                }
                return Ok(previous);
            }
            E::Binary(op, a, b) if op == ".." => {
                let a = self.character_atom(l, env, a)?;
                let b = self.character_atom(l, env, b)?;
                return Ok(node(l, PAT_RANGE, [a.arg, b.arg, none], ""));
            }
            E::Binary(op, a, b) if op == "*" => {
                let a = self.pattern_value(l, env, a, true)?;
                let (low, high, mode) = if let Some(mode) = any_mode(env, b) {
                    (none, none, mode?)
                } else if let E::Group(body) = &b.kind
                    && let E::Binary(range, lo, hi) = &body.kind
                    && range == ".."
                {
                    (
                        self.pattern_count(l, env, lo)?,
                        self.pattern_count(l, env, hi)?,
                        "bounded",
                    )
                } else {
                    (self.pattern_count(l, env, b)?, none, "fixed")
                };
                return Ok(node(l, PAT_REPEAT, [a.arg, low, high], mode));
            }
            E::Unary(op, child) if op == "not" => {
                let child = self.pattern_value(l, env, child, true)?;
                return Ok(node(l, PAT_NOT, [child.arg, none, none], ""));
            }
            E::EncodedPattern(raw, domain, index) => {
                let max_digits = if domain == "unicode" { 6 } else { 2 };
                let digits = match &raw.kind {
                    E::Number(n) => n.strip_prefix("0x").or_else(|| n.strip_prefix("0X")),
                    _ => None,
                }
                .filter(|digits| {
                    !digits.is_empty()
                        && digits.len() <= max_digits
                        && digits.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .ok_or_else(|| {
                    Error::new(
                        raw.pos,
                        if domain == "unicode" {
                            "Unicode patterns require a hexadecimal value of up to six digits"
                        } else {
                            "encoded byte patterns require a hexadecimal byte"
                        },
                    )
                })?;
                if domain == "unicode" && index.is_some() {
                    return Err(Error::new(
                        expr.pos,
                        "Unicode code points do not have byte positions",
                    ));
                }
                if domain != "unicode"
                    && gix_encoding::Encoding::for_label(domain.as_bytes()).is_none()
                {
                    return Err(Error::new(expr.pos, format!("unknown encoding {domain}")));
                }
                let index = index
                    .as_ref()
                    .map(|i| self.pattern_count(l, env, i))
                    .transpose()?
                    .unwrap_or(none);
                if domain == "unicode" {
                    return Ok(node(l, PAT_UNICODE, [none; 3], digits));
                }
                let op = if matches!(
                    domain.as_str(),
                    "utf-8" | "utf8" | "utf-16le" | "utf-16be" | "utf-32le" | "utf-32be"
                ) {
                    PAT_UTF
                } else {
                    PAT_ENCODED
                };
                return Ok(node(
                    l,
                    op,
                    [index, none, none],
                    &format!("{domain}:{digits}"),
                ));
            }
            _ => {}
        }
        let value = match &expr.kind {
            E::Number(_) | E::Name(_)
                if matches!(&expr.kind,
                    E::Number(n) if n.len() == 1 && n.as_bytes()[0].is_ascii_digit()
                ) || matches!(&expr.kind, E::Name(n) if unbound(env, n) && bare_scalar(n)) =>
            {
                self.character_atom(l, env, expr)?
            }
            _ => self.expression(l, env, expr, None)?,
        };
        match value.ty {
            Ty::Pattern => Ok(value),
            Ty::Scalar(STR | CHAR) if allow_literal => Ok(value),
            Ty::Scalar(STR | CHAR) => Ok(node(l, PAT_LITERAL, [value.arg, none, none], "")),
            _ => Err(Error::new(
                expr.pos,
                format!(
                    "expected a Pattern, str or char, got {}",
                    value.ty.describe()
                ),
            )),
        }
    }

    pub(super) fn text_call(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        op: u32,
        short: bool,
        args: &[Expr],
        pos: Pos,
    ) -> Result<Value> {
        let (name, params, defaults, result): (_, &[_], &[_], _) = match op {
            TEXT_CONTAINS => ("contains", &["source", "pattern"], &[], BOOL_T),
            TEXT_STARTS => ("starts_with", &["source", "pattern"], &[], BOOL_T),
            TEXT_ENDS => ("ends_with", &["source", "pattern"], &[], BOOL_T),
            TEXT_FIND => (
                "find",
                &["source", "pattern", "all", "reverse"],
                &[true, false],
                strings(),
            ),
            TEXT_SPLIT => ("split", &["source", "pattern", "all"], &[true], strings()),
            TEXT_REPLACE => (
                "replace",
                &["source", "pattern", "replacement", "all"],
                &[true],
                STR_T,
            ),
            TEXT_REMOVE => ("remove", &["source", "pattern", "all"], &[true], STR_T),
            TEXT_REMOVE_PREFIX => ("remove_prefix", &["source", "pattern"], &[], STR_T),
            TEXT_REMOVE_SUFFIX => ("remove_suffix", &["source", "pattern"], &[], STR_T),
            TEXT_JOIN => ("join", &["parts", "separator"], &[], STR_T),
            PAT_REGEX => ("regex", &["pattern"], &[], Ty::Pattern),
            _ => unreachable!(),
        };
        let mut values = [None, None, None, None];
        let mut operation = op;
        let mut literal_pattern = false;
        for (index, expr) in bind_arguments(name, params, args)? {
            let expected = match (op, index) {
                (TEXT_JOIN, 0) => strings(),
                (TEXT_JOIN, _) | (_, 0) | (TEXT_REPLACE, 2) => STR_T,
                (_, 1) => Ty::Pattern,
                _ => BOOL_T,
            };
            let mut value = if expected == Ty::Pattern {
                self.pattern_value(l, env, expr, true)?
            } else if op == TEXT_JOIN && index == 0 && short {
                let mut inner = expr;
                while let E::Group(grouped) = &inner.kind {
                    inner = grouped;
                }
                let hint = matches!(&inner.kind, E::Array(_) | E::Multi(_)).then_some(&expected);
                self.expression(l, env, expr, hint)?
            } else {
                self.expression(l, env, expr, Some(&expected))?
            };
            if expected == Ty::Pattern {
                literal_pattern = matches!(value.ty, Ty::Scalar(STR | CHAR));
            }
            if op == TEXT_JOIN && index == 0 && short && value.ty == STR_T {
                // The existing unqualified join(str, str) joins filesystem paths.
                operation = PATH_JOIN;
            } else if expected != Ty::Pattern {
                value = self.convert(l, env, value, &expected, expr.pos, false)?;
            }
            values[index] = Some(value.arg);
        }
        let required = params.len() - defaults.len();
        for (index, name) in params.iter().enumerate() {
            if values[index].is_some() {
                continue;
            }
            if index < required {
                return Err(Error::new(
                    pos,
                    format!("missing required parameter {name}"),
                ));
            }
            let word = if defaults[index - required] {
                "true"
            } else {
                "false"
            };
            values[index] = Some(self.literal(l, env, BOOL_T, word, pos)?.arg);
        }
        let [a, b, c, d] = values.map(|value| value.unwrap_or(0.into()));
        let c = match op {
            TEXT_FIND => l.value(TEXT_OPTIONS, [0.into(), c, d], "", ANY_T).arg,
            TEXT_REPLACE => l.value(TEXT_OPTIONS, [c, d, 0.into()], "", ANY_T).arg,
            _ => c,
        };
        if literal_pattern {
            operation = TEXT_LITERAL_CONTAINS + (op - TEXT_CONTAINS);
        }
        Ok(l.value(operation, [a, b, c], "", result))
    }
}
