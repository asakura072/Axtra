use super::expr::check_static_bound;
use super::*;
use crate::ast::ExprKind as E;

impl Compiler {
    pub(super) fn address_type(&self, signed: bool) -> Ty {
        Ty::Scalar(match (self.pointer_bits, signed) {
            (64, true) => I64,
            (64, false) => U8 + 3,
            (_, true) => I32,
            (_, false) => U8 + 2,
        })
    }

    fn require_unsafe(&self, env: &Scope, pos: Pos) -> Result<()> {
        if env.unsafe_allowed {
            Ok(())
        } else {
            Err(Error::new(
                pos,
                "pointer operation requires an unsafe block",
            ))
        }
    }

    fn native_type(&self, ty: &Ty, pos: Pos) -> Result<u32> {
        match ty {
            Ty::Scalar(code @ (I8..=U128 | R32 | R64 | BOOL | CHAR)) => Ok(*code),
            Ty::Pointer(_) => Ok(NATIVE_POINTER),
            Ty::System(kind) => self.native_type(&kind.representation(self), pos),
            _ => Err(Error::new(
                pos,
                format!("{} has no native pointer layout", ty.describe()),
            )),
        }
    }

    pub(super) fn pointee<'a>(&self, env: &Scope, ty: &'a Ty, pos: Pos) -> Result<&'a Ty> {
        self.require_unsafe(env, pos)?;
        if let Ty::Pointer(inner) = ty {
            Ok(inner)
        } else {
            Err(Error::new(pos, "expected a pointer"))
        }
    }

    pub(super) fn address_of(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        expr: &Expr,
    ) -> Result<Value> {
        let mut root = expr;
        let mut path = Vec::new();
        loop {
            match &root.kind {
                E::Group(inner) => root = inner,
                E::Field(inner, name) => {
                    path.push((Some(name.as_str()), None));
                    root = inner;
                }
                E::Index(inner, index) => {
                    if path.is_empty()
                        && matches!(self.obvious_type(env, inner), Some(Ty::Pointer(_)))
                    {
                        let pointer = self.expression(l, env, inner, None)?;
                        return self.pointer_index(l, env, pointer, index, root.pos);
                    }
                    path.push((None, Some(index.as_ref())));
                    root = inner;
                }
                E::Unary(op, inner) if op == "*" && path.is_empty() => {
                    let value = self.expression(l, env, inner, None)?;
                    self.pointee(env, &value.ty, root.pos)?;
                    return Ok(value);
                }
                _ => break,
            }
        }
        let E::Name(name) = &root.kind else {
            return Err(Error::new(
                expr.pos,
                "address needs a variable, field or element",
            ));
        };
        let var = env
            .vars
            .get(name)
            .cloned()
            .ok_or_else(|| Error::new(root.pos, format!("unknown variable {name}")))?;
        if var.binding != Binding::Var {
            return Err(Error::new(
                root.pos,
                format!("cannot take a writable address of immutable {name}"),
            ));
        }
        let mut ty = self.expression(l, env, root, None)?.ty;
        let mut indices = Arg::Const(0);
        let mut selectors = String::new();
        for (field, index) in path.into_iter().rev() {
            if let Some(field) = field {
                ty = self.field(&ty, field, expr.pos, false)?;
                selectors.push('.');
                selectors.push_str(field);
            } else if let Some(index) = index {
                if let Ty::Array(elem, bound) = ty {
                    check_static_bound(index, bound)?;
                    ty = *elem;
                } else {
                    return Err(Error::new(index.pos, "address indexing requires an array"));
                }
                if matches!(indices, Arg::Const(0)) {
                    indices = l
                        .value(EMPTY, [u64::MAX.into(), 0.into(), 0.into()], "", Ty::Void)
                        .arg;
                }
                let index = self.index_expr(l, env, index)?;
                indices = l
                    .value(PUSH, [indices, index.arg, 0.into()], "", Ty::Void)
                    .arg;
                selectors.push_str(".#");
            }
        }
        let native = self.native_type(&ty, expr.pos)?;
        Ok(l.value(
            ADDRESS,
            [
                Arg::Frame(var.slot),
                (var.slot.index as u64).into(),
                indices,
            ],
            format!("{native}{selectors}"),
            Ty::Pointer(Box::new(ty)),
        ))
    }

    pub(super) fn pointer_load(
        &self,
        l: &mut Lower,
        pointer: Value,
        ty: Ty,
        pos: Pos,
    ) -> Result<Value> {
        let native = self.native_type(&ty, pos)?;
        Ok(l.value(
            PTR_LOAD,
            [pointer.arg, u64::from(native).into(), 0.into()],
            "",
            ty,
        ))
    }

    pub(super) fn pointer_store(
        &self,
        l: &mut Lower,
        pointer: Value,
        value: Value,
        pos: Pos,
    ) -> Result<()> {
        let native = self.native_type(&value.ty, pos)?;
        l.value(
            PTR_STORE,
            [pointer.arg, u64::from(native).into(), value.arg],
            "",
            Ty::Void,
        );
        Ok(())
    }

    pub(super) fn pointer_index(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        pointer: Value,
        index: &Expr,
        pos: Pos,
    ) -> Result<Value> {
        let offset = self.expression(l, env, index, Some(&self.address_type(true)))?;
        self.pointer_binary(l, env, "+", pointer, offset, pos)
    }

    pub(super) fn pointer_binary(
        &self,
        l: &mut Lower,
        env: &Scope,
        op: &str,
        a: Value,
        b: Value,
        pos: Pos,
    ) -> Result<Value> {
        if matches!(op, "==" | "!=")
            && (a.ty.nominal() == b.ty.nominal() || a.ty == NULL_T || b.ty == NULL_T)
        {
            return Ok(l.value(
                PTR_COMPARE,
                [a.arg, b.arg, u64::from(op == "!=").into()],
                "",
                BOOL_T,
            ));
        }
        if matches!(op, "==" | "!=" | "<" | "<=" | ">" | ">=") {
            return Err(Error::new(
                pos,
                "pointers can only compare equal or unequal with the same type or null",
            ));
        }
        let inner = self.pointee(env, &a.ty, pos)?;
        let native = self.native_type(inner, pos)?;
        if op == "-" && a.ty.nominal() == b.ty.nominal() {
            return Ok(l.value(
                PTR_DISTANCE,
                [a.arg, b.arg, u64::from(native).into()],
                "",
                self.address_type(true),
            ));
        }
        if matches!(op, "+" | "-") && b.ty.integer() {
            return Ok(l.value(
                PTR_OFFSET,
                [a.arg, b.arg, u64::from(native).into()],
                op,
                a.ty,
            ));
        }
        Err(Error::new(pos, "invalid pointer operands"))
    }

    pub(super) fn pointer_cast(
        &self,
        l: &mut Lower,
        env: &Scope,
        value: Value,
        ty: Ty,
        pos: Pos,
    ) -> Result<Value> {
        self.require_unsafe(env, pos)?;
        let native = match (&value.ty, &ty) {
            (Ty::Pointer(_), Ty::Pointer(_)) => return Ok(Value::new(value.arg, ty)),
            (Ty::Pointer(_), _)
                if ty == self.address_type(false) || ty == self.address_type(true) =>
            {
                ty.code()
            }
            (_, Ty::Pointer(_))
                if value.ty == self.address_type(false) || value.ty == self.address_type(true) =>
            {
                NATIVE_POINTER
            }
            _ => {
                return Err(Error::new(
                    pos,
                    "pointer casts require another pointer or a pointer-width integer",
                ));
            }
        };
        Ok(l.value(
            PTR_CAST,
            [value.arg, u64::from(native).into(), 0.into()],
            "",
            ty,
        ))
    }
}
