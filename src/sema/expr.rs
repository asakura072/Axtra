use super::stdlib::Constant;
use super::*;

fn ungroup(mut expr: &Expr) -> &Expr {
    while let E::Group(inner) = &expr.kind {
        expr = inner;
    }
    expr
}
use crate::ast::ExprKind as E;
use crate::{parser, syntax};

enum Piece {
    Text(String),
    Field(Expr, String),
    Input,
}

enum TargetConstant {
    Text(String),
    Bool(bool),
}

fn standard_constant(env: &Scope, expr: &Expr) -> Option<Constant> {
    let root = member_root(expr)?;
    if !namespace_root(env, root) {
        return None;
    }
    if let E::Name(name) = &expr.kind {
        let path = if env.names.get(root) == Some(&NameSource::Import) {
            env.imports.get(name)?.as_slice()
        } else {
            std::slice::from_ref(name)
        };
        return stdlib::constant(path);
    }
    stdlib::constant(&expand_path(env, &access_path(expr)?))
}

impl Compiler {
    pub(super) fn target_test(&self, env: &Scope, expr: &Expr) -> Option<bool> {
        match self.target_constant(env, expr)? {
            (TargetConstant::Bool(result), true) => Some(result),
            _ => None,
        }
    }

    // Fold only conditions that actually read target metadata. Ordinary
    // constant conditions keep their usual semantic checking.
    fn target_constant(&self, env: &Scope, expr: &Expr) -> Option<(TargetConstant, bool)> {
        use TargetConstant::{Bool, Text};
        if let Some(Constant::Target(field)) = standard_constant(env, expr) {
            return Some((Text(self.target.value(field).into()), true));
        }
        match &expr.kind {
            E::Bool(value) => Some((Bool(*value), false)),
            E::Text(text) if !text.template_only => Some((Text(text.text.clone()), false)),
            E::Group(inner) => self.target_constant(env, inner),
            E::Call(callee, args) => self.feature_value(env, callee, args)?.ok().map(|value| (Bool(value), true)),
            E::Unary(op, inner) if op == "not" => {
                let (Bool(value), target) = self.target_constant(env, inner)? else { return None };
                Some((Bool(!value), target))
            }
            E::Binary(op, left, right) => {
                let (left, a) = self.target_constant(env, left)?;
                if matches!((op.as_str(), &left), ("and", Bool(false)) | ("or", Bool(true))) {
                    return Some((left, a));
                }
                let (right, b) = self.target_constant(env, right)?;
                let result = match (op.as_str(), left, right) {
                    ("and", Bool(left), Bool(right)) => left && right,
                    ("or", Bool(left), Bool(right)) => left || right,
                    ("xor", Bool(left), Bool(right)) => left ^ right,
                    (op @ ("==" | "!="), Text(left), Text(right)) => (left == right) == (op == "=="),
                    (op @ ("==" | "!="), Bool(left), Bool(right)) => (left == right) == (op == "=="),
                    _ => return None,
                };
                Some((Bool(result), a || b))
            }
            _ => None,
        }
    }

    pub(super) fn manifest_condition(&self, expr: &Expr) -> Result<bool> {
        match self.target_constant(&Scope::default(), expr) {
            Some((TargetConstant::Bool(value), _)) => Ok(value),
            _ => Err(Error::new(expr.pos, "expected a compile-time Boolean expression using os, arch, compiler, or feature(\"name\")")),
        }
    }

    fn feature_value(&self, env: &Scope, callee: &Expr, args: &[Expr]) -> Option<Result<bool>> {
        let features = if let [root, dependency, ..] = env.module.as_slice()
            && root == modules::DEPS
        {
            self.dependency_features.get(dependency)?
        } else {
            self.project_features.as_ref()?
        };
        let root = member_root(callee)?;
        if !namespace_root(env, root) || !stdlib::is_feature(&expand_path(env, &access_path(callee)?)) {
            return None;
        }
        Some(match args {
            [Expr { kind: E::Text(text), .. }] if !text.template_only => Ok(features.contains(&text.text)),
            _ => Err(Error::new(callee.pos, "feature expects one string literal")),
        })
    }

    pub(super) fn expression(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        e: &Expr,
        expected: Option<&Ty>,
    ) -> Result<Value> {
        let pos = e.pos;
        if expected == Some(&Ty::Pattern) || self.pattern_syntax(env, e) {
            return self.pattern(l, env, e);
        }
        if let Some(constant) = standard_constant(env, e) {
            return match constant {
                Constant::Target(field) => self.literal(l, env, STR_T, self.target.value(field), pos),
                Constant::Real(real) => Ok(l.value(
                    REAL_LITERAL,
                    [u64::from(R64).into(), real.to_bits().into(), 0.into()],
                    "",
                    Ty::Scalar(R64),
                )),
            };
        }

        match &e.kind {
            E::Number(raw) => {
                // A trailing type suffix pins the literal's type everywhere:
                // `1000u16`, `3.14r32`, `0xFFu8`.
                let (body, suffix) = match number_suffix(raw) {
                    Some((body, ty)) => (body, Some(ty)),
                    None => (raw.as_str(), None),
                };
                let real = validate_number(body, pos)?;
                let ty = match suffix {
                    Some(suffix) => {
                        if !bounded_decimal(suffix.code()) && real != matches!(suffix.code(), R32..=R128) {
                            return Err(Error::new(
                                pos,
                                format!("literal {raw} does not match its type suffix"),
                            ));
                        }
                        suffix
                    }
                    None => expected
                        .filter(|t| t.numeric() && (!real || !t.integer()))
                        .cloned()
                        .unwrap_or_else(|| {
                            Ty::Scalar(if real {
                                R64
                            } else {
                                integer_literal_type(body).unwrap_or(I32)
                            })
                        }),
                };
                self.literal(l, env, ty, body, pos)
            }
            E::Text(text) if text.template_only => Err(Error::new(
                pos,
                "nested quotes are only allowed in a format template",
            )),
            E::Text(text) => self.literal(l, env, STR_T, &text.text, pos),
            E::Char(c) => self.literal(l, env, Ty::Scalar(CHAR), &c.to_string(), pos),
            E::Bool(b) => self.literal(l, env, BOOL_T, if *b { "true" } else { "false" }, pos),
            E::Null => Ok(Value::null()),
            E::Group(e) => self.expression(l, env, e, expected),
            E::LayoutType(..) => Err(Error::new(pos, "a type is not a runtime value")),
            E::Range(_) => Err(Error::new(pos, "a range is only valid here as an argument to randint or randreal")),
            E::NamedArgument(name, _) => Err(Error::new(pos, format!("no named parameter {name} here"))),
            E::EncodedPattern(..) => unreachable!("recognized as pattern syntax"),
            E::Name(name) => {
                if let Some(value) = env.default_args.get(name) {
                    return Ok(value.clone());
                }
                if let Some((a, outer)) = env.macro_args.get(name).cloned() {
                    return self.expression(l, &mut (*outer).clone(), &a, expected);
                }
                if env.names.get(name) == Some(&NameSource::Import) {
                    return self.enum_value(l, env, std::slice::from_ref(name), pos);
                }
                let Some(var) = env
                    .vars
                    .get(name)
                    .filter(|_| env.names.get(name) == Some(&NameSource::Value))
                else {
                    return if syntax::radix_literal(name).is_some() {
                        self.expression(
                            l,
                            env,
                            &Expr {
                                pos,
                                kind: E::Number(name.clone()),
                            },
                            expected,
                        )
                    } else {
                        Err(Error::new(pos, format!("unknown variable {name}")))
                    };
                };
                self.read_variable(l, name, var, pos)
            }

            E::Cast(e, t) => {
                let dest = self.resolve_type(t, env, pos, false)?;
                let val = self.expression(l, env, e, None)?;
                if (matches!(val.ty, Ty::Pointer(_)) || matches!(dest, Ty::Pointer(_)))
                    && !matches!(val.ty, Ty::System(_)) && !matches!(dest, Ty::System(_))
                    && val.ty != NULL_T
                    && val.ty != dest
                {
                    return self.pointer_cast(l, env, val, dest, pos);
                }
                if dest == Ty::Scalar(INTEGER)
                    && let Arg::Slot(value) = val.arg
                    && let Some(Instr::Op { op: INTEGER_POW, target, ty, args, .. }) =
                        l.function.blocks[l.current].instructions.last_mut()
                    && *target == value
                {
                    // The runtime computes the exact power before truncating it.
                    *ty = INTEGER;
                    args[2] = u64::from(INTEGER).into();
                    return Ok(Value::new(value, dest));
                }
                self.convert(l, env, val, &dest, pos, true)
            }
            E::Unary(op, a) if op == "&" => self.address_of(l, env, a),
            E::Unary(op, a) if op == "*" => {
                let pointer = self.expression(l, env, a, None)?;
                let ty = self.pointee(env, &pointer.ty, pos)?.clone();
                self.pointer_load(l, pointer, ty, pos)
            }
            E::Unary(op, a) => {
                if op == "-" && let E::Number(raw) = &a.kind {
                    let (body, ty) = number_suffix(raw).map_or((raw.as_str(), expected.cloned()),
                        |(body, ty)| (body, Some(ty)));
                    if let Some(ty) = ty
                        && (ty.code() == DECIMAL || bounded_decimal(ty.code()) || integer_width(ty.code()).is_some() && !validate_number(body, a.pos)?)
                    {
                        validate_number(body, a.pos)?;
                        return self.literal(l, env, ty, &format!("-{body}"), pos);
                    }
                }
                let value = self.expression(l, env, a, expected)?;
                if let Ty::Record(n, ..) = &value.ty
                    && let Some(&method) = self.methods.get(&(n.clone(), op.clone()))
                {
                    return self.user_call(l, env, method, Some(value), &[], pos);
                }
                let ty = value.ty.clone();
                if ty.code() == MATH_EXPR && matches!(op.as_str(), "+" | "-") {
                    if op == "+" {
                        return Ok(value);
                    }
                    let zero = self.literal(l, env, INT_T, "0", pos)?;
                    return self.symbolic_binary(l, "-", zero, value, pos);
                }
                if op == "not" {
                    self.boolean(&value, pos)?;
                } else if !(ty.numeric() && (op != "~" || ty.integer()) || ty == NULL_T) {
                    return Err(Error::new(
                        pos,
                        format!("{op} does not accept {}", ty.describe()),
                    ));
                }
                let ctx = self.context(&ty, env);
                let operation = if fixed_integer(ty.code()) {
                    match op.as_str() {
                        "+" => return Ok(value),
                        "-" => FIXED_NEG,
                        "~" => FIXED_NOT,
                        _ => UNARY,
                    }
                } else if bounded_decimal(ty.code()) {
                    if op == "+" {
                        return Ok(value);
                    }
                    BOUNDED_DECIMAL_NEG
                } else if native_real(ty.code()) {
                    match op.as_str() {
                        "+" => return Ok(value),
                        "-" => REAL_NEG,
                        _ => UNARY,
                    }
                } else if ty.code() == INTEGER {
                    match op.as_str() {
                        "+" => return Ok(value),
                        "-" => INTEGER_NEG,
                        "~" => INTEGER_NOT,
                        _ => UNARY,
                    }
                } else if op == "not" {
                    LOGIC
                } else {
                    UNARY
                };
                let mode = if l.wrapping && op == "-" && integer_width(ty.code()).is_some() { WRAP } else { 0 };
                Ok(l.value(operation, [value.arg, ctx.into(), mode.into()], op, ty))
            }
            E::Binary(op, a, b) => self.binary_expr(l, env, op, a, b, expected),
            E::Array(elems) => self.array(l, env, elems, expected, pos),
            E::Multi(_) => Err(Error::new(pos, "multiple values require a multi-value binding, assignment or return")),
            E::Comprehension(comprehension) => {
                self.comprehension(l, env, comprehension, expected, pos)
            }
            E::Object(fields) => self.record(l, env, fields, expected, pos),
            E::Field(value, field) => {
                if let E::Name(root) = &value.kind
                    && !env.names.contains_key(root)
                    && !env.macro_args.contains_key(root)
                    && !self.enums.contains_key(&self.type_key(env, root))
                    && !self.records.contains_key(&self.type_key(env, root))
                    && !matches!(root.as_str(), "std" | "math" | "fio" | "env" | "cli")
                    && let Some(raw) = dotted_radix(e)
                {
                    // An unbound letter-leading fraction can retain its legacy radix spelling.
                    return self.expression(
                        l,
                        env,
                        &Expr {
                            pos,
                            kind: E::Number(raw),
                        },
                        expected,
                    );
                }
                if let Some(root) = member_root(e)
                    && namespace_root(env, root)
                    && (env.names.get(root) == Some(&NameSource::Import)
                        || self.enums.contains_key(&self.type_key(env, root)))
                    && let Some(path) = access_path(e)
                {
                    let expanded = expand_path(env, &path);
                    if !expanded.first().is_some_and(|root| matches!(root.as_str(), modules::LOCAL | modules::DEPS))
                        || self.module_item(&expanded).is_some()
                        || !self.module_value_prefix(&expanded)
                    {
                        return self.enum_value(l, env, &path, pos);
                    }
                }
                if matches!(field.as_str(), "default" | "provided")
                    && let E::Field(parent, member) = &value.kind
                {
                    let parent = self.expression(l, env, parent, None)?;
                    if matches!(parent.ty, Ty::CliArgs(_)) {
                        return self.cli_field(
                            l,
                            parent,
                            member,
                            if field == "default" { 1 } else { 2 },
                            pos,
                        );
                    }
                    let value = self.member_value(l, parent, member, pos)?;
                    return self.member_value(l, value, field, pos);
                }
                let value = self.expression(l, env, value, None)?;
                self.member_value(l, value, field, pos)
            }
            E::Index(a, b) => {
                let a = self.expression(l, env, a, None)?;
                if matches!(a.ty, Ty::Pointer(_)) {
                    let offset = self.pointer_index(l, env, a, b, pos)?;
                    let Ty::Pointer(inner) = &offset.ty else {
                        unreachable!()
                    };
                    let ty = inner.as_ref().clone();
                    return self.pointer_load(l, offset, ty, pos);
                }
                let Ty::Array(t, bound) = &a.ty else {
                    return Err(Error::new(pos, "indexing requires an array"));
                };
                check_static_bound(b, *bound)?;
                let index = self.index_expr(l, env, b)?;
                let op = if fixed_integer(index.ty.code()) {
                    INDEX_FIXED
                } else {
                    INDEX
                };
                Ok(l.value(op, [a.arg, index.arg, 0.into()], "", *t.clone()))
            }
            E::Slice(a, from, to) => {
                let a = self.expression(l, env, a, None)?;
                let Ty::Array(t, bound) = &a.ty else {
                    return Err(Error::new(pos, "slicing requires an array"));
                };
                check_static_bound(from, *bound)?;
                check_static_bound(to, *bound)?;
                let from = self.index_expr(l, env, from)?;
                let to = self.index_expr(l, env, to)?;
                let op = if fixed_integer(from.ty.code()) && fixed_integer(to.ty.code()) {
                    SLICE_FIXED
                } else {
                    SLICE
                };
                Ok(l.value(
                    op,
                    [a.arg, from.arg, to.arg],
                    "",
                    Ty::Array(t.clone(), None),
                ))
            }
            E::Call(callee, args) => {
                let result = self.call_expr(l, env, callee, args, expected)?;
                if matches!(result.ty, Ty::Multi(_)) {
                    return Err(Error::new(pos, "multiple return values must be received together"));
                }
                Ok(result)
            }
        }
    }

    pub(super) fn boolean(&self, value: &Value, pos: Pos) -> Result<()> {
        if value.ty == BOOL_T {
            Ok(())
        } else {
            Err(Error::new(
                pos,
                format!("expected bool, found {}", value.ty.describe()),
            ))
        }
    }

    pub(super) fn index_expr(&mut self, l: &mut Lower, env: &mut Scope, e: &Expr) -> Result<Value> {
        let index = self.expression(l, env, e, None)?;
        if index.ty.integer() {
            Ok(index)
        } else {
            Err(Error::new(e.pos, "array index must be an integer"))
        }
    }

    pub(super) fn convert(
        &self,
        l: &mut Lower,
        env: &Scope,
        val: Value,
        to: &Ty,
        pos: Pos,
        explicit: bool,
    ) -> Result<Value> {
        if val.ty == Ty::Void {
            return Err(Error::new(pos, "a procedure has no value"));
        }
        if val.ty == NULL_T && matches!(to, Ty::Pointer(_)) {
            return Ok(Value::new(0, to.clone()));
        }
        if val.ty.nominal() == to.nominal() || *to == ANY_T {
            return Ok(val);
        }
        if matches!(val.ty, Ty::System(_)) || matches!(to, Ty::System(_)) {
            return self.system_convert(l, env, val, to, pos, explicit);
        }
        if let (Ty::Record(a, params, _), Ty::Record(b, expected, _)) = (&val.ty, to)
            && a == b
            && expected.is_empty()
            && !params.is_empty()
        {
            return Ok(val);
        }
        if let (Ty::Array(a, bound), Ty::Array(b, expected)) = (&val.ty, to)
            && (a.nominal() == b.nominal() || **b == ANY_T)
            && (expected.is_none() || bound == expected)
        {
            let ty = Ty::Array(if **b == ANY_T { b.clone() } else { a.clone() }, *expected);
            return Ok(if bound != expected {
                let mut converted = l.value(
                    SIZE,
                    [val.arg, u64::MAX.into(), u64::from(val.fresh).into()],
                    "",
                    ty,
                );
                converted.fresh = val.fresh;
                converted
            } else {
                Value { ty, ..val }
            });
        }
        if val.ty == NULL_T && explicit {
            return Ok(Value::new(0, to.clone()));
        }
        let a = val.ty.code();
        let b = to.code();
        if a == MATH_EXPR && explicit && (numeric(b) || b == STR) {
            if b == STR && val.expression_form != ExpressionForm::General {
                return Ok(l.value(SYMBOL_EVALUATED_TEXT, [val.arg, 0.into(), 0.into()], "", STR_T));
            }
            let context = self.context(to, env);
            let op = if val.is_polynomial() { SYMBOL_POLYNOMIAL_CAST } else { SYMBOL_CAST };
            return Ok(l.value(op, [val.arg, context.into(), 0.into()], "", to.clone()));
        }
        if bounded_decimal(a) || bounded_decimal(b) {
            if bounded_decimal(b) && (bounded_decimal(a) || integer_width(a).is_some() || explicit && matches!(a, STR | ANY))
                || bounded_decimal(a) && explicit && (numeric(b) || b == STR)
            {
                let context = self.context(to, env);
                return Ok(l.value(BOUNDED_DECIMAL_CAST, [val.arg, context.into(), 0.into()], "", to.clone()));
            }
            return Err(Error::new(pos, format!("cannot convert {} to {}", val.ty.describe(), to.describe())));
        }
        if matches!(to, Ty::Scalar(_))
            && (val.ty.numeric() && to.numeric()
                || explicit
                    && (a == ANY
                        || b == STR
                            && (val.ty.numeric()
                                || a == BOOL
                                || a == CHAR
                                || matches!(val.ty, Ty::Enum(_)))
                        || a == STR && (to.numeric() || b == CHAR || b == BOOL)
                        || (val.ty.numeric() || matches!(a, BOOL | CHAR))
                            && (to.numeric() || matches!(b, BOOL | CHAR))))
        {
            let ctx = self.context(to, env);
            let op = if fixed_integer(a) && fixed_integer(b) {
                CAST_FIXED
            } else if fixed_integer(a) && native_real(b) {
                CAST_FIXED_REAL
            } else if native_real(a) && native_real(b) {
                CAST_REAL
            } else {
                CAST
            };
            return Ok(l.value(op, [val.arg, ctx.into(), 0.into()], "", to.clone()));
        }
        Err(Error::new(
            pos,
            format!("cannot convert {} to {}", val.ty.describe(), to.describe()),
        ))
    }

    fn binary_expr(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        op: &str,
        a: &Expr,
        b: &Expr,
        expected: Option<&Ty>,
    ) -> Result<Value> {
        let comparing = matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=");
        let hint = expected.filter(|t| {
            t.numeric()
                && matches!(
                    op,
                    "+" | "-" | "*" | "/" | "%" | "**" | "&" | "|" | "^" | "<<" | ">>"
                )
        });
        let left_hint = if op == "/" {
            hint.filter(|ty| integer_width(ty.code()).is_some() || real_literal_syntax(a))
        } else {
            hint
        };
        let real_power = op == "**" && hint.is_some_and(|ty| matches!(ty.code(), R32..=R128));
        let left = if left_hint.is_none() && literal_syntax(a) {
            let probed = self.obvious_type(env, b);
            let hint = binary_operand_hint(a, probed.as_ref().filter(|t| t.numeric()), comparing);
            self.expression(l, env, a, hint.as_ref())?
        } else {
            let hint = binary_operand_hint(
                a,
                if real_power && !literal_syntax(a) {
                    None
                } else {
                    left_hint
                },
                comparing,
            );
            self.expression(l, env, a, hint.as_ref())?
        };
        if let Ty::Record(name, ..) = &left.ty
            && let Some(&method) = self.methods.get(&(name.clone(), op.to_owned()))
        {
            return self.user_call(l, env, method, Some(left), std::slice::from_ref(b), a.pos);
        }
        if matches!(op, "and" | "or") {
            self.boolean(&left, a.pos)?;
            let rhs = l.block();
            let stop = l.block();
            let done = l.block();
            let result = l.temp();
            if op == "and" {
                l.fork(left.arg, rhs, stop);
            } else {
                l.fork(left.arg, stop, rhs);
            }
            l.start(stop);
            l.set(result, left.arg);
            l.jump(done);
            l.start(rhs);
            let previous = env.clone();
            let right = self.expression(l, env, b, None)?;
            self.boolean(&right, b.pos)?;
            l.set(result, right.arg);
            l.jump(done);
            l.start(done);
            let next = env.clone();
            merge_scope(env, &[previous, next]);
            return Ok(Value::new(result, BOOL_T));
        }
        let right_hint = if bounded_decimal(left.ty.code()) && op == "**" {
            None
        } else if real_power || op == "/" && hint.is_some_and(|ty| !ty.integer()) && real_literal_syntax(b) {
            hint
        } else if left.ty.high() && op == "**" {
            Some(&Ty::Scalar(INTEGER))
        } else if left.ty == NULL_T {
            hint
        } else {
            Some(&left.ty)
        };
        let right_hint = binary_operand_hint(b, right_hint, comparing);
        let right = self.expression(l, env, b, right_hint.as_ref())?;
        self.binary(l, env, op, left, right, expected, a.pos)
    }

    pub(super) fn obvious_type(&self, env: &Scope, e: &Expr) -> Option<Ty> {
        if let Some(constant) = standard_constant(env, e) {
            return Some(match constant {
                Constant::Target(_) => STR_T,
                Constant::Real(_) => Ty::Scalar(R64),
            });
        }
        match &e.kind {
            E::Name(n) => env.default_args.get(n).map(|v| v.ty.clone())
                .or_else(|| env.vars.get(n).map(|v| v.ty.clone())),
            E::Group(i) => self.obvious_type(env, i),
            E::Cast(_, t) => self.resolve_type(t, env, e.pos, false).ok(),
            E::Field(a, name) => self
                .field(&self.obvious_type(env, a)?, name, e.pos, false)
                .ok(),
            E::Index(a, _) | E::Unary(_, a) => match self.obvious_type(env, a)? {
                Ty::Array(inner, _) if matches!(e.kind, E::Index(..)) => Some(*inner),
                Ty::Pointer(inner)
                    if matches!(&e.kind, E::Index(..))
                        || matches!(&e.kind, E::Unary(op, _) if op == "*") =>
                {
                    Some(*inner)
                }
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn binary(
        &self,
        l: &mut Lower,
        env: &Scope,
        op: &str,
        mut a: Value,
        mut b: Value,
        expected: Option<&Ty>,
        pos: Pos,
    ) -> Result<Value> {
        if matches!(a.ty, Ty::Pointer(_)) || matches!(b.ty, Ty::Pointer(_)) {
            return self.pointer_binary(l, env, op, a, b, pos);
        }
        if op == "**"
            && let Some(want) = expected.filter(|t| matches!(t.code(), R32..=R128))
            && a.ty.numeric()
            && b.ty.numeric()
            && !a.ty.high()
            && !b.ty.high()
        {
            a = self.convert(l, env, a, want, pos, false)?;
            b = self.convert(l, env, b, want, pos, false)?;
        }
        let t = if a.ty == NULL_T { &b.ty } else { &a.ty };
        let cmp = matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=");
        let equality = matches!(op, "==" | "!=");
        if equality && (a.ty == NULL_T || b.ty == NULL_T) {
            let parsed = matches!(t, Ty::CliArgs(_));
            return Ok(l.value(
                CHECK_NULL,
                [a.arg, b.arg, u64::from(parsed).into()],
                format!("null{op}"),
                BOOL_T,
            ));
        }
        if a.ty.code() == MATH_EXPR || b.ty.code() == MATH_EXPR {
            return self.symbolic_binary(l, op, a, b, pos);
        }
        if equality && a.ty == b.ty && let Ty::System(kind) = a.ty {
            let (operation, flag) = if matches!(kind.representation(self), Ty::Pointer(_)) {
                (PTR_COMPARE, u64::from(op == "!="))
            } else {
                (COMPARE_FIXED, 0)
            };
            return Ok(l.value(operation, [a.arg, b.arg, flag.into()], op, BOOL_T));
        }
        if matches!(op, "and" | "or" | "xor") {
            self.boolean(&a, pos)?;
            self.boolean(&b, pos)?;
            return Ok(l.value(LOGIC, [a.arg, b.arg, 0.into()], op, BOOL_T));
        }
        if op == "+"
            && (a.ty == STR_T || b.ty == STR_T)
            && [a.ty.code(), b.ty.code()]
                .into_iter()
                .all(|code| matches!(code, STR | CHAR | NULL))
        {
            return Ok(l.value(CONCAT, [a.arg, b.arg, 0.into()], "", STR_T));
        }
        if matches!(t, Ty::Enum(_)) && !equality {
            return Err(Error::new(pos, "enum values can only use == or !="));
        }
        if bounded_decimal(a.ty.code()) || bounded_decimal(b.ty.code()) {
            return self.bounded_decimal_binary(l, env, op, a, b, pos);
        }
        let common = a.ty.nominal() == b.ty.nominal() || a.ty == NULL_T || b.ty == NULL_T;
        let high = a.ty.high() && b.ty.high();
        if !common && !high {
            if a.ty.numeric() && b.ty.numeric() {
                return self.mixed_numeric(l, env, op, a, b, pos);
            }
            return Err(Error::new(
                pos,
                format!(
                    "mixed types {} and {} require an explicit as conversion",
                    a.ty.describe(),
                    b.ty.describe()
                ),
            ));
        }
        if cmp {
            if !(t.numeric() || matches!(t, Ty::Scalar(STR | CHAR | BOOL | NULL) | Ty::Enum(_))) {
                return Err(Error::new(
                    pos,
                    format!("{op} is not defined for {}", t.describe()),
                ));
            }
            let compare = if fixed_integer(t.code()) {
                COMPARE_FIXED
            } else if native_real(t.code()) {
                COMPARE_REAL
            } else if t.code() == INTEGER && (b.ty.code() == INTEGER || b.ty == NULL_T) {
                COMPARE_INTEGER
            } else if matches!(t.code(), STR | CHAR | BOOL | NULL) {
                COMPARE_SCALAR
            } else {
                BINARY
            };
            return Ok(l.value(compare, [a.arg, b.arg, 0.into()], op, BOOL_T));
        }
        if *t == NULL_T {
            return Ok(Value::null());
        }
        if !t.numeric() {
            return Err(Error::new(
                pos,
                format!("{op} is not defined for {}", t.describe()),
            ));
        }
        let mut ty = t.clone();
        let code_a = a.ty.code();
        let code_b = b.ty.code();
        if matches!(op, "&" | "|" | "^" | "<<" | ">>")
            && (!t.integer() || (!b.ty.integer() && b.ty != NULL_T))
        {
            return Err(Error::new(pos, "bitwise operations require integers"));
        }
        if high {
            let rank = code_a.max(code_b);
            let pow = op == "**";
            ty = Ty::Scalar(if pow && (rank == DECIMAL || code_b == FRACTION) {
                DECIMAL
            } else if rank == INTEGER && (op == "/" || pow) {
                FRACTION
            } else {
                rank
            });
        }
        let mut ctx = self.context(&ty, env);
        if l.wrapping && integer_width(ty.code()).is_some() {
            ctx |= WRAP;
        }
        let operation = if fixed_integer(ty.code()) {
            fixed_binary(op).unwrap_or(BINARY)
        } else if integer_width(ty.code()).is_some() {
            WIDTH_INTEGER_BINARY
        } else if native_real(ty.code()) {
            real_binary(op).unwrap_or(BINARY)
        } else if ty.code() == INTEGER {
            integer_binary(op).unwrap_or(BINARY)
        } else if op == "**" && code_a == INTEGER && code_b == INTEGER {
            INTEGER_POW
        } else {
            BINARY
        };
        Ok(l.value(operation, [a.arg, b.arg, ctx.into()], op, ty))
    }

    fn mixed_numeric(
        &self,
        l: &mut Lower,
        env: &Scope,
        op: &str,
        mut a: Value,
        mut b: Value,
        pos: Pos,
    ) -> Result<Value> {
        let left = a.ty.code();
        let right = b.ty.code();
        let both_fixed = integer_width(left).is_some() && integer_width(right).is_some();
        let both_native = fixed_integer(left) && fixed_integer(right);
        if matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=") {
            let opcode = if both_native { COMPARE_FIXED } else { BINARY };
            return Ok(l.value(opcode, [a.arg, b.arg, 0.into()], op, BOOL_T));
        }

        let shift = matches!(op, "<<" | ">>");
        if (shift || matches!(op, "&" | "|" | "^")) && !(a.ty.integer() && b.ty.integer()) {
            return Err(Error::new(pos, "bitwise operations require integers"));
        }
        let common = if shift {
            left
        } else if both_fixed {
            promote_fixed(left, right)
        } else if left == DECIMAL || right == DECIMAL {
            DECIMAL
        } else if let Some(real) = [left, right]
            .into_iter()
            .filter(|ty| matches!(*ty, R32..=R128))
            .max()
        {
            real
        } else if left == FRACTION || right == FRACTION || matches!(op, "/" | "**") {
            if op == "**" && right == FRACTION {
                DECIMAL
            } else {
                FRACTION
            }
        } else {
            INTEGER
        };
        let ty = Ty::Scalar(common);
        let opcode = if fixed_integer(ty.code()) && (!shift || both_native) {
            if !shift {
                a = self.convert(l, env, a, &ty, pos, false)?;
                b = self.convert(l, env, b, &ty, pos, false)?;
            }
            fixed_binary(op).unwrap_or(BINARY)
        } else if integer_width(ty.code()).is_some() {
            WIDTH_INTEGER_BINARY
        } else {
            BINARY
        };
        let mut ctx = self.context(&ty, env);
        if l.wrapping && integer_width(ty.code()).is_some() {
            ctx |= WRAP;
        }
        Ok(l.value(opcode, [a.arg, b.arg, ctx.into()], op, ty))
    }

    fn bounded_decimal_binary(
        &self, l: &mut Lower, env: &Scope, op: &str, a: Value, b: Value, pos: Pos,
    ) -> Result<Value> {
        let left = a.ty.code();
        let right = b.ty.code();
        if op == "**" {
            if bounded_decimal(left) && b.ty.integer() {
                return Ok(l.value(BOUNDED_DECIMAL_BINARY, [a.arg, b.arg, 0.into()], op, a.ty));
            }
            if !a.ty.numeric() || !b.ty.numeric() || b.ty.integer() {
                return Err(Error::new(pos, "fixed decimal powers require an integer or real exponent"));
            }
            let ty = Ty::Scalar(R64);
            let a = self.convert(l, env, a, &ty, pos, true)?;
            let b = self.convert(l, env, b, &ty, pos, true)?;
            let context = self.context(&ty, env);
            return Ok(l.value(REAL_POW, [a.arg, b.arg, context.into()], op, ty));
        }

        let width = |code| decimal_width(code).or_else(|| integer_width(code).map(|(width, _)| width));
        let width = match (width(left), width(right)) {
            (Some(left), Some(right)) => left.max(right),
            (Some(width), None) if b.ty == NULL_T => width,
            (None, Some(width)) if a.ty == NULL_T => width,
            _ => return Err(Error::new(pos, "fixed decimals can only mix with other fixed decimals or fixed-width integers")),
        };
        let ty = Ty::Scalar(width_type(WidthKind::Decimal, width).unwrap());
        let comparison = matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=");
        if !comparison && !matches!(op, "+" | "-" | "*" | "/" | "%") {
            return Err(Error::new(pos, format!("{op} does not accept fixed decimals")));
        }
        let a = self.convert(l, env, a, &ty, pos, true)?;
        let b = self.convert(l, env, b, &ty, pos, true)?;
        Ok(l.value(BOUNDED_DECIMAL_BINARY, [a.arg, b.arg, 0.into()], op, if comparison { BOOL_T } else { ty }))
    }

    fn read_variable(&mut self, l: &mut Lower, name: &str, var: &Variable, pos: Pos) -> Result<Value> {
        if let Some(consumption) = var.consumed {
            return Err(consumed_error(name, pos, consumption));
        }
        if var.maybe_uninit {
            return Err(Error::new(
                pos,
                if var.deferred_init {
                    format!("{name} may be read before it is assigned")
                } else {
                    format!("{name} may be uninitialized after goto")
                },
            ));
        }
        if var.slot.global && !l.entry && !l.probe {
            self.global_access.insert(var.slot, name.to_string());
        }
        self.warnings[var.warning].used = true;
        // Scalars and records are snapshotted so a later write to the
        // variable cannot change a value that is still in use. Arrays
        // are memory-backed and can be very large, so they are read in
        // place and copied only where ownership requires it.
        if matches!(var.ty, Ty::Array(..)) {
            return Ok(Value::new(var.slot, var.ty.clone()));
        }
        let snapshot = l.temp();
        l.set(snapshot, var.slot.into());
        let mut value = Value::new(snapshot, var.ty.clone());
        value.expression_form = var.expression_form;
        Ok(value)
    }

    fn member_value(&self, l: &mut Lower, value: Value, field: &str, pos: Pos) -> Result<Value> {
        if value.ty.code() == GUI_CONTROL {
            return self.gui_get(l, value.arg, field, pos);
        }
        if matches!(value.ty, Ty::CliArgs(_)) {
            return self.cli_field(l, value, field, 0, pos);
        }
        let ty = self.field(&value.ty, field, pos, false)?;
        Ok(l.value(FIELD, [value.arg, 0.into(), 0.into()], field, ty))
    }

    fn enum_value(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        path: &[String],
        pos: Pos,
    ) -> Result<Value> {
        let display_name = path.join(".");
        let mut path = expand_path(env, path);
        match self.module_item(&path) {
            Some(modules::Item::Variable(variable)) => {
                return self.read_variable(l, &display_name, &variable, pos);
            }
            Some(modules::Item::Variant(name, variant)) => path = vec![name, variant],
            _ => {}
        }
        if let [name, variant] = path.as_slice() {
            let name = self.type_key(env, name);
            if let Some(info) = self.enums.get(&name) {
                let element = info.element.clone();
                let e = info
                    .variants
                    .iter()
                    .find(|(n, _)| n == variant)
                    .map(|(_, e)| e.clone())
                    .ok_or_else(|| Error::new(pos, format!("unknown {name} variant {variant}")))?;
                let val = self.expression(l, env, &e, Some(&element))?;
                let val = self.convert(l, env, val, &element, pos, false)?;
                return Ok(l.value(
                    ENUM,
                    [val.arg, 0.into(), 0.into()],
                    &name,
                    Ty::Enum(name.clone()),
                ));
            }
        }
        Err(Error::new(pos, format!("unknown value {display_name}")))
    }

    fn comprehension(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        comprehension: &ast::Comprehension,
        expected: Option<&Ty>,
        pos: Pos,
    ) -> Result<Value> {
        if matches!(
            comprehension.iter.as_ref(),
            ast::Iter::Range {
                right: ast::RangeEnd::Omitted | ast::RangeEnd::Infinity,
                ..
            }
        ) {
            return Err(Error::new(
                pos,
                "array comprehensions require a finite range",
            ));
        }
        let wanted = match expected {
            Some(Ty::Array(element, _)) => Some(element.as_ref()),
            _ => None,
        };
        let accumulator = l.temp();
        let initialize = l.block();
        let iterate = l.block();
        l.jump(initialize);
        l.start(iterate);
        let produced = self.lower_iteration(
            l,
            env,
            &comprehension.name,
            &comprehension.iter,
            None,
            pos,
            |compiler, l, scope| {
                let skipped = if let Some(filter) = &comprehension.filter {
                    let condition = compiler.expression(l, scope, filter, Some(&BOOL_T))?;
                    compiler.boolean(&condition, filter.pos)?;
                    let emit = l.block();
                    let skip = l.block();
                    l.fork(condition.arg, emit, skip);
                    l.start(emit);
                    Some(skip)
                } else {
                    None
                };
                let expression = &comprehension.value;
                let value = compiler.expression(l, scope, expression, wanted)?;
                if value.ty == Ty::Void {
                    return Err(Error::new(
                        expression.pos,
                        "a procedure cannot produce an array element",
                    ));
                }
                let value = if let Some(wanted) = wanted {
                    compiler.convert(l, scope, value, wanted, expression.pos, false)?
                } else {
                    value
                };
                l.value(
                    ARRAY_APPEND,
                    [accumulator.into(), value.arg, 0.into()],
                    "",
                    Ty::Void,
                );
                if let Some(skip) = skipped {
                    l.jump(skip);
                    l.start(skip);
                }
                Ok(value.ty)
            },
        )?;

        // The body fixes the element type. Initialize its array before the first iteration.
        let done = l.current;
        l.start(initialize);
        let element = if wanted == Some(&ANY_T) {
            ANY_T
        } else {
            produced
        };
        let zero = self.default_value(l, env, &element, pos)?;
        let ty = Ty::Array(Box::new(element), None);
        let empty = l.value(EMPTY, [u64::MAX.into(), zero.arg, 0.into()], "", ty.clone());
        l.set(accumulator, empty.arg);
        l.jump(iterate);
        l.start(done);
        Ok(Value::new(accumulator, ty))
    }

    fn array(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        elems: &[Expr],
        expected: Option<&Ty>,
        pos: Pos,
    ) -> Result<Value> {
        let (declared, bound) = if let Some(Ty::Array(e, n)) = expected {
            (Some(e.as_ref()), *n)
        } else {
            (None, None)
        };
        if let Some(n) = bound
            && elems.len() != n
        {
            return Err(Error::new(
                pos,
                format!("array has {} elements. Expected {n}", elems.len()),
            ));
        }
        // One annotated element types the whole array; two different
        // annotations in the same array are a type error.
        let mut tagged: Option<Ty> = None;
        for expr in elems {
            let Some(annotation) = tagged_type(expr) else {
                continue;
            };
            match &tagged {
                Some(previous) if previous.nominal() != annotation.nominal() => {
                    return Err(Error::new(
                        expr.pos,
                        format!(
                            "the array elements are both {} and {}",
                            previous.describe(),
                            annotation.describe()
                        ),
                    ));
                }
                _ => tagged = Some(annotation),
            }
        }
        if let Some(annotation) = &tagged
            && let Some(declared) = declared
            && declared.nominal() != annotation.nominal()
        {
            return Err(Error::new(
                pos,
                format!(
                    "cannot initialize {} with {} elements",
                    declared.describe(),
                    annotation.describe()
                ),
            ));
        }
        let element = declared.or(tagged.as_ref());
        let mut inferred = None;
        let mut shape = None;
        let mut members = vec![];
        for expr in elems {
            let raw = self.expression(l, env, expr, element.or(inferred.as_ref()))?;
            let value = if let Some(ty) = element {
                self.convert(l, env, raw, ty, expr.pos, false)?
            } else {
                raw
            };
            if matches!(value.ty, Ty::Record(..) | Ty::Array(..)) {
                if shape.as_ref().is_some_and(|t| shape_differs(t, &value.ty)) {
                    return Err(Error::new(
                        expr.pos,
                        "array elements must have identical optional field presence",
                    ));
                }
                shape = Some(value.ty.clone());
            }
            if let Some(t) = &inferred {
                if t != &value.ty {
                    inferred = Some(ANY_T);
                }
            } else {
                inferred = Some(value.ty.clone());
            }
            members.push(value.arg);
        }
        let element = match (element, inferred) {
            (Some(e), Some(Ty::Record(n, args, present))) if *e != ANY_T => {
                Ty::Record(n, args, present)
            }
            (Some(e), _) => e.clone(),
            (None, Some(t)) => t,
            (None, None) => ANY_T,
        };
        let zero = self.default_value(l, env, &element, pos)?;
        let ty = Ty::Array(Box::new(element), bound);
        let mut array = l.value(
            EMPTY,
            [
                bound.map_or(u64::MAX, |n| n as u64).into(),
                zero.arg,
                0.into(),
            ],
            "",
            ty.clone(),
        );
        for arg in members {
            array = l.value(PUSH, [array.arg, arg, 0.into()], "", ty.clone());
        }
        Ok(Value::fresh(array.arg, array.ty))
    }

    pub(super) fn record(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        fields: &[(String, Expr)],
        expected: Option<&Ty>,
        pos: Pos,
    ) -> Result<Value> {
        let mut supplied = BTreeSet::new();
        for (f, _) in fields {
            if !supplied.insert(f) {
                return Err(Error::new(pos, format!("duplicate field {f}")));
            }
        }
        let name = if let Some(Ty::Record(n, _, _)) = expected {
            n.clone()
        } else {
            let mut choices = self.records.iter().filter(|(_, rec)| {
                fields
                    .iter()
                    .all(|(f, _)| rec.fields.iter().any(|field| &field.name == f))
                    && rec
                        .fields
                        .iter()
                        .all(|f| f.opt || supplied.contains(&f.name))
            });
            choices
                .next()
                .filter(|_| choices.next().is_none())
                .map(|(n, _)| n.clone())
                .unwrap_or_default()
        };
        let mut args = if let Some(Ty::Record(_, args, _)) = expected {
            args.clone()
        } else {
            vec![]
        };
        let mut evaluated = BTreeMap::new();
        if !name.is_empty() && args.is_empty() && !self.records[&name].generics.is_empty() {
            let s = self.records[&name].clone();
            let field_scope = Scope { parameters: s.generics.iter().cloned().collect(), ..s.scope.clone() };
            let mut bound = BTreeMap::new();
            for (field, expr) in fields {
                let info = s
                    .fields
                    .iter()
                    .find(|f| &f.name == field)
                    .ok_or_else(|| Error::new(expr.pos, format!("unknown field {field}")))?;
                if contains_parameter(&info.ty, &field_scope.parameters) {
                    let value = self.expression(l, env, expr, None)?;
                    let mut data = &value.ty;
                    for _ in &info.dimensions {
                        let Ty::Array(elem, _) = data else {
                            return Err(Error::new(expr.pos, "expected an array field"));
                        };
                        data = elem;
                    }
                    self.bind_generic(&info.ty, data, &field_scope, &mut bound, expr.pos)?;
                    evaluated.insert(field.clone(), value);
                }
            }
            args = s
                .generics
                .iter()
                .map(|p| {
                    bound
                        .get(p)
                        .cloned()
                        .ok_or_else(|| Error::new(pos, format!("cannot infer {p} for {name}")))
                })
                .collect::<Result<Vec<_>>>()?;
        }
        let mut object = l.value(OBJECT, [0.into(); 3], &name, Ty::Void);
        let mut presence = BTreeMap::new();
        let declared = if name.is_empty() {
            vec![]
        } else {
            self.fields(&name, &args, pos)?
        };
        for (field, expr) in fields {
            let info = declared.iter().find(|(key, _, _)| key == field);
            if !name.is_empty() && info.is_none() {
                return Err(Error::new(expr.pos, format!("unknown field {field}")));
            }
            let mut value = if let Some(v) = evaluated.remove(field) {
                v
            } else {
                self.expression(l, env, expr, info.map(|(_, t, _)| t))?
            };
            if let Some((_, ty, optional)) = info {
                let allow_null = *optional && value.ty == NULL_T;
                value = self.convert(l, env, value, ty, expr.pos, allow_null)?;
            }
            object = l.value(
                FIELD_SET,
                [object.arg, value.arg, 0.into()],
                field,
                Ty::Void,
            );
            presence.insert(field.clone(), value.ty);
        }
        for (field, ty, opt) in declared {
            if !opt && !presence.contains_key(&field) {
                let value = self.default_value(l, env, &ty, pos)?;
                object = l.value(
                    FIELD_SET,
                    [object.arg, value.arg, 0.into()],
                    &field,
                    Ty::Void,
                );
                presence.insert(field, value.ty);
            }
        }
        object.ty = Ty::Record(name, args, Some(presence));
        Ok(object)
    }

    pub(super) fn call_expr(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        callee: &Expr,
        args: &[Expr],
        expected: Option<&Ty>,
    ) -> Result<Value> {
        let pos = callee.pos;
        if let Some(feature) = self.feature_value(env, callee, args) {
            return self.literal(l, env, BOOL_T, if feature? { "true" } else { "false" }, pos);
        }
        if matches!(&callee.kind, E::Name(name) if name == "#ax-expr") {
            return self.symbolic_new(l, env, args, pos);
        }
        if matches!(&callee.kind, E::Name(name) if name == "#gui-percent") {
            return self.gui_percent(l, env, args, pos);
        }
        if self.obvious_type(env, callee).is_some_and(|ty| ty.code() == MATH_EXPR) {
            let expression = self.expression(l, env, callee, None)?;
            return self.symbolic_apply(l, env, expression, args, pos);
        }
        match &callee.kind {
            E::Name(n) if builtin(n) => {
                if matches!(n.as_str(), "size_of" | "align_of" | "offset_of") {
                    return self.layout_query(l, env, n, args, pos);
                }
                if n == "input" {
                    return self.read_input(l, env, args, expected, pos, 1);
                }
                if n == "len" {
                    return self.length_call(l, env, args, pos);
                }
                if n == "free" {
                    return self.free_call(l, env, args, pos);
                }
                if n == "wrap" {
                    let [expression] = args else {
                        return Err(Error::new(pos, "wrap expects one expression"));
                    };
                    let previous = std::mem::replace(&mut l.wrapping, true);
                    let value = self.expression(l, env, expression, expected);
                    l.wrapping = previous;
                    return value;
                }
                self.formatted_call(l, env, n, args, pos)
            }
            E::Name(n) if env.names.get(n) == Some(&NameSource::Macro) => {
                self.expand_macro(l, env, env.macros[n], args, pos)
            }
            E::Name(n) if env.names.get(n) == Some(&NameSource::Function) => {
                self.user_call(l, env, env.funcs[n], None, args, pos)
            }
            E::Name(n) if env.names.get(n) == Some(&NameSource::Value) => Err(Error::new(
                pos,
                format!("{n} is a value and cannot be called"),
            )),
            E::Name(n) => self.library(l, env, std::slice::from_ref(n), args, expected, pos),
            E::Field(a, method) => {
                if let E::Name(name) = &a.kind
                    && let Some(&id) = self.methods.get(&(self.type_key(env, name), method.clone()))
                    && matches!(env.names.get(name), None | Some(NameSource::Import))
                {
                    return self.user_call(l, env, id, None, args, pos);
                }
                if let Some(root) = member_root(callee)
                    && namespace_root(env, root)
                    && (env.names.get(root) == Some(&NameSource::Import)
                        || super::stdlib::is_root(root) || super::system::is_api_root(root))
                    && let Some(path) = access_path(callee)
                    && !self.module_value_prefix(&expand_path(env, &path))
                {
                    return self.library(l, env, &path, args, expected, pos);
                }
                let receiver = self.expression(l, env, a, None)?;
                if receiver.ty == Ty::Rng {
                    let op = super::random::method_operation(method)
                        .ok_or_else(|| Error::new(pos, format!("Rng has no method {method}")))?;
                    return self.random_call(l, env, op, Some(receiver.arg), args, expected, pos);
                }
                if method == "len" && args.is_empty() && matches!(receiver.ty, Ty::Array(..)) {
                    return Ok(l.value(LEN, [receiver.arg, 0.into(), 0.into()], "", INT_T));
                }
                let Ty::Record(name, ..) = &receiver.ty else {
                    return Err(Error::new(pos, "method receiver must be a struct"));
                };
                let id = self
                    .methods
                    .get(&(name.clone(), method.clone()))
                    .copied()
                    .ok_or_else(|| Error::new(pos, format!("{name} has no method {method}")))?;
                self.user_call(l, env, id, Some(receiver), args, pos)
            }
            _ => Err(Error::new(pos, "expected a function or method name")),
        }
    }

    fn length_call(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        args: &[Expr],
        pos: Pos,
    ) -> Result<Value> {
        let [arg] = args else {
            return Err(Error::new(pos, "len expects one argument"));
        };
        if let E::Text(text) = &arg.kind
            && !text.template_only
        {
            let count = text.text.chars().count().to_string();
            return self.literal(l, env, INT_T, &count, arg.pos);
        }
        let value = self.expression(l, env, arg, None)?;
        let op = match value.ty {
            Ty::Array(..) => LEN,
            STR_T => STR_LEN,
            ANY_T => DYNAMIC_LEN,
            ty => {
                return Err(Error::new(
                    arg.pos,
                    format!("len expects an array or a string, got {}", ty.describe()),
                ));
            }
        };
        Ok(l.value(op, [value.arg, 0.into(), 0.into()], "", INT_T))
    }

    fn free_call(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        args: &[Expr],
        pos: Pos,
    ) -> Result<Value> {
        let [arg] = args else {
            return Err(Error::new(pos, "free expects one array variable"));
        };
        let arg = ungroup(arg);
        let E::Name(name) = &arg.kind else {
            return Err(Error::new(arg.pos, "free expects an array variable"));
        };
        let var = env.vars.get(name)
            .filter(|_| env.names.get(name) == Some(&NameSource::Value))
            .cloned()
            .ok_or_else(|| Error::new(arg.pos, format!("free expects an array variable, got {name}")))?;
        let value = self.read_variable(l, name, &var, arg.pos)?;
        if !matches!(value.ty, Ty::Array(..)) {
            return Err(Error::new(arg.pos, "free expects an array variable"));
        }
        self.consume_binding(l, env, name, Consumption::Freed(arg.pos))?;
        let value = l.value(ARRAY_FREE, [value.arg, 0.into(), 0.into()], "", Ty::Void);
        l.set(var.slot, 0.into());
        Ok(value)
    }

    pub(super) fn user_call(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        id: usize,
        receiver: Option<Value>,
        args: &[Expr],
        pos: Pos,
    ) -> Result<Value> {
        let def = self.functions[id].clone();
        let params = &def.syntax.params;
        let names: Vec<_> = params.iter().filter(|p| p.ty.is_some()).map(|p| p.name.as_str()).collect();
        let formal: Vec<_> = params.iter().enumerate().filter(|(_, p)| p.ty.is_some()).map(|(i, _)| i).collect();
        let supplied = bind_arguments(&def.syntax.name, &names, args)?;
        let mut outer = self.default_scope(&def);
        outer.precision = env.precision;
        if let Some(Value {
            ty: Ty::Record(name, concrete, _),
            ..
        }) = &receiver
            && let Some(rec) = self.records.get(name)
        {
            outer.concrete.extend(rec.generics.iter().cloned().zip(concrete.iter().cloned()));
        }

        let mut values = vec![None; params.len()];
        for (index, e) in supplied {
            let index = formal[index];
            let param = &params[index];
            let spec = param.ty.as_ref().unwrap();
            let known = self.resolve_type(spec, &outer, e.pos, false).ok();
            let value = self.expression(l, env, e, known.as_ref())?;
            self.bind_generic(spec, &value.ty, &def.scope, &mut outer.concrete, e.pos)?;
            let ty = self.resolve_type(spec, &outer, e.pos, true)?;
            let value = if param.moved {
                self.move_value(l, env, e, value)?
            } else {
                value
            };
            values[index] = Some(self.convert(l, env, value, &ty, e.pos, false)?);
        }

        let mut types = Vec::with_capacity(params.len());
        let mut arguments = Vec::with_capacity(params.len());
        for (index, (param, value)) in params.iter().zip(values).enumerate() {
            let value = if let Some(value) = value {
                value
            } else if let Some(spec) = &param.ty {
                let default = param.default.as_ref().ok_or_else(|| {
                    Error::new(pos, format!("missing required parameter {}", param.name))
                })?;
                let known = self.resolve_type(spec, &outer, default.pos, false).ok();
                let value = self.parameter_default(l, &mut outer, id, index, default, known.as_ref())?;
                self.bind_generic(spec, &value.ty, &def.scope, &mut outer.concrete, default.pos)?;
                let ty = self.resolve_type(spec, &outer, default.pos, true)?;
                self.convert(l, &outer, value, &ty, default.pos, false)?
            } else {
                receiver.clone().ok_or_else(|| Error::new(pos, format!("{} expects an instance", def.syntax.name)))?
            };
            let value = if param.moved { self.own(l, value) } else { value };
            arguments.push(value.arg);
            types.push(value.ty.clone());
            outer.names.insert(param.name.clone(), NameSource::Value);
            outer.default_args.insert(param.name.clone(), value);
        }
        let job = self.instantiate_with_precision(id, types, outer.precision, pos)?;
        let ty = if matches!(job.result, Ty::Record(..) | Ty::Array(..) | Ty::Multi(..)) {
            self.materialize(&job)?
        } else {
            job.result
        };
        Ok(l.call(job.id, arguments, ty))
    }

    pub(super) fn default_scope(&self, def: &Definition) -> Scope {
        let mut scope = def.scope.clone();
        scope.unsafe_allowed = false;
        scope.vars.retain(|_, v| v.slot.global);
        scope.default_args.clear();
        if def.global && scope.module.is_empty() {
            scope.funcs.extend(self.globals.funcs.clone());
            for name in self.globals.funcs.keys() {
                scope.names.entry(name.clone()).or_insert(NameSource::Function);
            }
        }
        scope
    }

    pub(super) fn parameter_default(
        &mut self,
        l: &mut Lower,
        scope: &mut Scope,
        definition: usize,
        index: usize,
        default: &Expr,
        expected: Option<&Ty>,
    ) -> Result<Value> {
        let key = (definition, index);
        if !self.active_defaults.insert(key) {
            return Err(Error::new(default.pos, "cyclic default argument"));
        }
        let result = self.expression(l, scope, default, expected);
        self.active_defaults.remove(&key);
        result
    }

    pub(super) fn move_value(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        e: &Expr,
        mut value: Value,
    ) -> Result<Value> {
        let e = ungroup(e);
        match &e.kind {
            E::Name(name) => {
                let slot = self.consume_binding(l, env, name, Consumption::Moved(e.pos))?;
                if matches!(value.arg, Arg::Slot(source) if source == slot) {
                    let snapshot = l.temp();
                    l.set(snapshot, value.arg);
                    value.arg = snapshot.into();
                    value.fresh = true;
                }
                l.set(slot, 0.into());
                Ok(value)
            }
            E::Field(..) | E::Index(..) => Err(Error::new(
                e.pos,
                "move the whole variable instead of a field or element",
            )),
            _ => Ok(value),
        }
    }

    fn consume_binding(
        &mut self,
        l: &Lower,
        env: &mut Scope,
        name: &str,
        consumption: Consumption,
    ) -> Result<Slot> {
        let (action, pos) = match consumption {
            Consumption::Moved(pos) => ("move", pos),
            Consumption::Freed(pos) => ("free", pos),
        };
        let var = env.vars.get_mut(name).ok_or_else(|| {
            Error::new(pos, format!("{action} requires a variable"))
        })?;
        if let Some(previous) = var.consumed {
            return Err(consumed_error(name, pos, previous));
        }
        if var.binding == Binding::Fin {
            return Err(Error::new(pos, format!("cannot {action} fin binding {name}")));
        }
        if var.borrowed_array {
            return Err(Error::new(pos, format!("cannot {action} borrowed array parameter {name}"))
                .help("copy the array into a local binding or declare the parameter with mv"));
        }
        if var.slot.global {
            if !l.entry {
                return Err(Error::new(pos, format!("{action} a file-level binding at file scope")));
            }
            if !l.probe {
                self.global_consumptions.push((var.slot, consumption));
            }
        }
        var.consumed = Some(consumption);
        Ok(var.slot)
    }

    fn expand_macro(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        id: usize,
        args: &[Expr],
        pos: Pos,
    ) -> Result<Value> {
        if self.depth > 128 {
            return Err(Error::new(pos, "macro recursion limit exceeded"));
        }
        let def = self.macro_defs[id].clone();
        if args.len() != def.args.len() {
            return Err(Error::new(pos, "wrong number of macro arguments"));
        }
        let mut scope = def.scope;
        scope.unsafe_allowed = env.unsafe_allowed;
        for (name, variable) in &mut scope.vars {
            if let Some(current) = env.vars.get(name)
                .filter(|current| current.slot == variable.slot)
                .or_else(|| env.hidden.get(&variable.slot))
            {
                variable.consumed = current.consumed.or(variable.consumed);
            }
        }
        let caller = Rc::new(env.clone());
        scope.macro_args.extend(
            def.args
                .into_iter()
                .zip(args.iter().cloned().map(|e| (e, caller.clone()))),
        );
        self.depth += 1;
        let result = self.lower_block(l, &mut scope, &def.body, false);
        self.depth -= 1;
        result?;
        for (name, variable) in &mut env.vars {
            if let Some(expanded) = scope.vars.get(name)
                .filter(|expanded| expanded.slot == variable.slot)
                .or_else(|| scope.hidden.get(&variable.slot))
            {
                variable.consumed = variable.consumed.or(expanded.consumed);
            }
        }
        for expanded in scope.vars.values().chain(scope.hidden.values()) {
            if let Some(variable) = env.hidden.get_mut(&expanded.slot) {
                variable.consumed = variable.consumed.or(expanded.consumed);
            }
        }
        Ok(Value::void())
    }

    fn library(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        path: &[String],
        args: &[Expr],
        expected: Option<&Ty>,
        pos: Pos,
    ) -> Result<Value> {
        let path = expand_path(env, path);
        match self.module_item(&path) {
            Some(modules::Item::Function(id)) => return self.user_call(l, env, id, None, args, pos),
            Some(modules::Item::Macro(id)) => return self.expand_macro(l, env, id, args, pos),
            _ => {}
        }
        if let Some(op) = super::array::operation(&path)
            && (op != ARRAY_REMOVE || path.len() > 1 || self.array_remove_args(env, args))
        {
            return self.array_call(l, env, op, args, pos);
        }
        if let Some(op) = super::random::library_operation(&path) {
            return self.random_call(l, env, op, None, args, expected, pos);
        }
        if let Some(op) = super::text::signature(&path)
            && !(op == TEXT_JOIN && path.len() == 1 && args.iter().any(|arg| {
                matches!(&arg.kind, E::NamedArgument(name, _) if matches!(name.as_str(), "base" | "part"))
            }))
        {
            return self.text_call(l, env, op, path.len() == 1, args, pos);
        }
        if stdlib::is_format(&path) {
            if let [Expr { kind: E::NamedArgument(name, value), .. }] = args
                && name == "template"
            {
                return self.formatted_call(l, env, "format", std::slice::from_ref(value.as_ref()), pos);
            }
            return self.formatted_call(l, env, "format", args, pos);
        }
        if let Some(value) = self.system_call(l, env, &path, args, pos)? {
            return Ok(value);
        }
        let Some((name, op, signature, params, result)) = super::stdlib::signature(&path) else {
            if let [name] = path.as_slice()
                && let Some(error) = self.missing_system_import(name, pos)
            {
                return Err(error);
            }
            return Err(Error::new(
                pos,
                format!("unknown function {}", path.join(".")),
            ));
        };
        if op == CLI_PARSE_PROCESS {
            return self.parse_cli(l, env, args, pos);
        }
        if matches!(op, SYMBOL_DIFF..=SYMBOL_SERIES) {
            return self.symbolic_function(l, env, name, op, args, pos);
        }
        let fixed_op = match op {
            MATH_GCD => MATH_FIXED_GCD,
            MATH_LCM => MATH_FIXED_LCM,
            MATH_XGCD => MATH_FIXED_XGCD,
            MATH_POWMOD => MATH_FIXED_POWMOD,
            MATH_MODINV => MATH_FIXED_MODINV,
            MX_ISQRT => MATH_FIXED_ISQRT,
            MX_IS_COPRIME => MATH_FIXED_IS_COPRIME,
            MX_GCD_MANY => MATH_FIXED_GCD_MANY,
            _ => 0,
        };
        if fixed_op != 0 {
            return self.integer_math_call(l, env, name, op, fixed_op, params, args, expected, result, pos);
        }
        if op == TSPAWN {
            let ordered;
            let args = if args.iter().any(|arg| matches!(arg.kind, E::NamedArgument(..))) {
                let names = ["worker", "value"];
                let mut slots = [None, None];
                for (index, expr) in bind_arguments(name, &names, args)? {
                    slots[index] = Some(expr);
                }
                if slots[0].is_none() {
                    return Err(Error::new(pos, format!("missing required parameter {}", names[0])));
                }
                ordered = slots.into_iter().flatten().cloned().collect::<Vec<_>>();
                ordered.as_slice()
            } else {
                args
            };
            return self.spawn_thread(l, env, args, pos);
        }
        if op == DIVMOD {
            let mut values = [None, None];
            for (index, expr) in bind_arguments(name, &["a", "b"], args)? {
                values[index] = Some((expr.pos, self.expression(l, env, expr, None)?));
            }
            let [Some((left, mut a)), Some((right, mut b))] = values else {
                return Err(Error::new(pos, "divmod expects two numbers"));
            };
            if !a.ty.numeric() || !b.ty.numeric() {
                return Err(Error::new(pos, "divmod expects two numbers"));
            }
            let (x, y) = (a.ty.code(), b.ty.code());
            let code = if integer_width(x).is_some() && integer_width(y).is_some() {
                promote_fixed(x, y)
            } else if x == DECIMAL || y == DECIMAL {
                DECIMAL
            } else if let Some(code) = [x, y].into_iter().filter(|c| matches!(c, R32..=R128)).max() {
                code
            } else if x == FRACTION || y == FRACTION {
                FRACTION
            } else {
                INTEGER
            };
            let remainder = Ty::Scalar(code);
            let quotient = if integer_width(code).is_some() {
                a = self.convert(l, env, a, &remainder, left, false)?;
                b = self.convert(l, env, b, &remainder, right, false)?;
                remainder.clone()
            } else {
                Ty::Scalar(INTEGER)
            };
            let context = self.context(&remainder, env);
            return Ok(l.value(DIVMOD, [a.arg, b.arg, context.into()], "", Ty::Multi(vec![quotient, remainder])));
        }
        let min_args = match op {
            TIMESTAMP | LOCAL_TIME | UTC_TIME => 0,
            ELAPSED | PSPAWN | FOPEN => 1,
            _ => signature.len(),
        };
        if !(min_args..=signature.len()).contains(&args.len()) {
            let count = if min_args == signature.len() {
                min_args.to_string()
            } else {
                format!("{min_args} to {}", signature.len())
            };
            return Err(Error::new(
                pos,
                format!("{name} expects {count} arguments"),
            ));
        }
        if matches!(op, SIN..=MAX | SINH..=CLAMP) {
            return self.real_math_call(l, env, name, op, params, args, expected);
        }
        let factor32 = factor32_operation(op);
        let numeric_domain = numeric_domain_operation(op);
        let mut numeric_arguments = 0;
        let rational_special = match op {
            MX_GAMMA => Some(MATH_GAMMA_RATIONAL),
            MX_ZETA => Some(MATH_ZETA_RATIONAL),
            MX_LOGGAMMA => Some(MATH_LOGGAMMA_RATIONAL),
            MX_DIGAMMA => Some(MATH_DIGAMMA_RATIONAL),
            MX_ERF => Some(MATH_ERF_RATIONAL),
            MX_ERFC => Some(MATH_ERFC_RATIONAL),
            _ => None,
        };
        let mut selected_op = op;
        let mut values = vec![None; signature.len()];
        for (i, e) in bind_arguments(name, params, args)? {
            let t = &signature[i];
            let small_factor_argument = i == 0 && factor32.is_some();
            // Keep the usual Integer context for nonliteral expressions and
            // literals that may require arbitrary precision.
            let hint = (*t != ANY_T && !(small_factor_argument && fits_factor32_literal(e)))
                .then_some(t);
            let value = self.expression(l, env, e, hint)?;
            if let Some((_, kind)) = numeric_domain {
                let eligible = match kind {
                    NumericMathArguments::Rational(mask) => mask & (1 << i) != 0
                        && (numeric_type_tree(&value.ty) || self.numeric_argument_tree(env, e)),
                    NumericMathArguments::Modulus(index) => index == i
                        && (matches!(value.ty.code(), I8..=I32 | U8..=U32) || fits_factor32_literal(e)),
                };
                if eligible {
                    numeric_arguments |= 1 << i;
                }
            }
            if let Some(entry) = rational_special.filter(|_| value.ty.numeric()) {
                return Ok(l.value(entry, [value.arg, 0.into(), 0.into()], name, result).evaluated());
            }
            if op == SYMBOL_NEW {
                let value = self.convert(l, env, value, t, e.pos, false)?;
                return Ok(super::symbolic::emit_symbolic_formula(l, value.arg, e, 0.into(), &[]));
            }
            if small_factor_argument
                && matches!(value.ty.code(), I8..=I32 | U8..=U32)
            {
                selected_op = factor32.unwrap();
                values[i] = Some(value.arg);
                continue;
            }
            values[i] = Some(self.convert(l, env, value, t, e.pos, false)?.arg);
        }
        for i in 0..min_args {
            if values[i].is_none() {
                return Err(Error::new(pos, format!("missing required parameter {}", params[i])));
            }
        }
        if op >= 10_000 {
            if let Some((entry, kind)) = numeric_domain {
                let required = match kind {
                    NumericMathArguments::Rational(mask) => mask,
                    NumericMathArguments::Modulus(index) => 1 << index,
                };
                if required == numeric_arguments {
                    selected_op = entry;
                }
            }
            let packed = l.value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", ANY_T);
            for value in values.into_iter().flatten() {
                l.value(ARRAY_APPEND, [packed.arg, value, 0.into()], "", Ty::Void);
            }
            return Ok(l.value(selected_op, [packed.arg, 0.into(), 0.into()], name, result));
        }
        let mut args = [0.into(); 3];
        for (slot, value) in args.iter_mut().zip(values) {
            *slot = value.unwrap_or(0.into());
        }
        if op == STD_ASSERT {
            let done = l.block();
            let failed = l.block();
            l.fork(args[0], done, failed);
            l.start(failed);
            l.value(STD_ASSERT, [0.into(); 3], "", Ty::Void);
            l.jump(done);
            l.start(done);
            return Ok(Value::void());
        }
        Ok(l.value(selected_op, args, name, result))
    }

    fn numeric_argument_tree(&self, env: &Scope, expression: &Expr) -> bool {
        match &expression.kind {
            E::Number(_) => true,
            E::Array(members) => members.iter().all(|member| self.numeric_argument_tree(env, member)),
            E::Group(inner) => self.numeric_argument_tree(env, inner),
            E::Unary(op, inner) if op == "-" || op == "+" => self.numeric_argument_tree(env, inner),
            _ => self.obvious_type(env, expression).is_some_and(|ty| numeric_type_tree(&ty)),
        }
    }

    fn real_math_call(
        &mut self, l: &mut Lower, env: &mut Scope, name: &str, op: u32,
        params: &[&str], args: &[Expr], expected: Option<&Ty>,
    ) -> Result<Value> {
        let arguments = bind_arguments(name, params, args)?;
        let real = Ty::Scalar(R64);
        let decimal = Ty::Scalar(DECIMAL);
        let hint = if expected == Some(&decimal) || arguments.iter().any(|(_, expr)| {
            self.obvious_type(env, expr) == Some(decimal.clone())
        }) { &decimal } else { &real };
        let mut values = vec![None; params.len()];
        let mut precise = *hint == decimal;
        for (index, expr) in arguments {
            let value = self.expression(l, env, expr, Some(hint))?;
            precise |= value.ty == decimal;
            values[index] = Some((value, expr.pos));
        }
        if precise {
            let context = self.context(&decimal, env);
            let packed = l.value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", ANY_T);
            for (value, at) in values.into_iter().flatten() {
                if !value.ty.numeric() {
                    return Err(Error::new(at, format!("{name} expects a number")));
                }
                l.value(ARRAY_APPEND, [packed.arg, value.arg, 0.into()], "", Ty::Void);
            }
            let entry = match op {
                ABS => MATH_DECIMAL_ABS,
                FLOOR => MATH_DECIMAL_FLOOR,
                CEIL => MATH_DECIMAL_CEIL,
                TRUNC => MATH_DECIMAL_TRUNC,
                ROUND => MATH_DECIMAL_ROUND,
                MIN => MATH_DECIMAL_MIN,
                MAX => MATH_DECIMAL_MAX,
                CLAMP => MATH_DECIMAL_CLAMP,
                _ => MATH_DECIMAL,
            };
            return Ok(l.value(entry, [packed.arg, context.into(), 0.into()], name, decimal));
        }
        let mut operands = [0.into(); 3];
        for (destination, (value, at)) in operands.iter_mut().zip(values.into_iter().flatten()) {
            *destination = self.convert(l, env, value, &real, at, false)?.arg;
        }
        Ok(l.value(op, operands, name, real))
    }

    fn integer_math_call(
        &mut self, l: &mut Lower, env: &mut Scope, name: &str, op: u32, fixed_op: u32,
        params: &[&str], args: &[Expr], expected: Option<&Ty>, fallback: Ty, pos: Pos,
    ) -> Result<Value> {
        if args.len() != params.len() {
            return Err(Error::new(pos, format!("{name} expects {} arguments", params.len())));
        }
        let ordered = bind_arguments(name, params, args)?;
        let result_argument = |index| op != MATH_POWMOD || index != 1;
        let hint = expected.filter(|ty| ty.integer()).cloned().or_else(|| {
            ordered.iter().filter(|(index, _)| result_argument(*index))
                .filter_map(|(_, expr)| self.obvious_type(env, expr))
                .find(|ty| ty.integer())
        });
        let mut operands = [None, None, None];
        for (i, expr) in ordered {
            let hint = if result_argument(i) && op != MX_GCD_MANY {
                binary_operand_hint(expr, hint.as_ref(), true)
            } else { None };
            operands[i] = Some(self.expression(l, env, expr, hint.as_ref())?);
        }
        let mut operands: Vec<_> = operands.into_iter().flatten().collect();
        if op == MX_GCD_MANY {
            let inputs = operands.remove(0);
            if let Ty::Array(item, _) = &inputs.ty {
                if fixed_integer(item.code()) {
                    return Ok(l.value(fixed_op, [inputs.arg, u64::from(item.code()).into(), 0.into()], "", item.as_ref().clone()));
                }
            }
            let packed = l.value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", ANY_T);
            l.value(ARRAY_APPEND, [packed.arg, inputs.arg, 0.into()], "", Ty::Void);
            return Ok(l.value(op, [packed.arg, 0.into(), 0.into()], name, fallback));
        }
        let integral = operands.iter().enumerate().filter(|(i, _)| result_argument(*i))
            .map(|(_, v)| v.ty.code()).filter(|ty| integer_width(*ty).is_some()).collect::<Vec<_>>();
        let promote = if integral.len() == params.len() - usize::from(op == MATH_POWMOD) {
            integral.into_iter().reduce(promote_fixed).unwrap()
        } else { INTEGER };
        let keep_operands = op == MX_IS_COPRIME && operands.iter().all(|v| fixed_integer(v.ty.code()));
        if keep_operands || fixed_integer(promote) {
            let ty = Ty::Scalar(promote);
            let mut args = [0.into(); 3];
            for (i, value) in operands.into_iter().enumerate() {
                args[i] = if keep_operands || !result_argument(i) {
                    if !value.ty.numeric() {
                        return Err(Error::new(pos, format!("{name} expects numeric arguments")));
                    }
                    value.arg
                } else {
                    self.convert(l, env, value, &ty, pos, false)?.arg
                };
            }
            let result = match op {
                MX_IS_COPRIME => BOOL_T,
                MATH_XGCD => {
                    let signed = if promote <= I128 { promote } else { I8 + (promote - U8) };
                    Ty::Record(String::new(), vec![], Some([
                        ("gcd".into(), ty), ("x".into(), Ty::Scalar(signed)), ("y".into(), Ty::Scalar(signed)),
                    ].into()))
                }
                _ => ty,
            };
            return Ok(l.value(fixed_op, args, "", result));
        }
        let integer = Ty::Scalar(INTEGER);
        let mut args = [0.into(); 3];
        for (i, value) in operands.into_iter().enumerate() {
            args[i] = self.convert(l, env, value, &integer, pos, false)?.arg;
        }
        if matches!(op, MX_IS_COPRIME | MX_ISQRT) {
            let packed = l.value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", ANY_T);
            for arg in &args[..params.len()] { l.value(ARRAY_APPEND, [packed.arg, *arg, 0.into()], "", Ty::Void); }
            args = [packed.arg, 0.into(), 0.into()];
        }
        Ok(l.value(op, args, name, fallback))
    }

    fn spawn_thread(&mut self, l: &mut Lower, env: &mut Scope, args: &[Expr], pos: Pos) -> Result<Value> {
        let [worker, data @ ..] = args else {
            return Err(Error::new(pos, "tspawn expects a function name and optional u64 argument"));
        };
        let E::Name(name) = &worker.kind else {
            return Err(Error::new(worker.pos, "expected the name of a worker function"));
        };
        let id = env.funcs.get(name).copied()
            .filter(|_| env.names.get(name) == Some(&NameSource::Function))
            .ok_or_else(|| Error::new(worker.pos, format!("unknown worker function {name}")))?;
        let def = self.functions[id].clone();
        let uint = Ty::Scalar(U64);
        if data.len() > 1 || data.len() != def.syntax.params.len() {
            return Err(Error::new(pos, "a worker takes zero parameters or one u64 parameter"));
        }
        let arg = if let [data] = data {
            let parameter = &def.syntax.params[0];
            if !parameter.ty.as_ref().is_some_and(|ty| {
                self.resolve_type(ty, &def.scope, parameter.pos, false).is_ok_and(|ty| ty == uint)
            }) {
                return Err(Error::new(parameter.pos, "the worker parameter must have type u64"));
            }
            let value = self.expression(l, env, data, Some(&uint))?;
            self.convert(l, env, value, &uint, data.pos, false)?.arg
        } else {
            0.into()
        };
        let job = self.instantiate_with_precision(id, vec![uint.clone(); data.len()], env.precision, worker.pos)?;
        if !matches!(job.result, Ty::Void | Ty::Scalar(U64)) {
            return Err(Error::new(worker.pos, "a worker must return u64 or have no result"));
        }
        self.thread_entries.push((job.id, worker.pos));
        Ok(l.value(TSPAWN, [(job.id as u64).into(), arg, 0.into()], "", uint))
    }

    fn layout_query(&mut self, l: &mut Lower, env: &Scope, name: &str, args: &[Expr], pos: Pos) -> Result<Value> {
        let (input, field, op) = match (name, args) {
            ("size_of", [expr]) => (expr, None, LAYOUT_SIZE),
            ("align_of", [expr]) => (expr, None, LAYOUT_ALIGN),
            ("offset_of", [expr, Expr { kind: E::Name(field), .. }]) => (expr, Some(field), LAYOUT_OFFSET),
            ("offset_of", _) => return Err(Error::new(pos, "offset_of expects a struct type or value and a field name")),
            _ => return Err(Error::new(pos, format!("{name} expects one type or value"))),
        };
        let mut probe = Lower::new(l.function.id, Ty::Void, self.types.clone());
        let is_value = |name: &str| {
            env.macro_args.contains_key(name)
                || env.names.get(name).is_some_and(|source| {
                    *source != NameSource::Import
                        || !matches!(self.system_type(env, name, input.pos), Ok(Some(_)))
                })
        };
        let ty = match &input.kind {
            E::LayoutType(spec, Some(value)) if is_value(&spec.name) => {
                self.expression(&mut probe, &mut env.clone(), value, None)?.ty
            }
            E::LayoutType(spec, _) => self.resolve_type(spec, env, input.pos, false)?,
            E::Name(name) if !is_value(name) => self.resolve_type(
                &TypeName { name: name.clone(), args: vec![], pointers: 0, dimensions: vec![] },
                env, input.pos, false,
            )?,
            _ => self.expression(&mut probe, &mut env.clone(), input, None)?.ty,
        };
        let layout_name = ty.describe();
        let ty = match ty {
            Ty::System(kind) => kind.representation(self),
            ty => ty,
        };
        let id = match ty {
            Ty::Pointer(_) => NATIVE_POINTER,
            _ => type_id(&self.types, &ty),
        };
        let types = self.types.borrow();
        let mut pending = vec![id];
        while let Some(ty) = pending.pop() {
            match types.get(ty) {
                Some(ir::TypeEntry::Array { element, .. }) => pending.push(*element),
                Some(ir::TypeEntry::Record { fields, .. }) => pending.extend(fields.iter().map(|(_, ty)| *ty)),
                None if matches!(ty, I8..=U128 | R64 | BOOL | NATIVE_POINTER)
                    || ty == id && matches!(ty, R32 | CHAR) => {}
                None => return Err(Error::new(input.pos, format!("{} has no fixed native layout", layout_name))),
            }
        }
        let field_index = if let Some(field) = field {
            let Some(ir::TypeEntry::Record { fields, .. }) = types.get(id) else {
                return Err(Error::new(input.pos, "offset_of requires a struct with a fixed native layout"));
            };
            fields.iter().position(|(name, _)| name == field)
                .ok_or_else(|| Error::new(args[1].pos, format!("unknown field {field}")))? as u64
        } else {
            0
        };
        drop(types);
        Ok(l.value(op, [u64::from(id).into(), field_index.into(), 0.into()], "", Ty::Scalar(U64)))
    }

    pub(super) fn read_input(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        args: &[Expr],
        expected: Option<&Ty>,
        pos: Pos,
        count: usize,
    ) -> Result<Value> {
        let [
            Expr {
                kind: E::Text(prompt),
                ..
            },
        ] = args
        else {
            return Err(Error::new(
                pos,
                "input expects a string literal with one {{}} per input",
            ));
        };
        if prompt.template_only {
            return Err(Error::new(pos, "input expects a plain string with one {{}} per input"));
        }
        let parts: Vec<_> = prompt.text.split("{{}}").collect();
        let have = parts.len() - 1;
        if have != count {
            return Err(Error::new(
                pos,
                format!("input format needs {count} input positions, found {have}"),
            ));
        }
        let list = Ty::Array(Box::new(STR_T), None);
        let mut prompt = l.value(
            EMPTY,
            [u64::MAX.into(), 0.into(), 0.into()],
            "",
            list.clone(),
        );
        for segment in parts {
            let value = self.literal(l, env, STR_T, segment, pos)?;
            prompt = l.value(PUSH, [prompt.arg, value.arg, 0.into()], "", list.clone());
        }
        let ty = if count == 1 {
            STR_T
        } else {
            Ty::Array(Box::new(STR_T), None)
        };
        let v = l.value(INPUT, [prompt.arg, (count as u64).into(), 0.into()], "", ty);
        if let Some(t) = expected {
            self.convert(l, env, v, t, pos, true)
        } else {
            Ok(v)
        }
    }

    fn formatted_call(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        name: &str,
        args: &[Expr],
        pos: Pos,
    ) -> Result<Value> {
        let newline = name == "println";
        let print = name != "format";
        if newline && args.is_empty() {
            return Ok(l.value(PRINT_LITERAL, [0.into(); 3], "\n", Ty::Void));
        }
        let [argument] = args else {
            let count = if newline { "zero or one" } else { "one" };
            return Err(Error::new(pos, format!("{name} expects {count} format string")));
        };
        let mut argument = argument;
        while let E::Group(inner) = &argument.kind {
            argument = inner;
        }
        let raw = if let E::Text(text) = &argument.kind {
            let parts = pieces(text, argument.pos)?;
            let constant = parts.iter().map(|part| match part {
                Piece::Text(text) => Some(text.as_str()),
                Piece::Input => Some("{}"),
                Piece::Field(..) => None,
            }).collect::<Option<String>>();
            if let Some(mut text) = constant {
                if !print {
                    return self.literal(l, env, STR_T, &text, pos);
                }
                if newline {
                    text.push('\n');
                }
                return Ok(l.value(PRINT_LITERAL, [0.into(); 3], text, Ty::Void));
            }
            self.template(l, env, &parts, argument.pos)?
        } else {
            self.expression(l, env, argument, Some(&STR_T))?
        };
        if raw.ty != STR_T {
            return Err(Error::new(pos, format!("{name} expects a format string")));
        }
        if print {
            Ok(l.value(PRINT, [raw.arg, u64::from(newline).into(), 0.into()], "", Ty::Void))
        } else {
            Ok(raw)
        }
    }

    fn template(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        parts: &[Piece],
        pos: Pos,
    ) -> Result<Value> {
        let mut result = None;
        for part in parts {
            let part = match part {
                Piece::Text(text) => self.literal(l, env, STR_T, text, pos)?,
                Piece::Input => self.literal(l, env, STR_T, "{}", pos)?,
                Piece::Field(expr, format) => {
                    let value = self.expression(l, env, expr, None)?;
                    if value.ty == Ty::Void {
                        return Err(Error::new(expr.pos, "cannot format a procedure"));
                    }
                    if matches!(value.ty, Ty::Record(..)) && format != "?" {
                        return Err(Error::new(
                            expr.pos,
                            "use :? or call to_str() to format a struct",
                        ));
                    }
                    if !format.is_empty()
                        && format != "?"
                        && !(value.ty.numeric()
                            && format
                                .strip_prefix('.')
                                .and_then(|f| f.strip_suffix('r'))
                                .and_then(|n| n.parse::<u32>().ok())
                                .is_some_and(|n| n <= 10_000))
                    {
                        return Err(Error::new(
                            expr.pos,
                            format!("unsupported format specifier {format:?}"),
                        ));
                    }
                    let op = if fixed_integer(value.ty.code())
                        && matches!(format.as_str(), "" | "?")
                    {
                        FORMAT_FIXED
                    } else if native_real(value.ty.code()) {
                        FORMAT_REAL
                    } else if value.ty.code() == INTEGER && matches!(format.as_str(), "" | "?") {
                        FORMAT_INTEGER
                    } else if matches!(&value.ty, Ty::Array(elem, _) if fixed_integer(elem.code()))
                    {
                        FORMAT_FIXED_ARRAY
                    } else if matches!(value.ty.code(), STR | CHAR | BOOL | NULL) {
                        FORMAT_SCALAR
                    } else {
                        FORMAT
                    };
                    l.value(op, [value.arg, 0.into(), 0.into()], format, STR_T)
                }
            };
            result = Some(if let Some(old) = result {
                self.binary(l, env, "+", old, part, None, pos)?
            } else {
                part
            });
        }
        if let Some(result) = result {
            Ok(result)
        } else {
            self.literal(l, env, STR_T, "", pos)
        }
    }
}

fn member_root(mut expr: &Expr) -> Option<&str> {
    while let E::Field(parent, _) = &expr.kind {
        expr = parent;
    }
    match &expr.kind {
        E::Name(name) => Some(name),
        _ => None,
    }
}

pub(super) fn access_path(expr: &Expr) -> Option<Vec<String>> {
    let mut expr = expr;
    let mut path = Vec::new();
    while let E::Field(parent, member) = &expr.kind {
        path.push(member.clone());
        expr = parent;
    }
    let E::Name(root) = &expr.kind else {
        return None;
    };
    path.push(root.clone());
    path.reverse();
    Some(path)
}

pub(super) fn namespace_root(env: &Scope, root: &str) -> bool {
    !env.macro_args.contains_key(root)
        && matches!(env.names.get(root), None | Some(NameSource::Import))
}

pub(super) fn expand_path(env: &Scope, path: &[String]) -> Vec<String> {
    if let Some(parts) = path
        .first()
        .filter(|head| env.names.get(*head) == Some(&NameSource::Import))
        .and_then(|head| env.imports.get(head))
    {
        parts.iter().chain(&path[1..]).cloned().collect()
    } else {
        path.to_vec()
    }
}

pub(super) fn check_static_bound(e: &Expr, bound: Option<usize>) -> Result<()> {
    if let Some(limit) = bound
        && let E::Number(n) = &e.kind
        && let Ok(n) = n.parse::<usize>()
        && n >= limit
    {
        return Err(Error::new(
            e.pos,
            format!("index {n} is outside [0, {limit})"),
        ));
    }
    Ok(())
}

pub(super) fn shape_differs(a: &Ty, b: &Ty) -> bool {
    match (a, b) {
        (Ty::Record(name, _, Some(x)), Ty::Record(other, _, Some(y))) if name == other => {
            x.keys().ne(y.keys())
                || x.iter()
                    .any(|(n, t)| y.get(n).is_some_and(|u| shape_differs(t, u)))
        }
        (Ty::Array(a, _), Ty::Array(b, _)) => shape_differs(a, b),
        _ => false,
    }
}

pub(super) fn promote_fixed(left: u32, right: u32) -> u32 {
    if !fixed_integer(left) || !fixed_integer(right) {
        let (a, signed_a) = integer_width(left).unwrap();
        let (b, signed_b) = integer_width(right).unwrap();
        let (kind, width) = match (signed_a, signed_b) {
            (false, false) => (WidthKind::Unsigned, a.max(b)),
            (true, true) => (WidthKind::Signed, a.max(b)),
            (true, false) => (WidthKind::Signed, a.max(b + 1)),
            (false, true) => (WidthKind::Signed, (a + 1).max(b)),
        };
        return width_type(kind, width).unwrap_or(INTEGER);
    }
    let rank = |ty| if ty <= I128 { ty - I8 } else { ty - U8 };
    let (a, b) = (rank(left), rank(right));
    match (left <= I128, right <= I128) {
        (true, true) => I8 + a.max(b),
        (false, false) => U8 + a.max(b),
        (true, false) if b < 4 => I8 + a.max(b + 1),
        (false, true) if a < 4 => I8 + b.max(a + 1),
        _ => INTEGER,
    }
}

fn binary_operand_hint(expr: &Expr, hint: Option<&Ty>, comparing: bool) -> Option<Ty> {
    let mut inner = expr;
    let mut negative = false;
    let raw = loop {
        match &inner.kind {
            E::Group(e) => inner = e,
            E::Unary(op, e) if op == "-" || op == "+" => {
                negative ^= op == "-";
                inner = e;
            }
            E::Number(raw) if matches!(validate_number(raw, inner.pos), Ok(false)) => break raw,
            _ => return hint.cloned(),
        }
    };
    let preferred = if let Some(hint) = hint {
        if fixed_integer(hint.code()) {
            hint.code()
        } else if let Some((width, signed)) = integer_width(hint.code()) {
            if crate::literal::radix(raw).is_ok_and(|(digits, radix)| {
                fits_width_literal(digits, radix, negative, width, signed)
            }) {
                return Some(hint.clone());
            }
            I32
        } else if !comparing || hint.integer() || bounded_decimal(hint.code()) {
            return Some(hint.clone());
        } else {
            I32
        }
    } else {
        I32
    };
    let (digits, radix) =
        syntax::radix_literal(raw).unwrap_or_else(|| match raw.as_bytes().get(..2) {
            Some(b"0b" | b"0B") => (&raw[2..], 2),
            Some(b"0o" | b"0O") => (&raw[2..], 8),
            Some(b"0x" | b"0X") => (&raw[2..], 16),
            _ => (raw, 10),
        });
    let Ok(magnitude) = u128::from_str_radix(digits, radix) else {
        return Some(Ty::Scalar(INTEGER));
    };
    let fits = |code| {
        if code <= I128 {
            let limit = 1u128 << ((8u32 << (code - I8)) - 1);
            magnitude < limit || negative && magnitude == limit
        } else {
            !negative && magnitude <= u128::MAX >> (128 - (8u32 << (code - U8)))
        }
    };
    if fits(preferred) {
        return Some(Ty::Scalar(preferred));
    }
    let code = (I32..=I128)
        .chain(std::iter::once(U128))
        .find(|&ty| fits(ty))
        .unwrap_or(INTEGER);
    Some(Ty::Scalar(code))
}

fn dotted_radix(expr: &Expr) -> Option<String> {
    let E::Field(value, field) = &expr.kind else {
        return None;
    };
    let E::Name(root) = &value.kind else {
        return None;
    };
    let (_, radix) = field.rsplit_once('_')?;
    if !radix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let raw = format!("{root}.{field}");
    syntax::radix_literal(&raw)?;
    Some(raw)
}

fn literal_syntax(e: &Expr) -> bool {
    match &e.kind {
        E::Group(inner) | E::Unary(_, inner) => literal_syntax(inner),
        E::Number(_) => true,
        E::Field(..) => dotted_radix(e).is_some(),
        _ => false,
    }
}

fn real_literal_syntax(e: &Expr) -> bool {
    match &e.kind {
        E::Group(inner) => real_literal_syntax(inner),
        E::Unary(op, inner) if matches!(op.as_str(), "+" | "-") => real_literal_syntax(inner),
        E::Number(raw) => {
            let body = number_suffix(raw).map_or(raw.as_str(), |(body, _)| body);
            matches!(validate_number(body, e.pos), Ok(true))
        }
        E::Field(..) => dotted_radix(e).is_some(),
        _ => false,
    }
}

/// The narrowest signed integer type that holds an integer literal, so a plain
/// literal stays `int` (i32) until it needs more room.
fn integer_literal_type(text: &str) -> Option<u32> {
    let (digits, radix) = if let Some(rest) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))
    {
        (rest, 16)
    } else if let Some(rest) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
        (rest, 2)
    } else if let Some(rest) = text.strip_prefix("0o").or_else(|| text.strip_prefix("0O")) {
        (rest, 8)
    } else {
        (text, 10)
    };
    let value = u128::from_str_radix(digits, radix).ok()?;
    Some(if value <= i32::MAX as u128 {
        I32
    } else if value <= i64::MAX as u128 {
        I64
    } else {
        I128
    })
}

fn numeric_type_tree(ty: &Ty) -> bool {
    match ty {
        Ty::Array(element, _) => numeric_type_tree(element),
        _ => ty.numeric(),
    }
}

fn fits_factor32_literal(expr: &Expr) -> bool {
    match &expr.kind {
        E::Group(inner) => fits_factor32_literal(inner),
        E::Unary(op, inner) if op == "-" => fits_factor32_literal(inner),
        E::Number(text) => integer_literal_type(text) == Some(I32),
        _ => false,
    }
}

/// Splits a trailing type suffix such as the `u8` in `1000u8` or the `r32` in
/// `3.14r32`. The suffix is part of the literal token, so the numeric body is
/// what the value parser sees.
pub(super) fn number_suffix(raw: &str) -> Option<(&str, Ty)> {
    const SUFFIXES: [(&str, u32); 18] = [
        ("u16", U16),
        ("u32", U32),
        ("u64", U64),
        ("u128", U128),
        ("i16", I16),
        ("i32", I32),
        ("i64", I64),
        ("i128", I128),
        ("u8", U8),
        ("i8", I8),
        ("r32", R32),
        ("r64", R64),
        ("r128", R128),
        ("d128", D128),
        ("d64", D64),
        ("d32", D32),
        ("d16", D16),
        ("d8", D8),
    ];
    for (text, code) in SUFFIXES {
        if let Some(body) = raw.strip_suffix(text)
            && body.chars().any(|c| c.is_ascii_digit())
            && !body.ends_with(['e', 'E'])
            && (!bounded_decimal(code) || body.bytes().all(|ch| ch.is_ascii_digit() || ch == b'.'))
        {
            return Some((body, Ty::Scalar(code)));
        }
    }
    None
}

pub(super) fn validate_number(raw: &str, pos: Pos) -> Result<bool> {
    let raw = number_suffix(raw).map_or(raw, |(body, _)| body);
    let bad = || Error::new(pos, format!("invalid numeric literal {raw}"));
    if raw.contains('_') {
        let (body, _) = syntax::radix_literal(raw).ok_or_else(bad)?;
        return Ok(body.contains('.'));
    }
    for (prefix, base) in [("0b", 2), ("0o", 8), ("0x", 16)] {
        if raw.to_ascii_lowercase().starts_with(prefix) {
            let raw = &raw[2..];
            if raw.chars().filter(|c| *c == '.').count() > 1
                || !raw.chars().any(|c| c.is_digit(base))
                || !raw.chars().all(|c| c == '.' || c.is_digit(base))
            {
                return Err(bad());
            }
            return Ok(raw.contains('.'));
        }
    }
    let (base, exp) = raw
        .split_once(['e', 'E'])
        .map_or((raw, None), |(a, b)| (a, Some(b)));
    if base.chars().filter(|c| *c == '.').count() > 1
        || !base.chars().any(|c| c.is_ascii_digit())
        || !base.chars().all(|c| c == '.' || c.is_ascii_digit())
        || exp.is_some_and(|e| {
            e.parse::<i32>()
                .ok()
                .is_none_or(|x| x.unsigned_abs() > 100_000)
        })
    {
        return Err(bad());
    }
    Ok(base.contains('.') || exp.is_some())
}

pub(super) fn cli_literal(expr: &Expr) -> Result<bool> {
    match &expr.kind {
        E::Group(inner) => cli_literal(inner),
        E::Number(_) | E::Bool(_) | E::Char(_) => Ok(true),
        E::Field(..) => Ok(dotted_radix(expr).is_some()),
        E::Unary(op, value) if matches!(op.as_str(), "+" | "-") => Ok(literal_syntax(value)),
        E::Text(text) => Ok(!text.template_only),
        _ => Ok(false),
    }
}

fn pieces(text: &syntax::TextLiteral, pos: Pos) -> Result<Vec<Piece>> {
    let (offsets, source): (Vec<_>, Vec<_>) = text.text.char_indices().unzip();
    let mut parts = vec![];
    let mut literal = String::new();
    let mut i = 0;
    while i < source.len() {
        match source[i] {
            '{' if source.get(i..i + 4) == Some(&['{', '{', '}', '}']) => {
                if !literal.is_empty() {
                    parts.push(Piece::Text(std::mem::take(&mut literal)));
                }
                parts.push(Piece::Input);
                i += 4;
                continue;
            }
            c @ ('{' | '}') if source.get(i + 1).copied() == Some(c) => {
                literal.push(c);
                i += 2;
                continue;
            }
            '{' => {
                let expression_pos = text.interpolation_start(offsets[i]).unwrap_or(pos);
                if !literal.is_empty() {
                    parts.push(Piece::Text(std::mem::take(&mut literal)));
                }
                let start = i + 1;
                i = start;
                let mut depth = 0_i32;
                let mut format = None;
                let mut quote = None;
                while let Some(&c) = source.get(i) {
                    if let Some(end) = quote {
                        if c == '\\' {
                            i += 2;
                            continue;
                        }
                        if c == end {
                            quote = None;
                        }
                    } else {
                        match c {
                            '"' | '\'' => quote = Some(c),
                            '}' if depth == 0 => break,
                            '{' | '[' | '(' => depth += 1,
                            '}' | ']' | ')' => depth -= 1,
                            ':' if depth == 0 && format.is_none() => format = Some(i),
                            _ => {}
                        }
                    }
                    i += 1;
                }
                if i >= source.len() {
                    return Err(Error::new(pos, "unterminated interpolation"));
                }
                let raw = source[start..format.unwrap_or(i)]
                    .iter()
                    .collect::<String>();
                let suffix = format.map_or_else(String::new, |f| source[f + 1..i].iter().collect());
                parts.push(Piece::Field(
                    parser::parse_expression(&raw, expression_pos)?,
                    suffix,
                ));
            }
            '}' => return Err(Error::new(pos, "unmatched } in format string")),
            c => literal.push(c),
        }
        i += 1;
    }
    if !literal.is_empty() {
        parts.push(Piece::Text(literal));
    }
    Ok(parts)
}

/// The type named by an explicit literal annotation (`1u8`) inside an
/// expression, looking through parentheses and unary operators. An explicit
/// `as` cast is a conversion, not an annotation.
fn tagged_type(e: &Expr) -> Option<Ty> {
    match &e.kind {
        E::Number(raw) => number_suffix(raw).map(|(_, ty)| ty),
        E::Group(inner) => tagged_type(inner),
        E::Unary(_, inner) => tagged_type(inner),
        _ => None,
    }
}
