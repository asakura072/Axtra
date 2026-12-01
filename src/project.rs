use crate::ast::{Stmt, StmtKind};
use crate::sema::modules::{self, ARTIFACTS, Conditions, DEPS, Imports, LOCAL};
use crate::syntax::{Error, Pos};
use crate::{alib, diagnostic, ir, parser, syntax};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Deserialize, Serialize)]
pub struct Configuration {
    target: String,
    features: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    artifacts: BTreeSet<String>,
}

impl Configuration {
    pub fn new(target: &str, features: BTreeSet<String>) -> Self {
        Self {
            target: target.into(),
            features,
            artifacts: BTreeSet::new(),
        }
    }

    pub fn with_artifacts(mut self, aliases: BTreeSet<String>) -> Self {
        self.artifacts = aliases;
        self
    }

    pub fn condition(&self, code: &str) -> Result<bool, String> {
        let expr = parser::parse_expression(code, Pos { line: 1, col: 1 })
            .map_err(|error| error.to_string())?;
        Conditions::new(&self.target, &self.features)
            .manifest(&expr)
            .map_err(|error| error.to_string())
    }
}

struct File {
    path: PathBuf,
    text: String,
    line: usize,
    last_line: usize,
}

pub struct DependencySource {
    pub root: PathBuf,
    pub library: Option<PathBuf>,
    pub features: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectInput {
    version: u32,
    configuration: Configuration,
    files: Vec<InputFile>,
    order: Vec<ModuleInput>,
    dependencies: BTreeSet<String>,
    dependency_features: BTreeMap<String, BTreeSet<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    alibs: BTreeMap<String, PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    artifacts: BTreeSet<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct InputFile {
    path: PathBuf,
    text: String,
}

#[derive(Serialize, Deserialize)]
struct ModuleInput {
    file: usize,
    module: Vec<String>,
}

const INPUT_VERSION: u32 = 1;

pub struct Sources {
    configuration: Configuration,
    files: Vec<File>,
    order: Vec<ModuleInput>,
    dependencies: BTreeSet<String>,
    dependency_features: BTreeMap<String, BTreeSet<String>>,
    alibs: BTreeMap<String, PathBuf>,
    artifacts: BTreeSet<PathBuf>,
    rebuilt_dependencies: BTreeSet<String>,
    referenced_artifacts: BTreeSet<String>,
}

impl Sources {
    pub fn load(
        root: &Path,
        entry: &Path,
        dependencies: BTreeSet<String>,
        configuration: Configuration,
        resolve: impl FnMut(&str) -> Result<DependencySource, String>,
    ) -> Result<Self, String> {
        Self::load_cached(root, entry, dependencies, configuration, None, resolve)
    }

    pub fn load_cached(
        root: &Path,
        entry: &Path,
        dependencies: BTreeSet<String>,
        configuration: Configuration,
        cache: Option<&Path>,
        resolve: impl FnMut(&str) -> Result<DependencySource, String>,
    ) -> Result<Self, String> {
        let mut loader = Loader {
            root: root.join("src"),
            paths: BTreeMap::new(),
            libraries: BTreeMap::new(),
            cache,
            resolve,
            conditions: Conditions::new(&configuration.target, &configuration.features),
            sources: Sources {
                dependencies,
                configuration,
                dependency_features: BTreeMap::new(),
                files: Vec::new(),
                order: Vec::new(),
                alibs: BTreeMap::new(),
                artifacts: BTreeSet::new(),
                rebuilt_dependencies: BTreeSet::new(),
                referenced_artifacts: BTreeSet::new(),
            },
            loaded: HashSet::new(),
            active: HashSet::new(),
        };
        loader.visit(vec![LOCAL.into()], entry.to_path_buf(), None)?;
        loader.sources.dependency_features = loader
            .paths
            .into_iter()
            .map(|(name, source)| (name, source.features))
            .collect();
        for (name, (path, library)) in loader.libraries {
            if library
                .publish(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?
            {
                loader.sources.rebuilt_dependencies.insert(name.clone());
            }
            loader.sources.alibs.insert(name, path);
        }
        Ok(loader.sources)
    }

    pub fn rebuilt_dependency(&self, name: &str) -> bool {
        self.rebuilt_dependencies.contains(name)
    }

    pub fn into_compiler_input(self) -> Result<String, String> {
        let input = ProjectInput {
            version: INPUT_VERSION,
            configuration: self.configuration,
            files: self
                .files
                .into_iter()
                .map(|file| InputFile {
                    path: file.path,
                    text: file.text,
                })
                .collect(),
            order: self.order,
            dependencies: self.dependencies,
            dependency_features: self.dependency_features,
            alibs: self.alibs,
            artifacts: self.artifacts,
        };
        toml::to_string(&input)
            .map_err(|error| format!("could not send the project to axc ({error})"))
    }

    pub fn read_compiler_input(text: &str) -> Result<Self, String> {
        let input: ProjectInput =
            toml::from_str(text).map_err(|error| format!("invalid project input ({error})"))?;
        if input.version != INPUT_VERSION {
            return Err(format!(
                "unsupported project input version {}",
                input.version
            ));
        }

        let module_count = input.order.len();
        if module_count == 0 || module_count != input.files.len() {
            return Err("project input has an invalid module order".into());
        }

        let mut sources = Self {
            configuration: input.configuration,
            files: Vec::new(),
            order: Vec::new(),
            dependencies: input.dependencies,
            dependency_features: input.dependency_features,
            alibs: input.alibs,
            artifacts: input.artifacts,
            rebuilt_dependencies: BTreeSet::new(),
            referenced_artifacts: BTreeSet::new(),
        };
        let mut markers = BTreeSet::new();
        let mut used_files = HashSet::new();
        for input in input.files {
            sources.add_file(input.path, input.text);
        }
        for (index, ModuleInput { file, module }) in input.order.into_iter().enumerate() {
            let valid = match module.as_slice() {
                [root] => root == LOCAL && index + 1 == module_count,
                [root, name] if root == ARTIFACTS => {
                    index + 1 != module_count && sources.configuration.artifacts.contains(name)
                }
                [root, name, ..] => {
                    index + 1 != module_count
                        && (root == LOCAL || (root == DEPS && sources.dependencies.contains(name)))
                }
                [] => false,
            };
            if !valid || !markers.insert(module.clone()) {
                return Err("project input has an invalid module path or order".into());
            }
            if file >= module_count || !used_files.insert(file) {
                return Err("project input has an invalid module file index".into());
            }
            sources.order.push(ModuleInput { file, module });
        }
        Ok(sources)
    }

    pub(crate) fn entry(&self) -> &Path {
        &self.files[self.order.last().expect("project entry").file].path
    }

    pub(crate) fn source_at(&self, pos: Pos) -> &Path {
        let index = self.files.partition_point(|file| file.line <= pos.line);
        index.checked_sub(1).map_or(self.entry(), |index| &self.files[index].path)
    }

    pub fn target(&self) -> &str {
        &self.configuration.target
    }

    pub fn referenced_artifacts(&self) -> &BTreeSet<String> {
        &self.referenced_artifacts
    }

    fn add_file(&mut self, path: PathBuf, text: String) -> usize {
        let index = self.files.len();
        let line = self.files.last().map_or(1, |file| file.last_line + 1);
        let last_line = line + text.bytes().filter(|&byte| byte == b'\n').count();
        self.files.push(File {
            path,
            text,
            line,
            last_line,
        });
        index
    }

    fn parse_file(&self, index: usize) -> Result<Vec<Stmt>, String> {
        let file = &self.files[index];
        parser::parse_at(&file.text, file.line).map_err(|error| self.render("error", &error))
    }

    pub fn analyze(&self) -> Result<(Vec<ir::Function>, ir::TypeTable), String> {
        self.analyze_with_exports(&[])
    }

    pub fn analyze_interpreted(&self) -> Result<(Vec<ir::Function>, ir::TypeTable), String> {
        self.analyze_target(&[], true, false, true)
    }

    pub fn analyze_for_archive(&self) -> Result<(Vec<ir::Function>, ir::TypeTable), String> {
        self.analyze_target(&[], true, true, true)
    }

    pub(crate) fn analyze_with_exports(
        &self,
        exports: &[String],
    ) -> Result<(Vec<ir::Function>, ir::TypeTable), String> {
        self.analyze_target(exports, false, false, true)
    }

    pub fn required_native_libraries(&self, exports: &[String], optimize: bool) -> Result<BTreeSet<String>, String> {
        if !self.files.iter().any(|file| file.text.contains("extern")) {
            return Ok(BTreeSet::new());
        }
        let (mut functions, _) = self.analyze_target(exports, false, false, false)?;
        Ok(ir::required_native_libraries(&mut functions, optimize))
    }

    pub fn native_interface(
        &self, library: &str, exports: &[String], optimize: bool,
    ) -> Result<(String, BTreeSet<String>), String> {
        let (mut functions, _) = self.analyze_target(exports, false, false, false)?;
        let mut declarations = format!("extern \"{library}\"\n");
        for function in &functions {
            let Some(name) = &function.export else { continue };
            declarations.push_str("    def ");
            if function.result_type != ir::TYPE_BOXED {
                write!(declarations, "{} ", crate::sema::scalar_name(function.result_type)).unwrap();
            }
            let parameters = function.export_parameters.iter().zip(&function.arg_types)
                .map(|(name, &ty)| format!("{} {name}", crate::sema::scalar_name(ty)))
                .collect::<Vec<_>>().join(", ");
            writeln!(declarations, "{name}({parameters})").unwrap();
        }
        declarations.push_str("end extern\n");
        let imports = ir::required_native_libraries(&mut functions, optimize);
        Ok((declarations, imports))
    }

    pub fn add_artifact_interfaces(&mut self, interfaces: &BTreeMap<String, String>) {
        let mut modules = Vec::with_capacity(interfaces.len());
        for (name, interface) in interfaces {
            let file = self.add_file(PathBuf::from(format!("<artifacts.{name}>")), interface.clone());
            modules.push(ModuleInput { file, module: vec![ARTIFACTS.into(), name.clone()] });
        }
        self.order.splice(..0, modules);
    }

    pub fn deploy_artifacts(&mut self, artifacts: BTreeSet<PathBuf>) {
        self.artifacts = artifacts;
    }

    pub(crate) fn artifacts(&self) -> &BTreeSet<PathBuf> {
        &self.artifacts
    }

    fn analyze_target(
        &self,
        exports: &[String],
        interpreted: bool,
        record_modules: bool,
        report_warnings: bool,
    ) -> Result<(Vec<ir::Function>, ir::TypeTable), String> {
        let target = &self.configuration.target;
        let archives: BTreeMap<_, _> = self
            .alibs
            .iter()
            .filter_map(|(alias, path)| {
                let features = self.dependency_features.get(alias)?;
                Some((alias.as_str(), alib::Library::open(path, target, features)))
            })
            .collect();
        let mut units = Vec::with_capacity(self.order.len());
        for unit in &self.order {
            let file = &self.files[unit.file];
            let cached = dependency_name(&unit.module)
                .and_then(|alias| archives.get(alias))
                .and_then(|library| library.find(&file.path, &file.text))
                .and_then(|module| module.statements(file.line));
            let code = match cached {
                Some(code) => code,
                None => self.parse_file(unit.file)?,
            };
            units.push((unit.module.clone(), code));
        }
        let (functions, types, warnings) = modules::compile(
            &units,
            self.dependencies.clone(),
            self.configuration.features.clone(),
            self.dependency_features.clone(),
            crate::driver::target_pointer_bits(target),
            target,
            exports,
            interpreted,
            record_modules,
        )
        .map_err(|error| self.render("error", &error))?;
        if report_warnings {
            for warning in warnings {
                eprintln!("{}", self.render("warning", &warning));
            }
        }
        Ok((functions, types))
    }

    fn render(&self, severity: &str, error: &Error) -> String {
        diagnostic::render_with(severity, error, |out, pos, marker, label| {
            let index = self.files.partition_point(|file| file.line <= pos.line);
            if let Some(file) = index.checked_sub(1).and_then(|i| self.files.get(i)) {
                let pos = Pos {
                    line: pos.line.saturating_sub(file.line) + 1,
                    col: pos.col,
                };
                diagnostic::Source::new(&file.path, &file.text).snippet(out, pos, marker, label);
            }
        })
    }
}

fn dependency_name(key: &[String]) -> Option<&str> {
    match key {
        [root, name, ..] if root == DEPS => Some(name),
        _ => None,
    }
}

struct Loader<'a, F> {
    root: PathBuf,
    paths: BTreeMap<String, DependencySource>,
    libraries: BTreeMap<String, (PathBuf, alib::Library)>,
    cache: Option<&'a Path>,
    resolve: F,
    conditions: Conditions,
    sources: Sources,
    loaded: HashSet<Vec<String>>,
    active: HashSet<PathBuf>,
}

impl<F: FnMut(&str) -> Result<DependencySource, String>> Loader<'_, F> {
    fn visit(
        &mut self,
        key: Vec<String>,
        path: PathBuf,
        import: Option<Pos>,
    ) -> Result<(), String> {
        if self.loaded.contains(&key) {
            return Ok(());
        }
        let identity = path
            .canonicalize()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if !self.active.insert(identity.clone()) {
            let message = format!("cyclic module import of {}", path.display());
            return Err(import.map_or(message.clone(), |pos| {
                self.sources.render("error", &Error::new(pos, message))
            }));
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let text = syntax::normalize(&text).into_owned();
        let file = self.sources.add_file(path, text);
        let imports = self.imports(&key, file)?;
        let offset = self.sources.files[file].line - 1;
        for (parts, mut pos) in imports {
            pos.line += offset;
            if modules::builtin_import(&parts) {
                continue;
            }
            if let Some(artifact) = modules::artifact_route(&key, &parts, |name| {
                self.sources.configuration.artifacts.contains(name)
            }) {
                self.sources.referenced_artifacts.insert(artifact[1].clone());
                continue;
            }
            let requested = modules::route(&key, &parts, |name| {
                self.sources.dependencies.contains(name)
            });
            if let Some((key, file)) = self.find(&requested, pos)? {
                self.visit(key, file, Some(pos))?;
            }
        }
        self.loaded.insert(key.clone());
        self.sources.order.push(ModuleInput { file, module: key });
        self.active.remove(&identity);
        Ok(())
    }

    fn imports(&mut self, key: &[String], file: usize) -> Result<alib::Imports, String> {
        let source = &self.sources.files[file];
        let target = &self.sources.configuration.target;
        let dependency = dependency_name(key).map(|name| (name, &self.paths[name].features));
        let library = match (self.cache, dependency) {
            (Some(directory), Some((name, features))) => {
                let (_, library) = self.libraries.entry(name.into()).or_insert_with(|| {
                    let path = alib::path(directory, name);
                    let library = alib::Library::open(&path, target, features);
                    (path, library)
                });
                if let Some(module) = library.find(&source.path, &source.text) {
                    return Ok(module.imports.clone());
                }
                Some(library)
            }
            _ => None,
        };
        let code = parser::parse(&source.text).map_err(|mut error| {
            let offset = source.line - 1;
            error.pos.line += offset;
            for (pos, _) in &mut error.related {
                pos.line += offset;
            }
            self.sources.render("error", &error)
        })?;
        let conditions = dependency.map(|(_, features)| Conditions::new(target, features));
        let mut imports = Vec::new();
        collect_imports(
            conditions.as_ref().unwrap_or(&self.conditions),
            &code,
            &mut BTreeMap::new(),
            &mut imports,
        );
        if let Some(library) = library
            && let Some(path) = source.path.to_str()
        {
            library.insert(
                path,
                alib::CompiledModule::new(source.text.clone(), imports.clone(), &code),
            );
        }
        Ok(imports)
    }

    fn find(
        &mut self,
        requested: &[String],
        pos: Pos,
    ) -> Result<Option<(Vec<String>, PathBuf)>, String> {
        let (root, from, library) = match requested {
            [first, name, ..] if first == DEPS => {
                if !self.sources.dependencies.contains(name) {
                    return Ok(None);
                }
                let path = match self.paths.entry(name.clone()) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        let path = (self.resolve)(name).map_err(|error| {
                            self.sources.render("error", &Error::new(pos, error))
                        })?;
                        entry.insert(path)
                    }
                };
                (path.root.join("src"), 2, path.library.clone())
            }
            [first, ..] if first == LOCAL => (self.root.clone(), 1, None),
            _ => return Ok(None),
        };
        for end in (from..=requested.len()).rev() {
            let mut path = root.clone();
            for component in &requested[from..end] {
                if !component
                    .chars()
                    .all(|ch| ch.is_alphanumeric() || ch == '_')
                {
                    return Ok(None);
                }
                path.push(component);
            }
            if end == from {
                if let Some(file) = library.filter(|file| file.is_file()) {
                    return Ok(Some((requested[..end].to_vec(), file)));
                }
                break;
            }
            let file = path.with_extension("ax");
            let index = path.join("mod.ax");
            let selected = match (file.is_file(), index.is_file()) {
                (true, true) => {
                    let error = Error::new(
                        pos,
                        format!(
                            "module found at both {} and {}",
                            file.display(),
                            index.display()
                        ),
                    );
                    return Err(self.sources.render("error", &error));
                }
                (true, false) => file,
                (false, true) => index,
                (false, false) => continue,
            };
            return Ok(Some((requested[..end].to_vec(), selected)));
        }
        Ok(None)
    }
}

fn collect_imports(
    conditions: &Conditions,
    code: &[Stmt],
    names: &mut Imports,
    imports: &mut Vec<(Vec<String>, Pos)>,
) {
    use StmtKind::*;
    for stmt in code {
        match &stmt.kind {
            Function(function) => {
                names.insert(function.name.clone(), None);
            }
            Macro(name, ..) => {
                names.insert(name.clone(), None);
            }
            _ => {}
        }
    }
    for stmt in code {
        let mut walk =
            |code: &[Stmt], names: &mut Imports| collect_imports(conditions, code, names, imports);
        match &stmt.kind {
            Use(paths) => {
                for (parts, alias) in paths {
                    let expanded = if let Some(Some(prefix)) = names.get(&parts[0]) {
                        prefix.iter().chain(&parts[1..]).cloned().collect()
                    } else {
                        parts.clone()
                    };
                    let local = alias.as_ref().unwrap_or_else(|| parts.last().unwrap());
                    imports.push((expanded.clone(), stmt.pos));
                    names.insert(local.clone(), Some(expanded));
                }
            }
            Decl(decl) => {
                for (name, _) in &decl.targets {
                    names.insert(name.clone(), None);
                }
            }
            MultiDecl(_, bindings, _) => {
                for name in bindings {
                    names.insert(name.clone(), None);
                }
            }
            Function(function) => {
                let mut inner = names.clone();
                inner.extend(
                    function
                        .params
                        .iter()
                        .map(|param| (param.name.clone(), None)),
                );
                walk(&function.body, &mut inner);
            }
            Impl(_, methods) => {
                for method in methods {
                    let mut inner = names.clone();
                    inner.extend(method.params.iter().map(|param| (param.name.clone(), None)));
                    walk(&method.body, &mut inner);
                }
            }
            For(counter, _, body) => {
                let mut inner = names.clone();
                inner.insert(counter.clone(), None);
                walk(body, &mut inner);
            }
            ThreePartFor { init, next, body, .. } => {
                let mut inner = names.clone();
                walk(std::slice::from_ref(init.as_ref()), &mut inner);
                walk(std::slice::from_ref(next.as_ref()), &mut inner.clone());
                walk(body, &mut inner);
            }
            Macro(_, args, body) => {
                let mut inner = names.clone();
                inner.extend(args.iter().cloned().map(|name| (name, None)));
                walk(body, &mut inner);
            }
            While(_, body) | Loop(body) | Unsafe(body) | JumpBlock(_, body) => {
                walk(body, &mut names.clone());
            }
            If(arms, fallback) => {
                let mut otherwise: &[Stmt] = fallback;
                for (condition, body) in arms {
                    match conditions.source(condition, names) {
                        Some(false) => {}
                        Some(true) => {
                            otherwise = body;
                            break;
                        }
                        None => walk(body, &mut names.clone()),
                    }
                }
                walk(otherwise, &mut names.clone());
            }
            Switch(_, arms) => {
                for (_, body) in arms {
                    walk(body, &mut names.clone());
                }
            }
            Try(body, handlers) => {
                walk(body, &mut names.clone());
                for handler in handlers {
                    let mut inner = names.clone();
                    if let Some(name) = &handler.name {
                        inner.insert(name.clone(), None);
                    }
                    walk(&handler.body, &mut inner);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_imports_follow_axtra_conditions_and_aliases() {
        let selected = BTreeSet::from(["gui".into()]);
        let conditions = Conditions::new("x86_64-pc-windows-msvc", &selected);
        let code = parser::parse(
            r#"use sys.os as platform
use sys.feature as has
if platform == "windows" and has("gui")
    use enabled.open
else
    use disabled.open
end if
def example(str platform)
    if platform == "other"
        use dynamic.open
    end if
end def
"#,
        )
        .unwrap();
        let mut imports = Vec::new();
        collect_imports(&conditions, &code, &mut Imports::new(), &mut imports);
        let paths: Vec<_> = imports
            .into_iter()
            .map(|(path, _)| path.join("."))
            .collect();
        assert_eq!(
            paths,
            ["sys.os", "sys.feature", "enabled.open", "dynamic.open"]
        );
    }
}
