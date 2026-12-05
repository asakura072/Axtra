use super::*;
use crate::ast::ExprKind as E;

const EXPR_T: Ty = Ty::Scalar(MATH_EXPR);

impl Compiler {
    fn symbolic_arguments(
        &mut self, l: &mut Lower, env: &mut Scope, args: &[Expr], only_text: bool,
    ) -> Result<(Arg, bool)> {
        if args.is_empty() {
            return Ok((0.into(), true));
        }
        let list = l.value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", ANY_T);
        let mut numeric = true;
        for argument in args {
            let value = self.expression(l, env, argument, None)?;
            if value.ty != STR_T && (only_text || value.ty != EXPR_T && !value.ty.numeric()) {
                return Err(Error::new(argument.pos, if only_text {
                    "expected a symbolic variable name as str"
                } else {
                    "expected a number, symbol name or Expr"
                }));
            }
            numeric &= value.ty.numeric();
            l.value(ARRAY_APPEND, [list.arg, value.arg, 0.into()], "", Ty::Void);
        }
        Ok((list.arg, numeric))
    }

    pub(super) fn symbolic_new(&mut self, l: &mut Lower, env: &mut Scope, args: &[Expr], pos: Pos) -> Result<Value> {
        let (source, names) = args.split_first().ok_or_else(|| Error::new(pos, "an Expr declaration needs a formula"))?;
        let value = self.expression(l, env, source, Some(&STR_T))?;
        let value = self.convert(l, env, value, &STR_T, source.pos, false)?;
        let (params, _) = self.symbolic_arguments(l, env, names, true)?;
        Ok(emit_symbolic_formula(l, value.arg, source, params, names))
    }

    pub(super) fn symbolic_apply(&mut self, l: &mut Lower, env: &mut Scope, expression: Value, args: &[Expr], pos: Pos) -> Result<Value> {
        if args.iter().any(|arg| matches!(arg.kind, ast::ExprKind::NamedArgument(..))) {
            return Err(Error::new(pos, "pass Expr arguments in the declared variable order"));
        }
        let (substitutions, numeric) = self.symbolic_arguments(l, env, args, false)?;
        let operands = [expression.arg, substitutions, 0.into()];
        if expression.is_polynomial() && numeric {
            return Ok(l.value(SYMBOL_POLYNOMIAL_CALL, operands, "", EXPR_T).polynomial());
        }
        Ok(l.value(SYMBOL_CALL, operands, "", EXPR_T))
    }

    pub(super) fn symbolic_binary(&self, l: &mut Lower, op: &str, a: Value, b: Value, pos: Pos) -> Result<Value> {
        let comparison = matches!(op, "==" | "!=");
        if !(comparison || matches!(op, "+" | "-" | "*" | "/" | "**"))
            || [&a.ty, &b.ty].into_iter().any(|ty| *ty != EXPR_T && !ty.numeric())
        {
            return Err(Error::new(pos, format!("{op} is not defined for these symbolic operands")));
        }
        let exact = |value: &Value| value.is_polynomial() || value.ty.numeric();
        if exact(&a) && exact(&b) {
            let operands = [a.arg, b.arg, 0.into()];
            if comparison {
                let operands = [a.arg, b.arg, u64::from(op == "!=").into()];
                return Ok(l.value(SYMBOL_POLYNOMIAL_EQUAL, operands, "", BOOL_T));
            }
            if matches!(op, "+" | "-") {
                return Ok(l.value(SYMBOL_POLYNOMIAL_BINARY, operands, op, EXPR_T).polynomial());
            }
            if op == "*" && (a.ty.numeric() || b.ty.numeric()) {
                let operands = if a.ty.numeric() { [b.arg, a.arg, 0.into()] } else { operands };
                return Ok(l.value(SYMBOL_POLYNOMIAL_SCALE, operands, "", EXPR_T).polynomial());
            }
        }
        Ok(l.value(SYMBOL_BINARY, [a.arg, b.arg, 0.into()], op, if comparison { BOOL_T } else { EXPR_T }))
    }

    pub(super) fn symbolic_function(
        &mut self, l: &mut Lower, env: &mut Scope, name: &str, op: u32, args: &[Expr], pos: Pos,
    ) -> Result<Value> {
        let (f, params) = args.split_first().ok_or_else(|| Error::new(pos, format!("{name} requires an Expr")))?;
        let f_value = self.expression(l, env, f, Some(&EXPR_T))?;
        if f_value.ty != EXPR_T {
            return Err(Error::new(f.pos, format!("{name} requires an Expr")));
        }
        let valid = match op {
            SYMBOL_DIFF | SYMBOL_SOLVE | SYMBOL_FACTOR => params.len() <= 1,
            SYMBOL_LIMIT => (1..=3).contains(&params.len()),
            SYMBOL_SERIES => (2..=3).contains(&params.len()),
            SYMBOL_INTEGRATE => true,
            _ => unreachable!(),
        };
        if !valid {
            return Err(Error::new(pos, format!("wrong number of arguments to {name}")));
        }
        let (params, _) = self.symbolic_arguments(l, env, params, matches!(op, SYMBOL_DIFF | SYMBOL_SOLVE | SYMBOL_FACTOR))?;
        let result = if op == SYMBOL_SOLVE { Ty::Array(Box::new(EXPR_T), None) } else { EXPR_T };
        let operands = [f_value.arg, params, 0.into()];
        if op == SYMBOL_DIFF && f_value.is_polynomial() {
            return Ok(l.value(SYMBOL_POLYNOMIAL_DIFF, operands, "", result).polynomial());
        }
        Ok(l.value(op, operands, "", result))
    }
}

pub(super) fn emit_symbolic_formula(l: &mut Lower, text: Arg, source: &Expr, params: Arg, names: &[Expr]) -> Value {
    let operands = [text, params, 0.into()];
    let polynomial = literal_text(source).is_some_and(|formula| {
        let names = names.iter().map(|name| literal_text(name).map(str::to_owned)).collect::<Option<Vec<_>>>();
        names.is_some_and(|names| {
            symplex::parse::ExpandedPolynomial::parse(&crate::formula::normalize(formula, &names)).is_some()
        })
    });
    if polynomial {
        l.value(SYMBOL_POLYNOMIAL_NEW, operands, "", EXPR_T).polynomial()
    } else {
        l.value(SYMBOL_NEW, operands, "", EXPR_T)
    }
}

fn literal_text(expression: &Expr) -> Option<&str> {
    match &expression.kind {
        E::Text(text) if !text.template_only => Some(&text.text),
        E::Group(inner) => literal_text(inner),
        _ => None,
    }
}
