use super::expr::{check_static_bound, expand_path, shape_differs, validate_number};
use super::*;
use crate::ast::{Decl, ExceptionHandler, ExprKind as E, Iter, StmtKind as S};

pub(super) enum Step {
    Field {
        parent: Value,
        name: String,
        optional: bool,
    },
    Index {
        parent: Value,
        index: Value,
        element: Ty,
    },
}

enum LoopStep {
    Advance(Slot, Value, Ty),
    Counted {
        slot: Slot,
        stride: Value,
        ty: Ty,
        last: Slot,
    },
}

impl Compiler {
    pub(super) fn lower_block(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        code: &[Stmt],
        global: bool,
    ) -> Result<()> {
        let declared = self.check_scope_names(code)?;
        self.prepare(env, code, global)?;
        let mut targets = HashMap::new();
        for stmt in code {
            if let S::Label(name) | S::JumpBlock(name, _) = &stmt.kind
                && targets
                    .insert(
                        name.clone(),
                        LabelTarget {
                            pos: stmt.pos,
                            block: l.block(),
                            incoming: Some(vec![]),
                        },
                    )
                    .is_some()
            {
                return Err(Error::new(stmt.pos, format!("duplicate label {name}")));
            }
        }
        l.labels.push(LabelScope { targets, declared });
        let mut previous_label = None;
        for stmt in code {
            self.statement(l, env, stmt, previous_label.take(), global)?;
            if let S::Label(name) = &stmt.kind {
                previous_label = Some(name.clone());
            }
        }
        l.labels.pop();
        Ok(())
    }

    fn check_scope_names(&self, code: &[Stmt]) -> Result<HashMap<String, Pos>> {
        let mut positions = HashMap::new();
        let mut add = |name: &str, pos| {
            if name == "_" {
                return Ok(());
            }
            if name == "std" || builtin(name) {
                return Err(Error::new(pos, format!("{name} is a reserved name")));
            }
            if let Some(previous) = positions.insert(name.to_owned(), pos) {
                return Err(
                    Error::new(pos, format!("duplicate name {name} in this scope"))
                        .related(previous, "first declaration in this scope"),
                );
            }
            Ok(())
        };
        for stmt in code {
            match &stmt.kind {
                S::Decl(decl) => {
                    for (name, _) in &decl.targets {
                        add(name, stmt.pos)?;
                    }
                }
                S::MultiDecl(_, names, _) => {
                    for name in names {
                        add(name, stmt.pos)?;
                    }
                }
                S::Function(fun) => add(&fun.name, fun.pos)?,
                S::Structure(name, _)
                | S::Enum(name, ..)
                | S::Macro(name, ..)
                | S::Cli(name, _)
                | S::TParam(name) => add(name, stmt.pos)?,
                S::Use(paths) => {
                    for (parts, alias) in paths {
                        add(
                            alias.as_ref().unwrap_or_else(|| parts.last().unwrap()),
                            stmt.pos,
                        )?;
                    }
                }
                _ => {}
            }
        }
        Ok(positions)
    }

    fn check_goto_name(&self, l: &Lower, env: &Scope, name: &str, pos: Pos) -> Result<()> {
        let path = [name.to_owned()];
        if builtin(name)
            || scalar(name).is_some()
            || matches!(name, "isize" | "usize" | "any" | "before" | "after")
            || self.c_scalar(name, pos).map_or(true, |ty| ty.is_some())
            || text::is_class(name)
            || text::signature(&path).is_some()
            || random::library_operation(&path).is_some()
            || stdlib::is_root(name)
            || stdlib::constant(&path).is_some()
            || stdlib::signature(&path).is_some()
            || stdlib::is_format(&path)
            || stdlib::is_feature(&path)
            || system::is_api_root(name)
        {
            return Err(Error::new(pos, format!("goto target {name} is a reserved name")));
        }
        if let Some(&declaration) = l.labels.iter().rev().find_map(|scope| scope.declared.get(name)) {
            return Err(Error::new(pos, format!("goto target {name} conflicts with a declaration"))
                .related(declaration, "name declared here"));
        }
        let type_key = self.type_key(env, name);
        if env.names.contains_key(name)
            || env.parameters.contains(name)
            || env.macro_args.contains_key(name)
            || self.records.contains_key(&type_key)
            || self.enums.contains_key(&type_key)
            || self.system_type(env, name, pos).is_ok_and(|ty| ty.is_some())
        {
            return Err(Error::new(pos, format!("goto target {name} conflicts with a visible name")));
        }
        Ok(())
    }

    fn prepare(&mut self, env: &mut Scope, code: &[Stmt], global: bool) -> Result<()> {
        let mut local = env.clone();
        for stmt in code {
            match &stmt.kind {
                S::TParam(name) => {
                    if !type_name(name) {
                        return Err(Error::new(
                            stmt.pos,
                            "type parameters must start with a capital letter",
                        ));
                    }
                    local.parameters.insert(name.clone());
                }
                S::Precision(digits, base) => {
                    self.precision(&mut local, *digits, *base, stmt.pos)?
                }
                S::Use(paths) => self.import(&mut local, paths, stmt.pos)?,
                S::Cli(name, fields) => self.declare_cli(&local, name, fields, stmt.pos, global)?,
                S::Structure(name, fields) => {
                    let key = local.own_type(name);
                    if !type_name(name) || scalar(name).is_some() || self.enums.contains_key(&key) {
                        return Err(Error::new(
                            stmt.pos,
                            "a struct needs an unused type name starting with a capital letter",
                        ));
                    }
                    let mut names = BTreeSet::new();
                    for field in fields {
                        self.binding_name(&field.name, &Scope::default(), field.pos)?;
                        if !names.insert(&field.name) {
                            return Err(Error::new(
                                field.pos,
                                format!("duplicate field {}", field.name),
                            ));
                        }
                    }
                    let generics = local
                        .parameters
                        .iter()
                        .filter(|&n| {
                            let one = BTreeSet::from([n.clone()]);
                            fields.iter().any(|f| contains_parameter(&f.ty, &one))
                        })
                        .cloned()
                        .collect();
                    if self
                        .records
                        .insert(
                            key.clone(),
                            Record {
                                fields: fields.clone(),
                                generics,
                                scope: local.clone(),
                            },
                        )
                        .is_some()
                    {
                        return Err(Error::new(stmt.pos, format!("duplicate type {name}")));
                    }
                    self.register_layout(&key, stmt.pos);
                }
                S::Enum(name, ty, values) => {
                    self.enumeration(&local, stmt.pos, name, ty, values)?
                }
                _ => {}
            }
        }
        let mut seen = BTreeSet::new();
        for stmt in code {
            match &stmt.kind {
                S::Function(fun) => {
                    if builtin(&fun.name) || !seen.insert(fun.name.clone()) {
                        return Err(Error::new(
                            fun.pos,
                            format!("duplicate or reserved name {}", fun.name),
                        ));
                    }
                    self.binding_name(&fun.name, env, fun.pos)?;
                    let id = self.register(fun, None, env, global)?;
                    env.funcs.insert(fun.name.clone(), id);
                    env.names.insert(fun.name.clone(), NameSource::Function);
                }
                S::Impl(owner, methods) => {
                    let mut owner = owner.clone();
                    owner.name = env.own_type(&owner.name);
                    if !self.records.contains_key(&owner.name) {
                        return Err(Error::new(
                            stmt.pos,
                            format!("no struct named {}", owner.name),
                        ));
                    }
                    for fun in methods {
                        let id = self.register(fun, Some(owner.clone()), env, global)?;
                        if self
                            .methods
                            .insert((owner.name.clone(), fun.name.clone()), id)
                            .is_some()
                        {
                            return Err(Error::new(
                                fun.pos,
                                format!("duplicate method {}", fun.name),
                            ));
                        }
                    }
                }
                S::Macro(name, args, body) => {
                    if builtin(name) || !seen.insert(name.clone()) {
                        return Err(Error::new(
                            stmt.pos,
                            format!("duplicate or reserved name {name}"),
                        ));
                    }
                    self.binding_name(name, env, stmt.pos)?;
                    let mut names = BTreeSet::new();
                    for a in args {
                        self.binding_name(a, &Scope::default(), stmt.pos)?;
                        if !names.insert(a) {
                            return Err(Error::new(
                                stmt.pos,
                                format!("duplicate macro argument {a}"),
                            ));
                        }
                    }
                    let id = self.macro_defs.len();
                    self.macro_defs.push(Macro {
                        args: args.clone(),
                        body: body.clone(),
                        scope: env.clone(),
                    });
                    env.macros.insert(name.clone(), id);
                    env.names.insert(name.clone(), NameSource::Macro);
                }
                _ => {}
            }
        }
        let mut local = env.clone();
        for stmt in code {
            match &stmt.kind {
                S::TParam(name) => {
                    local.parameters.insert(name.clone());
                }
                S::Precision(digits, base) => {
                    self.precision(&mut local, *digits, *base, stmt.pos)?
                }
                S::Use(paths) => self.import(&mut local, paths, stmt.pos)?,
                S::Function(fun) => {
                    let id = local.funcs[&fun.name];
                    self.functions[id].scope = local.clone();
                }
                S::Impl(owner, methods) => {
                    for fun in methods {
                        let id = self.methods[&(local.own_type(&owner.name), fun.name.clone())];
                        self.functions[id].scope = local.clone();
                    }
                }
                S::Macro(name, ..) => {
                    let id = local.macros[name];
                    self.macro_defs[id].scope = local.clone();
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn register(
        &mut self,
        fun: &ast::Function,
        owner: Option<TypeName>,
        env: &Scope,
        global: bool,
    ) -> Result<usize> {
        if let Some(import) = &fun.foreign {
            let c_source = matches!(import.source, ast::ForeignSource::C(_));
            if !self.native_imports_supported {
                let what = if c_source { "C source imports" } else { "native library imports" };
                return Err(Error::new(import.pos, format!("{what} require a compiled Windows, Linux, or macOS program")));
            }
            if !global {
                return Err(Error::new(fun.pos, "declare foreign functions at file scope"));
            }
            match &import.source {
                ast::ForeignSource::Library(name) => {
                    if name.is_empty() || name.trim() != name
                        || !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | ' '))
                    {
                        return Err(Error::new(import.pos, "extern expects a library name without a path or file extension")
                            .help("use extern c \"file.c\" to compile C source"));
                    }
                    if import.symbol.is_empty() || !import.symbol.bytes().all(|byte| byte.is_ascii_graphic()) {
                        return Err(Error::new(fun.pos, "a native library symbol must use printable ASCII without spaces"));
                    }
                }
                ast::ForeignSource::C(path) => {
                    if path.contains('\0') || std::path::Path::new(path).extension().is_none_or(|ext| ext != "c") {
                        return Err(Error::new(import.pos, "extern c expects a path to a .c source file"));
                    }
                    let mut symbol = import.symbol.bytes();
                    if !symbol.next().is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                        || !symbol.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                        || import.symbol == "main" || import.symbol.starts_with("ax_")
                    {
                        return Err(Error::new(fun.pos, "extern c requires an unreserved C function symbol"));
                    }
                }
            }
            let mut arguments = Vec::new();
            for p in &fun.params {
                let spec = p.ty.as_ref().ok_or_else(|| Error::new(p.pos, "foreign parameters require explicit types"))?;
                let ty = self.resolve_type(spec, env, p.pos, false)?;
                if !modules::foreign_scalar(&ty) || p.default.is_some() || p.moved {
                    return Err(Error::new(p.pos, "foreign parameters need ABI scalar types without defaults or moves"));
                }
                arguments.push(ty);
            }
            let result = self.function_result(fun.result.as_ref(), env, fun.pos)?;
            if result != Ty::Void && !modules::foreign_scalar(&result) {
                return Err(Error::new(fun.pos, "a foreign result needs an ABI scalar type"));
            }
            if c_source {
                if let Some((old_args, old_result, pos)) = self.c_signatures.get(&import.symbol) {
                    if *old_args != arguments || *old_result != result {
                        return Err(Error::new(fun.pos, format!("conflicting C signatures for {}", import.symbol))
                            .related(*pos, "previous declaration"));
                    }
                } else {
                    self.c_signatures.insert(import.symbol.clone(), (arguments, result, fun.pos));
                }
            }
        }
        let mut names = BTreeSet::new();
        for p in &fun.params {
            if p.ty.is_none() && (p.name != "self" || owner.is_none() || p.moved) {
                return Err(Error::new(
                    p.pos,
                    "self is an untyped, non-move parameter available inside impl",
                ));
            }
            if !names.insert(&p.name) {
                return Err(Error::new(p.pos, format!("duplicate parameter {}", p.name)));
            }
        }
        let id = self.functions.len();
        self.functions.push(Definition {
            syntax: fun.clone(),
            scope: env.clone(),
            owner,
            global,
        });
        Ok(id)
    }

    fn precision(&self, env: &mut Scope, digits: u32, base: u32, pos: Pos) -> Result<()> {
        if digits == 0 || digits > 100_000 || !(2..=36).contains(&base) {
            return Err(Error::new(
                pos,
                "prec needs 1 to 100000 digits and a radix from 2 to 36",
            ));
        }
        env.precision = precision(digits, base);
        Ok(())
    }

    fn import(
        &self,
        env: &mut Scope,
        paths: &[(Vec<String>, Option<String>)],
        pos: Pos,
    ) -> Result<()> {
        for (parts, alias) in paths {
            if let Some(source) = env.names.get(&parts[0])
                && *source != NameSource::Import
            {
                return Err(Error::new(
                    pos,
                    format!("{} does not name an importable namespace", parts[0]),
                ));
            }
            let path = expand_path(env, parts);
            let path = self.module_import(env, &path).unwrap_or(path);
            let local = alias.as_ref().unwrap_or_else(|| parts.last().unwrap());
            if builtin(local) || path.last().is_some_and(|p| builtin(p)) {
                return Err(Error::new(pos, "built-ins cannot be imported or shadowed"));
            }
            let enum_member = path.len() == 2
                && self
                    .enums
                    .get(&self.type_key(env, &path[0]))
                    .is_some_and(|e| e.variants.iter().any(|(n, _)| *n == path[1]));
            if self.module_item(&path).is_none()
                && !super::stdlib::valid_module(&path)
                && !enum_member
                && !self.system_import(&path, pos)?
            {
                return Err(Error::new(
                    pos,
                    format!("unknown import {}", path.join(".")),
                ));
            }
            if let Some(variable) = env
                .vars
                .get(local)
                .filter(|var| var.binding == Binding::Fin)
            {
                return Err(
                    Error::new(pos, format!("cannot shadow fin {local}")).related(
                        self.warnings[variable.warning].error.pos,
                        "original fin declaration",
                    ),
                );
            }
            env.imports.insert(local.clone(), path);
            env.names.insert(local.clone(), NameSource::Import);
        }
        Ok(())
    }

    fn enumeration(
        &mut self,
        env: &Scope,
        pos: Pos,
        name: &str,
        ty: &Option<TypeName>,
        values: &[Expr],
    ) -> Result<()> {
        let key = env.own_type(name);
        if !type_name(name)
            || scalar(name).is_some()
            || self.records.contains_key(&key)
            || self.enums.contains_key(&key)
        {
            return Err(Error::new(
                pos,
                format!("invalid or duplicate enum name {name}"),
            ));
        }
        let elem = if let Some(ty) = ty {
            self.resolve_type(ty, env, pos, false)?
        } else {
            STR_T
        };
        if !(elem.integer() || elem == STR_T) {
            return Err(Error::new(pos, "an enum must use an integer or str"));
        }
        let mut variants = vec![];
        for val in values {
            let (variant, expr) = match (&val.kind, ty) {
                (E::Name(v), None) => (
                    v.clone(),
                    Expr {
                        pos: val.pos,
                        kind: E::Text(v.clone().into()),
                    },
                ),
                (E::Text(v), Some(_)) if elem == STR_T => (v.text.clone(), val.clone()),
                (E::Number(v), Some(_)) if elem.integer() && !validate_number(v, val.pos)? => {
                    (v.clone(), val.clone())
                }
                (E::Unary(op, a), Some(_)) if op == "-" && elem.integer() => {
                    let E::Number(v) = &a.kind else {
                        return Err(Error::new(val.pos, "expected an integer variant"));
                    };
                    if validate_number(v, val.pos)? {
                        return Err(Error::new(val.pos, "expected an integer variant"));
                    }
                    (format!("-{v}"), val.clone())
                }
                _ => {
                    return Err(Error::new(
                        val.pos,
                        "enum variant must be a literal of its declared kind or an identifier",
                    ));
                }
            };
            if variants.iter().any(|(v, _)| *v == variant) {
                return Err(Error::new(val.pos, "duplicate enum variant"));
            }
            variants.push((variant, expr));
        }
        self.enums.insert(
            key,
            Enumeration {
                element: elem,
                variants,
            },
        );
        Ok(())
    }

    fn statement(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        stmt: &Stmt,
        label: Option<String>,
        global: bool,
    ) -> Result<()> {
        let pos = stmt.pos;
        match &stmt.kind {
            S::Decl(d) => self.declaration(l, env, d, pos, global)?,
            S::Gui(component) => self.declare_gui(l, env, component, global)?,
            S::GuiCreate(component, parent, index) => self.construct_gui(l, env, component, parent.as_ref(), index.as_ref())?,
            S::MultiDecl(binding, names, rhs) => {
                for name in names {
                    self.binding_name(name, env, pos)?;
                }
                let hints = vec![None; names.len()];
                let values = self.multi_values(l, env, rhs, &hints)?;
                for (name, value) in names.iter().zip(values) {
                    let declared = value.ty.nominal();
                    self.bind_value(l, env, name, Some(value), Some(declared), *binding, pos, global);
                }
            }
            S::Cli(..) => {}
            S::Assign(place, op, rhs) => self.assignment(l, env, place, op, rhs.as_ref())?,
            S::Expr(e) => {
                let v = self.expression(l, env, e, None)?;
                if v.ty != Ty::Void && global && l.echo {
                    let text = l.value(FORMAT, [v.arg, 0.into(), 0.into()], "?", STR_T);
                    l.value(PRINT, [text.arg, 1.into(), 0.into()], "", Ty::Void);
                } else if v.ty != Ty::Void {
                    self.warning(
                        Error::new(
                            pos,
                            if matches!(e.kind, E::Call(..)) {
                                "unused return value"
                            } else {
                                "expression has no used result"
                            },
                        ),
                        false,
                    );
                }
            }
            S::If(branches, fallback) => self.if_stmt(l, env, branches, fallback)?,
            S::While(condition, body) => self.while_stmt(l, env, Some(condition), body, label)?,
            S::Loop(body) => self.while_stmt(l, env, None, body, label)?,
            S::For(name, iter, body) => self.for_stmt(l, env, name, iter, body, label, pos)?,
            S::ThreePartFor { init, cond, next, body } => {
                self.three_part_for(l, env, init, cond, next, body, label)?
            }
            S::Switch(value, cases) => self.switch_stmt(l, env, value, cases)?,
            S::Unsafe(body) => {
                let mut scope = env.clone();
                scope.unsafe_allowed = true;
                self.lower_block(l, &mut scope, body, false)?;
                merge_scope(env, &[scope]);
            }
            S::Try(body, handlers) => self.try_stmt(l, env, body, handlers, pos)?,
            S::Break(label) | S::Skip(label) => {
                let is_break = matches!(stmt.kind, S::Break(_));
                let target = l
                    .loops
                    .iter_mut()
                    .rev()
                    .find(|t| label.is_none() || label.as_ref() == t.label.as_ref())
                    .ok_or_else(|| {
                        Error::new(
                            pos,
                            "break or skip requires an enclosing loop with that label",
                        )
                    })?;
                let incoming = if is_break {
                    &mut target.breaks
                } else {
                    &mut target.continues
                };
                if l.function.reaches(l.current) {
                    incoming.push(env.clone());
                }
                let destination = if is_break { target.exit } else { target.step };
                l.jump(destination);
                l.fresh();
            }
            S::Label(name) => {
                let label = l.labels.last_mut().unwrap().targets.get_mut(name).unwrap();
                let target = label.block;
                let mut incoming = label.incoming.take().unwrap();
                if !incoming.is_empty() {
                    if l.function.reaches(l.current) {
                        incoming.push(env.clone());
                    }
                    merge_scope(env, &incoming);
                }
                l.jump(target);
                l.start(target);
            }
            S::JumpBlock(name, body) => self.jump_block(l, env, name, body)?,
            S::Goto(name) => {
                self.check_goto_name(l, env, name, pos)?;
                let reachable = l.function.reaches(l.current);
                let target = l
                    .labels
                    .iter_mut()
                    .rev()
                    .find_map(|scope| scope.targets.get_mut(name))
                    .ok_or_else(|| Error::new(pos, format!("no visible label {name}")))?;
                let target_pos = target.pos;
                let Some(incoming) = target.incoming.as_mut().filter(|_| target_pos.line > pos.line) else {
                    return Err(Error::new(pos, "goto can only jump downward")
                        .related(target_pos, "jump target is here"));
                };
                if reachable {
                    incoming.push(env.clone());
                }
                let block = target.block;
                l.jump(block);
                l.fresh();
            }
            S::Return(expr) => self.return_stmt(l, env, expr.as_ref(), pos)?,
            S::Use(paths) => self.import(env, paths, pos)?,
            S::TParam(n) => {
                env.parameters.insert(n.clone());
            }
            S::Precision(digits, base) => self.precision(env, *digits, *base, pos)?,
            S::Function(fun) => self.functions[env.funcs[&fun.name]].scope = env.clone(),
            S::Impl(owner, methods) => {
                for fun in methods {
                    self.functions[self.methods[&(env.own_type(&owner.name), fun.name.clone())]].scope =
                        env.clone();
                }
            }
            S::Macro(name, ..) => self.macro_defs[env.macros[name]].scope = env.clone(),
            S::Structure(name, _) => {
                let rec = &self.records[&env.own_type(name)];
                for f in &rec.fields {
                    if !contains_parameter(&f.ty, &env.parameters) {
                        self.resolve_type(&f.ty, env, f.pos, false)?;
                    }
                }
            }
            S::Enum(..) => {}
        }
        Ok(())
    }

    fn jump_block(&mut self, l: &mut Lower, env: &mut Scope, name: &str, body: &[Stmt]) -> Result<()> {
        let normal = l.function.reaches(l.current).then(|| env.clone());
        let target = l.labels.last_mut().unwrap().targets.get_mut(name).unwrap();
        let entry = target.block;
        let incoming = target.incoming.take().unwrap();
        let done = l.block();
        l.jump(done);

        let mut inside = env.clone();
        merge_scope(&mut inside, &incoming);
        l.start(entry);
        self.lower_block(l, &mut inside, body, false)?;
        let entered = l.function.reaches(l.current).then_some(inside);
        l.jump(done);

        l.start(done);
        let outputs: Vec<_> = normal.into_iter().chain(entered).collect();
        merge_scope(env, &outputs);
        Ok(())
    }

    fn return_stmt(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        expr: Option<&Expr>,
        pos: Pos,
    ) -> Result<()> {
        if l.entry {
            return Err(Error::new(pos, "return is only allowed inside def"));
        }
        let result = if l.result == Ty::Void {
            if expr.is_some() {
                return Err(Error::new(pos, "a procedure cannot return a value"));
            }
            0.into()
        } else if let Ty::Multi(types) = l.result.clone() {
            let expr = expr.ok_or_else(|| Error::new(pos, "this function must return multiple values"))?;
            let hints = types.into_iter().map(Some).collect::<Vec<_>>();
            let values = self.multi_values(l, env, expr, &hints)?;
            l.return_shapes.push(Ty::Multi(values.iter().map(|value| value.ty.clone()).collect()));
            let mut packet = l.value(OBJECT, [0.into(); 3], "", Ty::Void);
            for (index, value) in values.into_iter().enumerate() {
                packet = l.value(FIELD_SET, [packet.arg, value.arg, 0.into()], index.to_string(), Ty::Void);
            }
            packet.arg
        } else {
            let expr = expr.ok_or_else(|| Error::new(pos, "this function must return a value"))?;
            let wanted = l.result.clone();
            let got = self.expression(l, env, expr, Some(&wanted))?;
            let value = self.convert(l, env, got, &wanted, expr.pos, false)?;
            l.return_shapes.push(value.ty.clone());
            value.arg
        };
        l.ending(End::Return(result));
        l.fresh();
        Ok(())
    }

    fn multi_values(
        &mut self, l: &mut Lower, env: &mut Scope, mut rhs: &Expr, hints: &[Option<Ty>],
    ) -> Result<Vec<Value>> {
        while let E::Group(inner) = &rhs.kind {
            rhs = inner;
        }
        let arity = |actual| Error::new(rhs.pos, format!(
            "expected {} values, got {actual}", hints.len()
        ));
        let mut values = Vec::with_capacity(hints.len());
        match &rhs.kind {
            E::Multi(items) => {
                if items.len() != hints.len() {
                    return Err(arity(items.len()));
                }
                for (item, hint) in items.iter().zip(hints) {
                    let value = self.expression(l, env, item, hint.as_ref())?;
                    let value = if let Some(ty) = hint {
                        self.convert(l, env, value, ty, item.pos, false)?
                    } else {
                        value
                    };
                    if value.ty == Ty::Void {
                        return Err(Error::new(item.pos, "a procedure has no value"));
                    }
                    // Arrays may be read directly from a binding. Snapshot at
                    // evaluation time, before later expressions can mutate it.
                    let mut value = self.own(l, value);
                    value.fresh = true;
                    values.push(value);
                }
            }
            E::Call(callee, args) => {
                let packet = self.call_expr(l, env, callee, args, None)?;
                let Ty::Multi(types) = packet.ty else {
                    return Err(Error::new(rhs.pos, "expected a call returning multiple values"));
                };
                if types.len() != hints.len() {
                    return Err(arity(types.len()));
                }
                for (index, (ty, hint)) in types.into_iter().zip(hints).enumerate() {
                    let mut value = l.value(FIELD, [packet.arg, 0.into(), 0.into()], index.to_string(), ty);
                    if let Some(ty) = hint {
                        value = self.convert(l, env, value, ty, rhs.pos, false)?;
                    }
                    values.push(value);
                }
            }
            _ => return Err(Error::new(rhs.pos, "expected a parenthesized value list or a multi-value call")),
        }
        Ok(values)
    }

    fn multi_assignment(
        &mut self, l: &mut Lower, env: &mut Scope, places: &[Expr], rhs: &Expr, pos: Pos,
    ) -> Result<()> {
        if places.len() < 2 {
            return Err(Error::new(pos, "a multi-value assignment needs at least two names"));
        }
        let mut seen = BTreeSet::new();
        let mut targets = Vec::with_capacity(places.len());
        for place in places {
            let E::Name(name) = &place.kind else {
                return Err(Error::new(place.pos, "multi-value assignment expects variable names"));
            };
            if name == "_" {
                targets.push(None);
                continue;
            }
            if !seen.insert(name) {
                return Err(Error::new(place.pos, format!("duplicate assignment target {name}")));
            }
            let data = env.vars.get(name)
                .filter(|_| env.names.get(name) == Some(&NameSource::Value))
                .cloned().ok_or_else(|| Error::new(place.pos, format!("unknown variable {name}")))?;
            if data.binding != Binding::Var {
                return Err(Error::new(place.pos, format!("{name} is immutable")));
            }
            if let Some(consumption) = data.consumed {
                return Err(consumed_error(name, place.pos, consumption));
            }
            targets.push(Some((name, data)));
        }
        let hints = targets.iter().map(|entry| entry.as_ref().and_then(|(_, data)| data.declared.get().cloned())).collect::<Vec<_>>();
        let values = self.multi_values(l, env, rhs, &hints)?;
        for (target, value) in targets.into_iter().zip(values) {
            let Some((name, data)) = target else { continue };
            if data.slot.global && !l.entry {
                self.global_access.insert(data.slot, name.clone());
            }
            data.declared.get_or_init(|| value.ty.nominal());
            let value = self.own(l, value);
            l.set(data.slot, value.arg);
            let target = env.vars.get_mut(name).unwrap();
            target.ty = value.ty;
            target.maybe_uninit = false;
        }
        Ok(())
    }

    fn declaration(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        d: &Decl,
        pos: Pos,
        global: bool,
    ) -> Result<()> {
        let base = if let Some(spec) = &d.ty {
            if contains_parameter(spec, &env.parameters) {
                return Err(Error::new(
                    pos,
                    "type parameters are not allowed in var, val or fin declarations",
                ));
            }
            Some(self.resolve_type(spec, env, pos, d.value.is_some())?)
        } else {
            None
        };
        let declared_type = |dimensions: &[Option<usize>]| {
            if dimensions.is_empty() {
                base.clone()
            } else {
                Some(base.clone().unwrap_or(ANY_T).with_dimensions(dimensions))
            }
        };
        if d.moved && (d.binding == Binding::Fin || d.value.is_none() || d.targets.len() != 1) {
            return Err(Error::new(
                pos,
                "mv needs one var or val with an initializer",
            ));
        }
        let mut names = BTreeSet::new();
        for (name, _) in &d.targets {
            self.binding_name(name, env, pos)?;
            if name != "_" && !names.insert(name) {
                return Err(Error::new(pos, format!("duplicate binding {name}")));
            }
        }
        if d.binding == Binding::Var && d.value.is_none() {
            for (name, dimensions) in &d.targets {
                let ty = declared_type(dimensions);
                // An array declarator creates its declared storage.
                let value = if let Some(ty @ Ty::Array(..)) = &ty {
                    Some(self.default_value(l, env, ty, pos)?)
                } else {
                    None
                };
                let declared = value
                    .as_ref()
                    .map(|v| v.ty.nominal())
                    .or_else(|| ty.map(|ty| ty.nominal()));
                self.bind_value(l, env, name, value, declared, d.binding, pos, global);
            }
            return Ok(());
        }
        if d.targets.len() > 1 {
            let Some(Expr {
                kind: E::Call(callee, args),
                ..
            }) = &d.value
            else {
                return Err(Error::new(pos, "multi-binding declarations require input"));
            };
            if !matches!(&callee.kind, E::Name(n) if n == "input")
                || d.targets.iter().any(|(_, dimensions)| !dimensions.is_empty())
            {
                return Err(Error::new(
                    pos,
                    "multi-binding declarations require scalar input values",
                ));
            }
            let value = self.read_input(l, env, args, None, pos, d.targets.len())?;
            for (i, (name, _)) in d.targets.iter().enumerate() {
                let index = self.literal(l, env, INT_T, &i.to_string(), pos)?;
                let read = l.value(INDEX_FIXED, [value.arg, index.arg, 0.into()], "", STR_T);
                let ty = base.as_ref().unwrap_or(&STR_T);
                let val = self.convert(l, env, read, ty, pos, true)?;
                self.bind_value(
                    l,
                    env,
                    name,
                    Some(val),
                    Some(ty.clone()),
                    d.binding,
                    pos,
                    global,
                );
            }
            return Ok(());
        }
        let (name, dimensions) = &d.targets[0];
        let ty = declared_type(dimensions);
        let got = if let Some(expr) = &d.value {
            let value = self.expression(l, env, expr, ty.as_ref())?;
            let value = if d.moved {
                self.move_value(l, env, expr, value)?
            } else {
                value
            };
            if let Some(to) = &ty {
                self.convert(l, env, value, to, expr.pos, false)?
            } else {
                value
            }
        } else {
            let Some(ty) = &ty else {
                return Err(Error::new(
                    pos,
                    "the declaration needs a type or an initializer",
                ));
            };
            if d.binding == Binding::Fin {
                return Err(Error::new(pos, "fin requires an initializer"));
            }
            self.default_value(l, env, ty, pos)?
        };
        if got.ty == Ty::Void {
            return Err(Error::new(pos, "a procedure cannot initialize a variable"));
        }
        // A literal that names its own type (`1000u16`) must agree with the
        // declared type instead of being silently narrowed.
        if let (Some(declared), Some(expr)) = (&ty, &d.value)
            && let Some(tagged) = part_suffix(expr)
            && tagged.nominal() != declared.nominal()
        {
            return Err(Error::new(
                expr.pos,
                format!(
                    "cannot initialize {} with a {} literal",
                    declared.describe(),
                    tagged.describe()
                ),
            ));
        }
        let declared = got.ty.nominal();
        self.bind_value(
            l,
            env,
            name,
            Some(got),
            Some(declared),
            d.binding,
            pos,
            global,
        );
        Ok(())
    }

    /// Gives a stored aggregate its own handle so that a later in-place update
    /// of one binding cannot be observed through another binding.
    pub(super) fn own(&self, l: &mut Lower, value: Value) -> Value {
        if value.fresh {
            return value;
        }
        if matches!(value.ty, Ty::Array(..) | Ty::Record(..)) {
            l.value(COPY, [value.arg, 0.into(), 0.into()], "", value.ty)
        } else {
            value
        }
    }

    pub(super) fn bind_value(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        name: &str,
        value: Option<Value>,
        declared: Option<Ty>,
        binding: Binding,
        pos: Pos,
        global: bool,
    ) {
        if name == "_" {
            return;
        }
        let slot = l.function.slot(global);
        let deferred_init = value.is_none();
        let expression_form = value.as_ref().filter(|_| binding == Binding::Val)
            .map_or(ExpressionForm::General, |value| value.expression_form);
        let ty = if let Some(value) = value {
            let value = self.own(l, value);
            l.set(slot, value.arg);
            value.ty
        } else {
            declared.clone().unwrap_or(ANY_T)
        };
        let warning = self.binding_warning(pos, name, "variable", global && l.echo);
        env.macro_args.remove(name);
        env.names.insert(name.into(), NameSource::Value);
        if let Some(previous) = env.vars.insert(
            name.into(),
            Variable {
                slot,
                // Branches share the binding's type, but track definite assignment separately.
                declared: Rc::new(declared.map(OnceCell::from).unwrap_or_default()),
                ty,
                expression_form,
                binding,
                consumed: None,
                borrowed_array: false,
                maybe_uninit: deferred_init,
                deferred_init,
                warning,
            },
        ) {
            env.hidden.insert(previous.slot, previous);
        }
    }

    fn assignment(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        place: &Expr,
        op: &str,
        rhs: Option<&Expr>,
    ) -> Result<()> {
        if let E::Multi(places) = &place.kind {
            if op != "=" {
                return Err(Error::new(place.pos, "multi-value assignment uses ="));
            }
            return self.multi_assignment(l, env, places, rhs.unwrap(), place.pos);
        }
        if self.set_cli_default(l, env, place, op, rhs)? {
            return Ok(());
        }
        if self.set_gui_property(l, env, place, op, rhs)? {
            return Ok(());
        }
        let mut ungrouped = place;
        while let E::Group(inner) = &ungrouped.kind {
            ungrouped = inner;
        }
        let indirect = match &ungrouped.kind {
            E::Unary(op, expr) if op == "*" => Some(self.expression(l, env, expr, None)?),
            E::Index(expr, index)
                if matches!(self.obvious_type(env, expr), Some(Ty::Pointer(_)))
                    || matches!(expr.kind, E::Call(..)) =>
            {
                let pointer = self.expression(l, env, expr, None)?;
                Some(self.pointer_index(l, env, pointer, index, place.pos)?)
            }
            _ => None,
        };
        if let Some(pointer) = indirect {
            let pos = place.pos;
            let ty = self.pointee(env, &pointer.ty, pos)?.clone();
            let left = if op == "=" {
                None
            } else {
                Some(self.pointer_load(l, pointer.clone(), ty.clone(), pos)?)
            };
            let right = if let Some(rhs) = rhs {
                self.expression(l, env, rhs, Some(&ty))?
            } else {
                self.literal(l, env, ty.clone(), "1", pos)?
            };
            let value = if let Some(left) = left {
                let binary = match op {
                    "++" | "--" => &op[..1],
                    _ => op.trim_end_matches('='),
                };
                self.binary(l, env, binary, left, right, Some(&ty), pos)?
            } else {
                right
            };
            let value = self.convert(l, env, value, &ty, pos, false)?;
            return self.pointer_store(l, pointer, value, pos);
        }
        let mut parts = vec![];
        let mut root = place;
        loop {
            match &root.kind {
                E::Group(e) => root = e,
                E::Field(e, name) => {
                    parts.push((Some(name.as_str()), None, root.pos));
                    root = e;
                }
                E::Index(e, index) => {
                    parts.push((None, Some(index.as_ref()), root.pos));
                    root = e;
                }
                _ => break,
            }
        }
        let E::Name(name) = &root.kind else {
            return Err(Error::new(
                place.pos,
                "assignment needs a variable, field or element",
            ));
        };
        if name == "_" && parts.is_empty() && op == "=" {
            self.expression(l, env, rhs.unwrap(), None)?;
            return Ok(());
        }
        let data = env
            .vars
            .get(name)
            .filter(|_| env.names.get(name) == Some(&NameSource::Value))
            .cloned()
            .ok_or_else(|| Error::new(root.pos, format!("unknown variable {name}")))?;
        if data.binding != Binding::Var {
            return Err(Error::new(root.pos, format!("{name} is immutable")));
        }
        if let Some(consumption) = data.consumed {
            return Err(consumed_error(name, root.pos, consumption));
        }
        if data.slot.global && !l.entry {
            self.global_access.insert(data.slot, name.clone());
        }
        let pos = place.pos;
        if parts.is_empty() && op == "=" {
            let right = self.expression(l, env, rhs.unwrap(), data.declared.get())?;
            if right.ty == Ty::Void {
                return Err(Error::new(pos, "a procedure has no value"));
            }
            let ty = data.declared.get_or_init(|| right.ty.nominal());
            let value = self.convert(l, env, right, ty, pos, false)?;
            let value = self.own(l, value);
            l.set(data.slot, value.arg);
            let target = env.vars.get_mut(name).unwrap();
            target.ty = value.ty;
            target.maybe_uninit = false;
            return Ok(());
        }
        // A native aggregate binding owns its storage outright (every transfer
        // copies), so a one-step update can write the element or field in place.
        if op == "=" && parts.len() == 1 && self.native_value(&data.ty) {
            let (field, index, part_pos) = parts[0];
            let root_ty = data.ty.clone();
            if let Some(field_name) = field {
                let field_ty = self.field(&root_ty, field_name, part_pos, true)?;
                let right = self.expression(l, env, rhs.unwrap(), Some(&field_ty))?;
                let value = self.convert(l, env, right, &field_ty, part_pos, false)?;
                let Ty::Record(record, args, known) = root_ty else {
                    unreachable!("native field update on a non-record")
                };
                let mut fields = known.unwrap_or_default();
                fields.insert(field_name.to_string(), value.ty.clone());
                let updated = Ty::Record(record, args, Some(fields));
                l.value_at(data.slot, FIELD_SET, [data.slot.into(), value.arg, 0.into()], field_name, updated.clone());
                env.vars.get_mut(name).unwrap().ty = updated;
                return Ok(());
            }
            if let Some(expr) = index {
                let Ty::Array(element, bound) = root_ty.clone() else {
                    unreachable!("native index update on a non-array")
                };
                check_static_bound(expr, bound)?;
                let index = self.index_expr(l, env, expr)?;
                let right = self.expression(l, env, rhs.unwrap(), Some(&element))?;
                let value = self.convert(l, env, right, &element, part_pos, false)?;
                let op = if fixed_integer(index.ty.code()) { SET_FIXED } else { SET };
                l.value_at(data.slot, op, [data.slot.into(), index.arg, value.arg], "", root_ty);
                return Ok(());
            }
        }        let mut target = self.expression(l, env, root, None)?;
        let mut steps = vec![];
        let total = parts.len();
        for (i, (field, index, pos)) in parts.into_iter().rev().enumerate() {
            let last = i + 1 == total;
            let old = target.clone();
            if let Some(name) = field {
                let ty = self.field(&old.ty, name, pos, op == "=" && last)?;
                let optional = if let Ty::Record(record, args, _) = &old.ty {
                    !record.is_empty()
                        && self
                            .fields(record, args, pos)?
                            .iter()
                            .any(|(f, _, opt)| *opt && f == name)
                } else {
                    false
                };
                target = if op == "=" && last {
                    Value::new(0, ty)
                } else {
                    l.value(FIELD, [old.arg, 0.into(), 0.into()], name, ty)
                };
                steps.push(Step::Field {
                    parent: old,
                    name: name.into(),
                    optional,
                });
            } else if let Some(index) = index {
                let Ty::Array(element, bound) = &old.ty else {
                    return Err(Error::new(pos, "indexing requires an array"));
                };
                let element = element.as_ref().clone();
                check_static_bound(index, *bound)?;
                let index = self.index_expr(l, env, index)?;
                target = if op == "=" && last {
                    Value::new(0, element.clone())
                } else {
                    let op = if fixed_integer(index.ty.code()) {
                        INDEX_FIXED
                    } else {
                        INDEX
                    };
                    l.value(op, [old.arg, index.arg, 0.into()], "", element.clone())
                };
                steps.push(Step::Index {
                    parent: old,
                    index,
                    element,
                });
            }
        }
        let right = if let Some(e) = rhs {
            self.expression(l, env, e, Some(&target.ty))?
        } else {
            self.literal(l, env, target.ty.clone(), "1", pos)?
        };
        let ty = target.ty.clone();
        let raw = match op {
            "=" => right,
            "++" | "--" => self.binary(l, env, &op[..1], target, right, Some(&ty), pos)?,
            _ => self.binary(
                l,
                env,
                op.trim_end_matches('='),
                target,
                right,
                Some(&ty),
                pos,
            )?,
        };
        let allow_null =
            raw.ty == NULL_T && matches!(steps.last(), Some(Step::Field { optional: true, .. }));
        let value = self.convert(l, env, raw, &ty, pos, allow_null)?;
        let value = self.store_assignment_path(l, data.slot, steps, value, pos)?;
        let target = env.vars.get_mut(name).unwrap();
        target.ty = value.ty;
        target.maybe_uninit = false;
        Ok(())
    }

    pub(super) fn store_assignment_path(
        &self,
        l: &mut Lower,
        slot: Slot,
        steps: Vec<Step>,
        mut value: Value,
        pos: Pos,
    ) -> Result<Value> {
        for step in steps.into_iter().rev() {
            match step {
                Step::Field { parent, name, .. } => {
                    let Ty::Record(record, args, known) = parent.ty else {
                        unreachable!()
                    };
                    let mut fields = known.unwrap_or_default();
                    fields.insert(name.clone(), value.ty);
                    value = l.value(
                        FIELD_SET,
                        [parent.arg, value.arg, 0.into()],
                        name,
                        Ty::Record(record, args, Some(fields)),
                    );
                }
                Step::Index {
                    parent,
                    index,
                    element,
                } => {
                    if shape_differs(&element, &value.ty) {
                        return Err(Error::new(
                            pos,
                            "array elements must have identical optional field presence",
                        ));
                    }
                    let op = if fixed_integer(index.ty.code()) {
                        SET_FIXED
                    } else {
                        SET
                    };
                    value = l.value(op, [parent.arg, index.arg, value.arg], "", parent.ty);
                }
            }
        }
        l.set(slot, value.arg);
        Ok(value)
    }

    fn if_stmt(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        branches: &[(Expr, Vec<Stmt>)],
        fallback: &[Stmt],
    ) -> Result<()> {
        let done = l.block();
        let mut outputs = vec![];
        let mut fallback = fallback;
        for (cond, body) in branches {
            if let Some(taken) = self.target_test(env, cond) {
                if taken {
                    fallback = body;
                    break;
                }
                continue;
            }
            let test = self.expression(l, env, cond, Some(&BOOL_T))?;
            self.boolean(&test, cond.pos)?;
            let yes = l.block();
            let next = l.block();
            l.fork(test.arg, yes, next);
            l.start(yes);
            let mut scope = env.clone();
            self.lower_block(l, &mut scope, body, false)?;
            if l.function.reaches_from(yes, l.current) {
                outputs.push(scope);
            }
            l.jump(done);
            l.start(next);
        }
        let mut scope = env.clone();
        let otherwise = l.current;
        self.lower_block(l, &mut scope, fallback, false)?;
        if l.function.reaches_from(otherwise, l.current) {
            outputs.push(scope);
        }
        l.jump(done);
        l.start(done);
        merge_scope(env, &outputs);
        Ok(())
    }

    fn while_stmt(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        cond: Option<&Expr>,
        body: &[Stmt],
        label: Option<String>,
    ) -> Result<()> {
        let check = l.block();
        let enter = l.block();
        let exit = l.block();
        l.jump(check);
        l.start(check);
        if let Some(cond) = cond {
            let value = self.expression(l, env, cond, Some(&BOOL_T))?;
            self.boolean(&value, cond.pos)?;
            l.fork(value.arg, enter, exit);
        } else {
            l.jump(enter);
        }
        l.start(enter);
        let mut scope = env.clone();
        l.loops.push(LoopTarget {
            label,
            exit,
            step: check,
            breaks: vec![],
            continues: vec![],
        });
        self.lower_block(l, &mut scope, body, false)?;
        let LoopTarget { mut breaks, mut continues, .. } = l.loops.pop().unwrap();
        if l.function.reaches(l.current) {
            continues.push(scope);
        }
        l.jump(check);
        l.start(exit);
        let pos = body.first().map_or(Pos::default(), |s| s.pos);
        for scope in &continues {
            verify_loop(env, scope, pos)?;
        }
        if cond.is_some() || breaks.is_empty() {
            breaks.push(env.clone());
            breaks.extend(continues);
        }
        merge_scope(env, &breaks);
        Ok(())
    }

    fn for_stmt(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        name: &str,
        iter: &Iter,
        body: &[Stmt],
        label: Option<String>,
        pos: Pos,
    ) -> Result<()> {
        self.lower_iteration(l, env, name, iter, label, pos, |compiler, l, inner| {
            compiler.lower_block(l, inner, body, false)
        })
    }

    fn three_part_for(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        init: &Stmt,
        cond: &Expr,
        next: &Stmt,
        body: &[Stmt],
        label: Option<String>,
    ) -> Result<()> {
        let mut header = env.clone();
        self.lower_block(l, &mut header, std::slice::from_ref(init), false)?;
        let before_check = header.clone();
        let check = l.block();
        let enter = l.block();
        let advance = l.block();
        let exit = l.block();

        l.jump(check);
        l.start(check);
        let condition = self.expression(l, &mut header, cond, Some(&BOOL_T))?;
        self.boolean(&condition, cond.pos)?;
        l.fork(condition.arg, enter, exit);

        l.start(enter);
        let mut inner = header.clone();
        l.loops.push(LoopTarget {
            label,
            exit,
            step: advance,
            breaks: vec![],
            continues: vec![],
        });
        self.lower_block(l, &mut inner, body, false)?;
        let target = l.loops.last_mut().unwrap();
        let mut repeat = std::mem::take(&mut target.continues);
        target.step = check;
        if l.function.reaches(l.current) {
            repeat.push(inner);
        }
        l.jump(advance);

        l.start(advance);
        let mut step_scope = header.clone();
        // The step sees updated header variables, with body-local names out of scope.
        merge_scope(&mut step_scope, &repeat);
        self.lower_block(l, &mut step_scope, std::slice::from_ref(next), false)?;
        let target = l.loops.pop().unwrap();
        let mut loop_back = target.continues;
        let mut outputs = target.breaks;
        if l.function.reaches(l.current) {
            loop_back.push(step_scope);
        }
        for scope in &loop_back {
            verify_loop(&before_check, scope, init.pos)?;
        }
        outputs.extend(loop_back);
        l.jump(check);

        l.start(exit);
        outputs.push(header);
        merge_scope(env, &outputs);
        Ok(())
    }

    pub(super) fn lower_iteration<T>(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        name: &str,
        iter: &Iter,
        label: Option<String>,
        pos: Pos,
        body: impl FnOnce(&mut Self, &mut Lower, &mut Scope) -> Result<T>,
    ) -> Result<T> {
        self.binding_name(name, env, pos)?;
        let check = l.block();
        let enter = l.block();
        let advance = l.block();
        let exit = l.block();
        let mut scope = env.clone();
        let (item, step): (Value, Option<LoopStep>) = match iter {
            Iter::Array(expr, spec) => {
                let expected = match spec {
                    Some(spec) => {
                        let element = self.resolve_type(spec, env, pos, false)?;
                        Some(Ty::Array(Box::new(element), None))
                    }
                    None => None,
                };
                let array = self.expression(l, env, expr, expected.as_ref())?;
                let Ty::Array(elem, _) = array.ty else {
                    return Err(Error::new(
                        expr.pos,
                        "for expects an array, a range or an iterator",
                    ));
                };
                if let Some(Ty::Array(element, _)) = &expected {
                    if element.nominal() != elem.nominal() {
                        return Err(Error::new(
                            expr.pos,
                            format!(
                                "the array holds {}, not {}",
                                elem.describe(),
                                element.describe()
                            ),
                        ));
                    }
                    // `for int i in [1u8, 2u8]` names two different types.
                    if let E::Array(items) = &expr.kind {
                        for item in items {
                            if let Some(tagged) = part_suffix(item)
                                && tagged.nominal() != element.nominal()
                            {
                                return Err(Error::new(
                                    item.pos,
                                    format!(
                                        "the loop element is {}, but this element is {}",
                                        element.describe(),
                                        tagged.describe()
                                    ),
                                ));
                            }
                        }
                    }
                }
                let index = l.temp();
                let zero = self.literal(l, env, INT_T, "0", pos)?;
                let one = self.literal(l, env, INT_T, "1", pos)?;
                let len = l.value(LEN, [array.arg, 0.into(), 0.into()], "", INT_T);
                l.set(index, zero.arg);
                l.jump(check);
                l.start(check);
                let index_value = Value::new(index, INT_T);
                let condition = self.binary(l, env, "<", index_value.clone(), len, None, pos)?;
                l.fork(condition.arg, enter, exit);
                l.start(enter);
                let item = l.value(INDEX_FIXED, [array.arg, index.into(), 0.into()], "", *elem);
                (item, Some(LoopStep::Advance(index, one, INT_T)))
            }
            Iter::Range {
                ty: spec,
                left,
                right,
                step,
                left_open,
                right_open,
            } => {
                let declared = match spec {
                    Some(spec) => Some(self.resolve_type(spec, env, pos, false)?),
                    None => None,
                };
                if let Some(declared) = &declared
                    && !declared.numeric()
                {
                    return Err(Error::new(pos, "a range counter must be numeric"));
                }
                // `[1, 100u8]` and `[1u8, 100u8]` both choose u8; two different
                // suffixes are a type error.
                let suffix = match &declared {
                    Some(_) => None,
                    None => {
                        let mut found: Option<Ty> = None;
                        for part in [Some(left), right.expr(), step.as_ref()] {
                            let Some(part) = part else { continue };
                            let Some(tagged) = part_suffix(part) else {
                                continue;
                            };
                            match &found {
                                Some(previous) if previous.code() != tagged.code() => {
                                    return Err(Error::new(
                                        pos,
                                        "range endpoints and step need the same type",
                                    ));
                                }
                                _ => found = Some(tagged),
                            }
                        }
                        found
                    }
                };
                // A literal that does not fit the `int` width widens the whole
                // range, so `[0, 10000000000]` still runs.
                let expected = declared.clone().or(suffix).or_else(|| {
                    let mut real = false;
                    let mut bits = 0;
                    for part in [Some(left), right.expr(), step.as_ref()] {
                        if let Some(part) = part {
                            real |= part_is_real(part);
                            bits = bits.max(part_bits(part));
                        }
                    }
                    if real {
                        Some(Ty::Scalar(R64))
                    } else if bits > 32 {
                        Some(Ty::Scalar(if bits > 64 { I128 } else { I64 }))
                    } else {
                        None
                    }
                });
                let left = self.expression(l, env, left, expected.as_ref())?;
                let left = match &expected {
                    Some(expected) => self.convert(l, env, left, expected, pos, false)?,
                    None => left,
                };
                let ty = left.ty.clone();
                if !ty.numeric() {
                    return Err(Error::new(pos, "range endpoints must be numeric"));
                }
                let to_infinity = matches!(right, ast::RangeEnd::Infinity);
                let right = match right {
                    ast::RangeEnd::Finite(e) => Some(self.expression(l, env, e, Some(&ty))?),
                    ast::RangeEnd::Omitted | ast::RangeEnd::Infinity => None,
                };
                let stride = if let Some(e) = step {
                    self.expression(l, env, e, Some(&ty))?
                } else {
                    self.literal(l, env, ty.clone(), "1", pos)?
                };
                // The endpoints widen to a common numeric type, so `[1, 1e10)`
                // and `[0i32, n]` (n: i64) both work.
                let mut common = ty.clone();
                for part in right.iter().chain(std::iter::once(&stride)) {
                    let Some(widened) = widen_numeric(&common, &part.ty) else {
                        return Err(Error::new(
                            pos,
                            "range endpoints and step need the same type",
                        ));
                    };
                    common = widened;
                }
                let (mut left, mut right, mut stride) = (left, right, stride);
                if common.nominal() != ty.nominal() {
                    left = self.convert(l, env, left, &common, pos, false)?;
                    right = right
                        .map(|part| self.convert(l, env, part, &common, pos, false))
                        .transpose()?;
                    stride = self.convert(l, env, stride, &common, pos, false)?;
                }
                let ty = common;
                if fixed_integer(ty.code())
                    && !matches!(ty.code(), I128 | U128)
                    && let Some(right) = right
                {
                    // Count the steps once in a wide type, then iterate with a
                    // counter that keeps the source width. Stopping at the last
                    // value avoids the wide counter that used to cost every
                    // iteration.
                    let counter = ty.clone();
                    let wide = Ty::Scalar(I128);
                    let index = l.temp();
                    let last = l.temp();
                    let inside = l.temp();
                    let stride_wide = self.convert(l, env, stride.clone(), &wide, pos, false)?;
                    let left_wide = self.convert(l, env, left, &wide, pos, false)?;
                    let right_wide = self.convert(l, env, right, &wide, pos, false)?;
                    let zero = self.literal(l, env, wide.clone(), "0", pos)?;
                    let one = self.literal(l, env, wide.clone(), "1", pos)?;
                    let first = if *left_open {
                        self.binary(l, env, "+", left_wide, stride_wide.clone(), Some(&wide), pos)?
                    } else {
                        left_wide
                    };
                    let nonzero = self.binary(
                        l,
                        env,
                        "!=",
                        stride_wide.clone(),
                        zero.clone(),
                        None,
                        pos,
                    )?;
                    let invalid = l.block();
                    let merge = l.block();
                    l.fork(nonzero.arg, check, invalid);
                    l.start(invalid);
                    l.value(RAISE, [0.into(); 3], "range step must be nonzero", Ty::Void);
                    l.jump(l.fault);
                    l.start(check);
                    let positive =
                        self.binary(l, env, ">", stride_wide.clone(), zero.clone(), None, pos)?;
                    let ascending = l.block();
                    let descending = l.block();
                    l.fork(positive.arg, ascending, descending);
                    l.start(ascending);
                    let bound = if *right_open {
                        self.binary(l, env, "-", right_wide.clone(), one.clone(), Some(&wide), pos)?
                    } else {
                        right_wide.clone()
                    };
                    let distance =
                        self.binary(l, env, "-", bound.clone(), first.clone(), Some(&wide), pos)?;
                    let reachable =
                        self.binary(l, env, ">=", distance.clone(), zero.clone(), None, pos)?;
                    let end = if step.is_none() {
                        bound
                    } else {
                        let steps = self.binary(
                            l,
                            env,
                            "/",
                            distance,
                            stride_wide.clone(),
                            Some(&wide),
                            pos,
                        )?;
                        let span = self.binary(
                            l,
                            env,
                            "*",
                            steps,
                            stride_wide.clone(),
                            Some(&wide),
                            pos,
                        )?;
                        self.binary(l, env, "+", first.clone(), span, Some(&wide), pos)?
                    };
                    let end = self.convert(l, env, end, &counter, pos, false)?;
                    l.set(inside, reachable.arg);
                    l.set(last, end.arg);
                    l.jump(merge);
                    l.start(descending);
                    let bound = if *right_open {
                        self.binary(l, env, "+", right_wide, one, Some(&wide), pos)?
                    } else {
                        right_wide
                    };
                    let distance =
                        self.binary(l, env, "-", first.clone(), bound.clone(), Some(&wide), pos)?;
                    let reachable =
                        self.binary(l, env, ">=", distance.clone(), zero.clone(), None, pos)?;
                    let end = if step.is_none() {
                        bound
                    } else {
                        let back =
                            self.binary(l, env, "-", zero, stride_wide.clone(), Some(&wide), pos)?;
                        let steps =
                            self.binary(l, env, "/", distance, back, Some(&wide), pos)?;
                        let span = self.binary(
                            l,
                            env,
                            "*",
                            steps,
                            stride_wide.clone(),
                            Some(&wide),
                            pos,
                        )?;
                        self.binary(l, env, "+", first.clone(), span, Some(&wide), pos)?
                    };
                    let end = self.convert(l, env, end, &counter, pos, false)?;
                    l.set(inside, reachable.arg);
                    l.set(last, end.arg);
                    l.jump(merge);
                    l.start(merge);
                    let start = self.convert(l, env, first, &counter, pos, false)?;
                    l.set(index, start.arg);
                    l.fork(inside.into(), enter, exit);
                    l.start(enter);
                    (
                        Value::new(index, counter.clone()),
                        Some(LoopStep::Counted {
                            slot: index,
                            stride,
                            ty: counter,
                            last,
                        }),
                    )
                } else {
                    let counter = if integer_width(ty.code()).is_some() && right.is_none() {
                        // The unbounded counter uses the visible source width.
                        ty.clone()
                    } else if ty.integer() {
                        Ty::Scalar(INTEGER)
                    } else {
                        ty.clone()
                    };
                let stride = self.convert(l, env, stride, &counter, pos, false)?;
                let left = self.convert(l, env, left, &counter, pos, false)?;
                let right = right
                    .map(|r| self.convert(l, env, r, &counter, pos, false))
                    .transpose()?;
                let index = l.temp();
                let first = if *left_open {
                    self.binary(l, env, "+", left, stride.clone(), Some(&counter), pos)?
                } else {
                    left
                };
                l.set(index, first.arg);
                let zero = self.literal(l, env, counter.clone(), "0", pos)?;
                let nonzero = self.binary(l, env, "!=", stride.clone(), zero.clone(), None, pos)?;
                let positive = self.binary(l, env, ">", stride.clone(), zero, None, pos)?;
                let invalid = l.block();
                l.fork(
                    if to_infinity {
                        positive.arg
                    } else {
                        nonzero.arg
                    },
                    check,
                    invalid,
                );
                l.start(invalid);
                l.value(
                    RAISE,
                    [0.into(); 3],
                    if to_infinity {
                        "range step must be positive for inf"
                    } else {
                        "range step must be nonzero"
                    },
                    Ty::Void,
                );
                l.jump(l.fault);
                l.start(check);
                let index_value = Value::new(index, counter.clone());
                if let Some(right) = right {
                    let asc = l.block();
                    let desc = l.block();
                    l.fork(positive.arg, asc, desc);
                    l.start(asc);
                    let yes = self.binary(
                        l,
                        env,
                        if *right_open { "<" } else { "<=" },
                        index_value.clone(),
                        right.clone(),
                        None,
                        pos,
                    )?;
                    l.fork(yes.arg, enter, exit);
                    l.start(desc);
                    let yes = self.binary(
                        l,
                        env,
                        if *right_open { ">" } else { ">=" },
                        index_value.clone(),
                        right,
                        None,
                        pos,
                    )?;
                    l.fork(yes.arg, enter, exit);
                } else {
                    l.jump(enter);
                }
                l.start(enter);
                let item = self.convert(l, env, index_value, &ty, pos, false)?;
                (item, Some(LoopStep::Advance(index, stride, counter)))
                }
            }
            Iter::Custom {
                counter,
                init,
                cond,
                next: _,
            } => {
                self.binding_name(counter, env, init.pos)?;
                let S::Assign(place, op, Some(expr)) = &init.kind else {
                    return Err(Error::new(
                        init.pos,
                        "iterator initialization must assign the counter",
                    ));
                };
                if op != "=" || !matches!(&place.kind, E::Name(s) if s == counter) {
                    return Err(Error::new(
                        init.pos,
                        "iterator initialization must assign the counter",
                    ));
                }
                let value = self.expression(l, &mut scope, expr, None)?;
                let nominal = value.ty.nominal();
                self.bind_value(
                    l,
                    &mut scope,
                    counter,
                    Some(value),
                    Some(nominal),
                    Binding::Var,
                    init.pos,
                    false,
                );
                l.jump(check);
                l.start(check);
                let test = self.expression(l, &mut scope, cond, Some(&BOOL_T))?;
                self.boolean(&test, cond.pos)?;
                l.fork(test.arg, enter, exit);
                l.start(enter);
                let item = self.expression(
                    l,
                    &mut scope,
                    &Expr {
                        pos,
                        kind: E::Name(counter.clone()),
                    },
                    None,
                )?;
                (item, None)
            }
        };
        let nominal = item.ty.nominal();
        let mut inner = scope.clone();
        self.bind_value(
            l,
            &mut inner,
            name,
            Some(item),
            Some(nominal),
            Binding::Val,
            pos,
            false,
        );
        l.loops.push(LoopTarget {
            label,
            exit,
            step: advance,
            breaks: vec![],
            continues: vec![],
        });
        let result = body(self, l, &mut inner)?;
        let LoopTarget { mut breaks, mut continues, .. } = l.loops.pop().unwrap();
        if l.function.reaches(l.current) {
            continues.push(inner);
        }
        l.jump(advance);
        l.start(advance);
        if let Some(step) = step {
            match step {
                LoopStep::Advance(slot, stride, ty) => {
                    let next = self.binary(
                        l,
                        &scope,
                        "+",
                        Value::new(slot, ty.clone()),
                        stride,
                        Some(&ty),
                        pos,
                    )?;
                    l.set(slot, next.arg);
                    l.jump(check);
                }
                LoopStep::Counted {
                    slot,
                    stride,
                    ty,
                    last,
                } => {
                    let done = self.binary(
                        l,
                        &scope,
                        "==",
                        Value::new(slot, ty.clone()),
                        Value::new(last, ty.clone()),
                        None,
                        pos,
                    )?;
                    let again = l.block();
                    l.fork(done.arg, exit, again);
                    l.start(again);
                    let next = self.binary(
                        l,
                        &scope,
                        "+",
                        Value::new(slot, ty.clone()),
                        stride,
                        Some(&ty),
                        pos,
                    )?;
                    l.set(slot, next.arg);
                    l.jump(enter);
                }
            }
        } else {
            if let Iter::Custom { next, .. } = iter {
                self.statement(l, &mut scope, next, None, false)?;
            }
            l.jump(check);
        }
        l.start(exit);
        for scope in &continues {
            verify_loop(env, scope, pos)?;
        }
        breaks.push(env.clone());
        breaks.extend(continues);
        merge_scope(env, &breaks);
        Ok(result)
    }

    fn switch_stmt(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        test: &Expr,
        cases: &[(Vec<Expr>, Vec<Stmt>)],
    ) -> Result<()> {
        let value = self.expression(l, env, test, None)?;
        let done = l.block();
        let mut outputs = vec![];
        let mut default = false;
        for (items, body) in cases {
            if default {
                return Err(Error::new(test.pos, "case _ must be last"));
            }
            let enter = l.block();
            if items.is_empty() {
                default = true;
                l.jump(enter);
            }
            for item in items {
                let other = self.expression(l, env, item, Some(&value.ty))?;
                let test = self.binary(l, env, "==", value.clone(), other, None, item.pos)?;
                let next = l.block();
                l.fork(test.arg, enter, next);
                l.start(next);
            }
            let next = l.current;
            l.start(enter);
            let mut local = env.clone();
            self.lower_block(l, &mut local, body, false)?;
            if l.function.reaches_from(enter, l.current) {
                outputs.push(local);
            }
            l.jump(done);
            if default {
                l.fresh();
            } else {
                l.start(next);
            }
        }
        if !default {
            outputs.push(env.clone());
        }
        l.jump(done);
        l.start(done);
        merge_scope(env, &outputs);
        Ok(())
    }

    fn try_stmt(
        &mut self,
        l: &mut Lower,
        env: &mut Scope,
        body: &[Stmt],
        handlers: &[ExceptionHandler],
        pos: Pos,
    ) -> Result<()> {
        let old = l.fault;
        let catch = l.block();
        let done = l.block();
        l.fault = catch;
        let mut local = env.clone();
        let start = l.current;
        self.lower_block(l, &mut local, body, false)?;
        let completed = l.function.reaches_from(start, l.current);
        l.jump(done);
        l.fault = old;
        l.start(catch);
        let mut exceptional = env.clone();
        merge_scope(&mut exceptional, &[env.clone(), local.clone()]);
        let mut outputs = Vec::new();
        if completed {
            outputs.push(local);
        }
        let mut seen = BTreeSet::new();
        for ExceptionHandler {
            ty: error,
            name,
            body,
        } in handlers
        {
            const TYPES: &[&str] = &[
                "Error",
                "str",
                "ArithmeticError",
                "DivisionByZero",
                "OverflowError",
                "ValueError",
                "IndexError",
                "IoError",
                "ArgumentError",
                "AssertionError",
                "InputError",
                "ResourceError",
                "TimeError",
                "TerminalError",
                "NetworkError",
                "ProcessError",
                "ThreadError",
                "SyncError",
                "ClipboardError",
                "LibraryError",
            ];
            if !TYPES.contains(&error.name.as_str())
                || !error.dimensions.is_empty()
                || !error.args.is_empty()
                || !seen.insert(&error.name)
            {
                return Err(Error::new(
                    pos,
                    format!("invalid or duplicate exception type {}", error.name),
                ));
            }
            let enter = l.block();
            let other = l.block();
            l.ending(End::Matches(error.name.clone(), enter, other));
            l.start(enter);
            let mut local = exceptional.clone();
            // Matching does not consume the pending error.
            let message = l.value(CATCH, [0.into(); 3], "", STR_T);
            if let Some(name) = name {
                self.binding_name(name, &local, pos)?;
                self.bind_value(
                    l,
                    &mut local,
                    name,
                    Some(message),
                    Some(STR_T),
                    Binding::Val,
                    pos,
                    false,
                );
            }
            self.lower_block(l, &mut local, body, false)?;
            if l.function.reaches_from(enter, l.current) {
                outputs.push(local);
            }
            l.jump(done);
            l.start(other);
        }
        l.jump(old);
        l.start(done);
        merge_scope(env, &outputs);
        Ok(())
    }
}

fn verify_loop(before: &Scope, after: &Scope, pos: Pos) -> Result<()> {
    for (name, prior) in &before.vars {
        if let Some(next) = after.vars.get(name)
            .filter(|next| next.slot == prior.slot)
            .or_else(|| after.hidden.get(&prior.slot))
        {
            if let Some(consumption) = next.consumed.filter(|_| prior.consumed.is_none()) {
                let (action, at, note) = match consumption {
                    Consumption::Moved(at) => ("moving", at, "ownership moved during the loop here"),
                    Consumption::Freed(at) => ("freeing", at, "array freed during the loop here"),
                };
                return Err(Error::new(
                    pos,
                    format!("loop may use {name} after {action} it in an earlier iteration"),
                )
                .related(at, note));
            }
            if shape_differs(&prior.ty, &next.ty) {
                return Err(Error::new(
                    pos,
                    format!("loop must preserve optional field presence of {name}"),
                ));
            }
        }
    }
    Ok(())
}

/// The type named by a literal suffix anywhere inside a range endpoint
/// (`100u8`), looking through parentheses, unary operators and casts.
fn part_suffix(e: &crate::ast::Expr) -> Option<Ty> {
    match &e.kind {
        E::Number(raw) => super::expr::number_suffix(raw).map(|(_, ty)| ty),
        E::Group(inner) => part_suffix(inner),
        E::Unary(_, inner) => part_suffix(inner),
        E::Cast(..) => None,
        _ => None,
    }
}

/// The common numeric type of two range parts, widening as needed.
fn widen_numeric(a: &Ty, b: &Ty) -> Option<Ty> {
    let (ca, cb) = (a.code(), b.code());
    if ca == cb {
        return Some(Ty::Scalar(ca));
    }
    if matches!(ca, R32 | R64) || matches!(cb, R32 | R64) {
        return Some(Ty::Scalar(if ca == R32 && cb == R32 { R32 } else { R64 }));
    }
    if parameter_width(ca).is_some() || parameter_width(cb).is_some() {
        if integer_width(ca).is_some() && integer_width(cb).is_some() {
            return Some(Ty::Scalar(super::expr::promote_fixed(ca, cb)));
        }
        let width = |code| decimal_width(code).or_else(|| integer_width(code).map(|(bits, _)| bits));
        if bounded_decimal(ca) || bounded_decimal(cb) {
            return width_type(WidthKind::Decimal, width(ca)?.max(width(cb)?)).map(Ty::Scalar);
        }
    }
    let bits = |code: u32| match code {
        I8 | U8 => 8,
        I16 | U16 => 16,
        I32 | U32 => 32,
        I64 | U64 => 64,
        I128 | U128 => 128,
        _ => 0,
    };
    let signed = |code: u32| matches!(code, I8 | I16 | I32 | I64 | I128);
    let (ba, bb) = (bits(ca), bits(cb));
    if ba == 0 || bb == 0 {
        return None;
    }
    let code = if signed(ca) == signed(cb) {
        let width = ba.max(bb);
        if signed(ca) {
            match width {
                8 => I8,
                16 => I16,
                32 => I32,
                64 => I64,
                _ => I128,
            }
        } else {
            match width {
                8 => U8,
                16 => U16,
                32 => U32,
                64 => U64,
                _ => U128,
            }
        }
    } else {
        let signed_bits = if signed(ca) { ba } else { bb };
        let unsigned_bits = if signed(ca) { bb } else { ba };
        let width = if signed_bits > unsigned_bits {
            signed_bits
        } else {
            signed_bits * 2
        };
        match width {
            8 => I8,
            16 => I16,
            32 => I32,
            64 => I64,
            _ => I128,
        }
    };
    Some(Ty::Scalar(code))
}
fn part_is_real(e: &crate::ast::Expr) -> bool {
    match &e.kind {
        E::Number(raw) => {
            let body = super::expr::number_suffix(raw).map_or(raw.as_str(), |(body, _)| body);
            body.contains('.') || body.contains(['e', 'E'])
        }
        E::Group(inner) => part_is_real(inner),
        E::Unary(_, inner) => part_is_real(inner),
        E::Cast(inner, _) => part_is_real(inner),
        _ => false,
    }
}

/// How many bits a range literal needs: 32 for `int`, 64 or 128 for larger
/// values, 0 when the part is not a literal.
fn part_bits(e: &crate::ast::Expr) -> u32 {
    let raw = match &e.kind {
        E::Number(raw) => raw,
        E::Group(inner) => return part_bits(inner),
        E::Unary(_, inner) => return part_bits(inner),
        E::Cast(inner, _) => return part_bits(inner),
        _ => return 0,
    };
    let body = super::expr::number_suffix(raw).map_or(raw.as_str(), |(body, _)| body);
    if body.contains(['e', 'E']) {
        return 128;
    }
    let (digits, radix) = if let Some(rest) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        (rest, 16)
    } else if let Some(rest) = body.strip_prefix("0b").or_else(|| body.strip_prefix("0B")) {
        (rest, 2)
    } else if let Some(rest) = body.strip_prefix("0o").or_else(|| body.strip_prefix("0O")) {
        (rest, 8)
    } else {
        (body, 10)
    };
    match u128::from_str_radix(digits, radix) {
        Ok(value) if value <= i32::MAX as u128 => 32,
        Ok(value) if value <= i64::MAX as u128 => 64,
        Ok(_) => 128,
        Err(_) => 0,
    }
}
