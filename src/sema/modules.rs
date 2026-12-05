use super::*;

pub(crate) const LOCAL: &str = "#project";
pub(crate) const DEPS: &str = "#deps";
pub(crate) const ARTIFACTS: &str = "#artifacts";

#[derive(Default)]
pub(super) struct Modules {
    files: BTreeMap<Vec<String>, Scope>,
    dependencies: BTreeSet<String>,
}

pub(super) enum Item {
    Module,
    Function(usize),
    Macro(usize),
    Variable(Variable),
    Type(String),
    Variant(String, String),
}

impl Scope {
    pub(super) fn own_type(&self, name: &str) -> String {
        if self.module.is_empty() || name.contains('.') {
            name.into()
        } else {
            format!("{}.{}", self.module.join("."), name)
        }
    }
}

pub(crate) fn route(
    module: &[String],
    path: &[String],
    dependency: impl FnOnce(&str) -> bool,
) -> Vec<String> {
    let Some((first, rest)) = path.split_first() else {
        return Vec::new();
    };
    if matches!(first.as_str(), LOCAL | DEPS | ARTIFACTS) {
        return path.to_vec();
    }
    let package = if module.first().is_some_and(|root| root == DEPS) {
        &module[..2]
    } else {
        &module[..1]
    };
    if first == "project" {
        package.iter().chain(rest).cloned().collect()
    } else if first == "deps" && package[0] == LOCAL {
        std::iter::once(DEPS.to_string())
            .chain(rest.iter().cloned())
            .collect()
    } else if package[0] == LOCAL && dependency(first) {
        std::iter::once(DEPS.to_string())
            .chain(path.iter().cloned())
            .collect()
    } else {
        package.iter().chain(path).cloned().collect()
    }
}

pub(crate) fn artifact_route(
    module: &[String],
    path: &[String],
    available: impl FnOnce(&str) -> bool,
) -> Option<Vec<String>> {
    let [root, alias, ..] = path else { return None };
    if module.first().is_none_or(|module| module != LOCAL) || root != "artifacts" || !available(alias) {
        return None;
    }
    Some(std::iter::once(ARTIFACTS.into()).chain(path[1..].iter().cloned()).collect())
}

pub(crate) fn builtin_import(path: &[String]) -> bool {
    path.first()
        .is_some_and(|root| root == "std" || system::is_api_root(root))
        || stdlib::valid_module(path)
}

impl Compiler {
    pub(super) fn module_import(&self, env: &Scope, path: &[String]) -> Option<Vec<String>> {
        if env.module.is_empty() || builtin_import(path) {
            return None;
        }
        let path = artifact_route(&env.module, path, |alias| {
            self.modules.files.contains_key(&[ARTIFACTS.into(), alias.into()][..])
        })
        .unwrap_or_else(|| route(&env.module, path, |name| self.modules.dependencies.contains(name)));
        self.module_item(&path).map(|_| path)
    }

    pub(super) fn module_item(&self, path: &[String]) -> Option<Item> {
        if !path
            .first()
            .is_some_and(|root| matches!(root.as_str(), LOCAL | DEPS | ARTIFACTS))
        {
            return None;
        }
        if self.modules.files.contains_key(path)
            || self
                .modules
                .files
                .keys()
                .any(|module| module.starts_with(path))
        {
            return Some(Item::Module);
        }
        for n in (1..path.len()).rev() {
            if let Some(scope) = self.modules.files.get(&path[..n]) {
                let rest = &path[n..];
                let name = &rest[0];
                let ty = scope.own_type(name);
                return match rest {
                    [_] => match scope.names.get(name) {
                        Some(NameSource::Function) => Some(Item::Function(scope.funcs[name])),
                        Some(NameSource::Macro) => Some(Item::Macro(scope.macros[name])),
                        Some(NameSource::Value) => {
                            let mut variable = scope.vars[name].clone();
                            if variable.binding == Binding::Var {
                                variable.ty = variable.ty.nominal();
                            }
                            Some(Item::Variable(variable))
                        }
                        _ if self.records.contains_key(&ty) || self.enums.contains_key(&ty) => {
                            Some(Item::Type(ty))
                        }
                        _ => None,
                    },
                    [_, member] => {
                        if self
                            .enums
                            .get(&ty)
                            .is_some_and(|e| e.variants.iter().any(|(name, _)| name == member))
                        {
                            Some(Item::Variant(ty, member.clone()))
                        } else {
                            self.methods
                                .get(&(ty, member.clone()))
                                .copied()
                                .map(Item::Function)
                        }
                    }
                    _ => None,
                };
            }
        }
        None
    }

    pub(super) fn module_value_prefix(&self, path: &[String]) -> bool {
        (1..path.len()).any(|end| matches!(self.module_item(&path[..end]), Some(Item::Variable(_))))
    }

    pub(super) fn type_key(&self, env: &Scope, name: &str) -> String {
        let path: Vec<_> = name.split('.').map(str::to_owned).collect();
        if env.names.get(&path[0]) == Some(&NameSource::Import)
            && let Some(Item::Type(key)) = self.module_item(&super::expr::expand_path(env, &path))
        {
            return key;
        }
        env.own_type(name)
    }
}

pub(crate) fn compile(
    units: &[(Vec<String>, Vec<Stmt>)],
    dependencies: BTreeSet<String>,
    features: BTreeSet<String>,
    dependency_features: BTreeMap<String, BTreeSet<String>>,
    pointer_bits: u32,
    target: &str,
    exports: &[String],
    interpreted: bool,
    record_modules: bool,
) -> Result<(Vec<ir::Function>, ir::TypeTable, Vec<Error>)> {
    let mut compiler = Compiler {
        pointer_bits,
        target: system::Target::new(target),
        native_imports_supported: !interpreted && crate::driver::supports_native_libraries(target),
        record_modules,
        project_features: Some(features),
        dependency_features,
        modules: Modules {
            dependencies,
            ..Modules::default()
        },
        ..Compiler::default()
    };
    let mut entry = Lower::new(0, Ty::Void, compiler.types.clone());
    let mut exported = Vec::new();
    for (key, code) in units {
        let start = if record_modules {
            let start = entry.block();
            entry.jump(start);
            entry.start(start);
            start
        } else {
            0
        };
        let is_entry = *key == [LOCAL];
        let mut scope = Scope {
            module: key.clone(),
            ..Scope::default()
        };
        if !exports.is_empty() {
            for stmt in code {
                if executable(&stmt.kind) {
                    return Err(Error::new(
                        stmt.pos,
                        "native library modules cannot execute code at file scope",
                    ));
                }
            }
        }
        compiler.lower_block(&mut entry, &mut scope, code, true)?;
        compiler.finish_gui(&mut entry, &scope)?;
        if is_entry {
            if !exports.is_empty() {
                for name in exports {
                    let position = code.last().map_or(Pos { line: 1, col: 1 }, |stmt| stmt.pos);
                    let definition = *scope.funcs.get(name).ok_or_else(|| {
                        Error::new(
                            position,
                            format!(
                                "library export {name} must name a function in the library entry"
                            ),
                        )
                    })?;
                    let def = compiler.functions[definition].clone();
                    if def.syntax.foreign.is_some() {
                        return Err(Error::new(
                            def.syntax.pos,
                            "a DLL import cannot be exported as a library definition",
                        ));
                    }
                    let mut args = Vec::new();
                    for parameter in &def.syntax.params {
                        let spec = parameter.ty.as_ref().ok_or_else(|| {
                            Error::new(parameter.pos, "exported parameters need explicit types")
                        })?;
                        let ty = compiler.resolve_type(spec, &def.scope, parameter.pos, false)?;
                        if !foreign_scalar(&ty) {
                            return Err(Error::new(
                                parameter.pos,
                                "exported parameter needs a C ABI scalar type",
                            ));
                        }
                        args.push(ty);
                    }
                    let job = compiler.instantiate(definition, args, def.syntax.pos)?;
                    if job.result != Ty::Void && !foreign_scalar(&job.result) {
                        return Err(Error::new(
                            def.syntax.pos,
                            "exported result needs a C ABI scalar type",
                        ));
                    }
                    let parameters = def.syntax.params.iter().map(|param| param.name.clone()).collect();
                    exported.push((name.clone(), job.id, parameters));
                }
            } else if !code.iter().any(|stmt| executable(&stmt.kind))
                && let Some(&id) = scope.funcs.get("main")
            {
                let def = compiler.functions[id].clone();
                if def
                    .syntax
                    .params
                    .iter()
                    .all(|param| param.default.is_some())
                {
                    compiler.user_call(&mut entry, &mut scope, id, None, &[], def.syntax.pos)?;
                }
            }
        } else {
            compiler.modules.files.insert(key.clone(), scope);
        }
        if record_modules {
            let end = entry.function.blocks.len();
            entry.function.module_blocks.push((key.clone(), start..end));
        }
    }
    entry.ending(End::Return(0.into()));
    let (mut functions, types, warnings) = finish(compiler, entry.function)?;
    for (name, id, parameters) in exported {
        functions[id].export = Some(name);
        functions[id].export_parameters = parameters;
    }
    Ok((functions, types, warnings))
}

pub(super) fn foreign_scalar(ty: &Ty) -> bool {
    matches!(
        ty,
        Ty::Scalar(BOOL | I8 | I16 | I32 | I64 | U8 | U16 | U32 | U64 | R32 | R64)
    )
}

pub(crate) type Imports = BTreeMap<String, Option<Vec<String>>>;

pub(crate) struct Conditions(Compiler);

impl Conditions {
    pub(crate) fn new(target: &str, features: &BTreeSet<String>) -> Self {
        Self(Compiler {
            target: system::Target::new(target),
            project_features: Some(features.clone()),
            ..Compiler::default()
        })
    }

    pub(crate) fn manifest(&self, expr: &Expr) -> Result<bool> {
        self.0.manifest_condition(expr)
    }

    pub(crate) fn source(&self, expr: &Expr, imports: &Imports) -> Option<bool> {
        let mut scope = Scope::default();
        for (name, path) in imports {
            if let Some(path) = path {
                scope.imports.insert(name.clone(), path.clone());
                scope.names.insert(name.clone(), NameSource::Import);
            } else {
                scope.names.insert(name.clone(), NameSource::Value);
            }
        }
        self.0.target_test(&scope, expr)
    }
}
