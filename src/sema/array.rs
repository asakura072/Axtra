use super::expr::{check_static_bound, shape_differs};
use super::stmt::Step;
use super::*;
use crate::ast::ExprKind as E;

pub(super) fn operation(path: &[String]) -> Option<u32> {
    let name = match path {
        [name] => name,
        [module, name] if module == "array" => name,
        [root, module, name] if root == "std" && module == "array" => name,
        _ => return None,
    };
    Some(match name.as_str() {
        "insert" => ARRAY_INSERT,
        "remove" => ARRAY_REMOVE,
        "swap" => ARRAY_SWAP,
        "sort" => ARRAY_SORT,
        _ => return None,
    })
}

impl Compiler {
    pub(super) fn array_remove_args(&self, env: &Scope, args: &[Expr]) -> bool {
        if args.iter().any(|arg| {
            matches!(&arg.kind, E::NamedArgument(name, _) if matches!(name.as_str(), "items" | "index"))
        }) {
            return true;
        }
        args.iter()
            .find(|arg| !matches!(arg.kind, E::NamedArgument(..)))
            .is_some_and(|arg| matches!(self.obvious_type(env, arg), Some(Ty::Array(..))))
    }

    pub(super) fn array_call(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        op: u32,
        args: &[Expr],
        pos: Pos,
    ) -> Result<Value> {
        let (name, params): (_, &[_]) = match op {
            ARRAY_INSERT => ("insert", &["items", "index", "value"]),
            ARRAY_REMOVE => ("remove", &["items", "index"]),
            ARRAY_SWAP => ("swap", &["items", "i", "j"]),
            ARRAY_SORT => ("sort", &["items"]),
            _ => unreachable!(),
        };
        let supplied = bind_arguments(name, params, args)?;
        if let Some((_, missing)) = params
            .iter()
            .enumerate()
            .find(|(index, _)| !supplied.iter().any(|(arg, _)| arg == index))
        {
            return Err(Error::new(
                pos,
                format!("missing required parameter {missing}"),
            ));
        }
        let items = supplied.iter().find(|(index, _)| *index == 0).unwrap().1;
        let mut operands = [0.into(); 3];
        let mut array = None;
        let mut destination = None;
        let mut inserted = None;
        for (index, expr) in supplied {
            let value = match (op, index) {
                (ARRAY_SORT, 0) => self.expression(l, env, expr, None)?,
                (_, 0) => {
                    let (slot, steps, value) = self.array_place(l, env, expr, name)?;
                    destination = Some((slot, steps));
                    value
                }
                (ARRAY_INSERT, 2) => {
                    let ty = array.as_ref().map_or_else(
                        || self.obvious_type(env, items),
                        |value: &Value| Some(value.ty.clone()),
                    );
                    let element = match &ty {
                        Some(Ty::Array(element, _)) => Some(element.as_ref()),
                        _ => None,
                    };
                    inserted = Some((expr.pos, self.expression(l, env, expr, element)?));
                    continue;
                }
                _ => self.index_expr(l, env, expr)?,
            };
            operands[index] = value.arg;
            if index == 0 {
                array = Some(value);
            }
        }
        let array = array.unwrap();
        let Ty::Array(element, bound) = &array.ty else {
            return Err(Error::new(items.pos, format!("{name} expects an array")));
        };
        if matches!(op, ARRAY_INSERT | ARRAY_REMOVE) && bound.is_some() {
            return Err(Error::new(
                items.pos,
                format!("{name} requires a dynamic array"),
            ));
        }
        if op == ARRAY_SORT {
            if !element.numeric() && !matches!(element.code(), ANY | STR | CHAR | BOOL)
                || !matches!(element.as_ref(), Ty::Scalar(_))
            {
                return Err(Error::new(
                    items.pos,
                    "sort requires orderable scalar elements",
                ));
            }
            let value = l.value(op, operands, "", array.ty);
            return Ok(Value::fresh(value.arg, value.ty));
        }
        if let Some((position, value)) = inserted {
            let value = self.convert(l, env, value, element, position, false)?;
            if shape_differs(element, &value.ty) {
                return Err(Error::new(
                    position,
                    "array elements must have identical optional field presence",
                ));
            }
            operands[2] = value.arg;
        }
        let (slot, steps) = destination.unwrap();
        if op == ARRAY_REMOVE {
            let removed = l.value(op, operands, "", *element.clone());
            self.store_assignment_path(l, slot, steps, array, pos)?;
            Ok(removed)
        } else {
            let updated = l.value(op, operands, "", array.ty);
            self.store_assignment_path(l, slot, steps, updated, pos)?;
            Ok(Value::void())
        }
    }

    fn array_place(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        expr: &Expr,
        operation: &str,
    ) -> Result<(Slot, Vec<Step>, Value)> {
        let mut root = expr;
        let mut parts = vec![];
        loop {
            match &root.kind {
                E::Group(inner) => root = inner,
                E::Field(inner, _) | E::Index(inner, _) => {
                    parts.push(root);
                    root = inner;
                }
                _ => break,
            }
        }
        let E::Name(name) = &root.kind else {
            return Err(Error::new(
                expr.pos,
                format!("{operation} requires a writable array"),
            ));
        };
        let variable = env
            .vars
            .get(name)
            .filter(|_| env.names.get(name) == Some(&NameSource::Value))
            .ok_or_else(|| {
                Error::new(root.pos, format!("{operation} requires a writable array"))
            })?;
        if variable.binding != Binding::Var {
            return Err(Error::new(root.pos, format!("{name} is immutable")));
        }
        let slot = variable.slot;
        let root_value = self.expression(l, env, root, None)?;
        // Keep the initial handle for writeback, including when a native slot
        // or an addressed variable is boxed while reading it.
        let snapshot = l.temp();
        l.set(snapshot, root_value.arg);
        let mut value = Value::new(snapshot, root_value.ty);
        let mut steps = vec![];
        for part in parts.into_iter().rev() {
            let parent = value;
            match &part.kind {
                E::Field(_, field) => {
                    let ty = self.field(&parent.ty, field, part.pos, false)?;
                    value = l.value(FIELD, [parent.arg, 0.into(), 0.into()], field, ty);
                    steps.push(Step::Field {
                        parent,
                        name: field.clone(),
                        optional: false,
                    });
                }
                E::Index(_, index) => {
                    let Ty::Array(element, bound) = &parent.ty else {
                        return Err(Error::new(part.pos, "indexing requires an array"));
                    };
                    check_static_bound(index, *bound)?;
                    let element = *element.clone();
                    let index = self.index_expr(l, env, index)?;
                    let op = if fixed_integer(index.ty.code()) {
                        INDEX_FIXED
                    } else {
                        INDEX
                    };
                    value = l.value(op, [parent.arg, index.arg, 0.into()], "", element.clone());
                    steps.push(Step::Index {
                        parent,
                        index,
                        element,
                    });
                }
                _ => unreachable!(),
            }
        }
        Ok((slot, steps, value))
    }
}
