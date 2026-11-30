use crate::project::{MANIFEST, Project, at, find_manifest};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use toml::{Table, Value};

struct Document {
    path: PathBuf,
    text: String,
    table: Table,
}

impl Document {
    fn read(path: PathBuf) -> Result<Self, String> {
        let text = fs::read_to_string(&path).map_err(|err| at(&path, err))?;
        let table = toml::from_str(&text).map_err(|err| at(&path, err))?;
        Ok(Self { path, text, table })
    }

    fn root(&self) -> &Path {
        self.path.parent().expect("absolute manifest path")
    }

    fn package(&self) -> Option<&Table> {
        self.table.get("package")?.as_table()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Workspace {
    #[serde(default)]
    members: Vec<String>,
    default_members: Option<Vec<String>>,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default)]
    package: Table,
    #[serde(default)]
    dependencies: Table,
}

pub fn locate(manifest: Option<&Path>) -> Result<PathBuf, String> {
    match manifest {
        Some(path) => {
            if path.file_name().is_none_or(|name| name != MANIFEST) {
                return Err(format!("expected a path to {MANIFEST}"));
            }
            std::path::absolute(path).map_err(|err| at(path, err))
        }
        None => find_manifest(),
    }
}

pub fn metadata(path: PathBuf) -> Result<String, String> {
    Ok(Document::read(path)?.text)
}

pub fn projects(path: PathBuf, selected: Option<&str>, all: bool) -> Result<Vec<Project>, String> {
    select_projects(Document::read(path)?, selected, all, false)
}

pub fn artifact_project(path: PathBuf) -> Result<Project, String> {
    let nearest = Document::read(path)?;
    if nearest.package().is_none() {
        return Err(at(
            &nearest.path,
            "artifact project must name a package directory",
        ));
    }
    select_projects(nearest, None, false, true)?
        .pop()
        .ok_or_else(|| "artifact entry has no project".into())
}

fn select_projects(
    nearest: Document,
    selected: Option<&str>,
    all: bool,
    nearest_only: bool,
) -> Result<Vec<Project>, String> {
    let nearest_identity = canonical(&nearest.path)?;
    let declared = nearest.package().and_then(|table| table.get("workspace"));
    let explicit_root = declared
        .map(|value| {
            value
                .as_str()
                .map(Path::new)
                .ok_or("package.workspace must be a path")
        })
        .transpose()?;
    if explicit_root.is_some() && nearest.table.contains_key("workspace") {
        return Err(
            "package.workspace points to another manifest while this project declares a workspace"
                .into(),
        );
    }

    let located = if nearest.table.contains_key("workspace") {
        let root = Document::read(nearest.path.clone())?;
        Some(read_workspace(root)?)
    } else if let Some(path) = explicit_root {
        let root = Document::read(nearest.root().join(path).join(MANIFEST))?;
        let info = read_workspace(root)?;
        if !info
            .2
            .iter()
            .any(|path| canonical(path).is_ok_and(|path| path == nearest_identity))
        {
            return Err(at(&nearest.path, "project is not listed in its workspace"));
        }
        Some(info)
    } else {
        find_workspace(nearest.root(), &nearest_identity)?
    };

    let Some((root, workspace, mut members)) = located else {
        if all {
            return Err(at(&nearest.path, "project does not belong to a workspace"));
        }
        let package = nearest
            .package()
            .and_then(|table| table.get("name"))
            .and_then(Value::as_str);
        if let Some(selected) = selected
            && package != Some(selected)
        {
            return Err(format!("unknown package {selected:?}"));
        }
        return Ok(vec![into_project(nearest, None)?]);
    };

    if !all && selected.is_none() {
        if nearest_only || canonical(&root.path)? != nearest_identity {
            members = vec![nearest.path.clone()];
        } else if let Some(defaults) = &workspace.default_members {
            let wanted = expand_members(root.root(), defaults)?;
            let set: BTreeSet<_> = members
                .iter()
                .map(|path| canonical(path))
                .collect::<Result<_, _>>()?;
            for path in &wanted {
                if !set.contains(&canonical(path)?) {
                    return Err(at(
                        &root.path,
                        format!("default member {} is outside the workspace", path.display()),
                    ));
                }
            }
            members = wanted;
        } else if root.package().is_some() {
            members = vec![root.path.clone()];
        }
    }

    let mut result = Vec::new();
    let mut names = BTreeSet::new();
    for path in members {
        let package = Document::read(path)?;
        let name = package
            .package()
            .and_then(|table| table.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(|| at(&package.path, "workspace member needs package.name"))?;
        if !names.insert(name.to_string()) {
            return Err(at(
                &package.path,
                format!("duplicate workspace package {name:?}"),
            ));
        }
        if selected.is_none_or(|selected| selected == name) {
            result.push(into_project(package, Some((&root, &workspace)))?);
        }
    }
    if result.is_empty() {
        return Err(selected.map_or_else(
            || "workspace has no selected packages".into(),
            |name| format!("unknown workspace package {name:?}"),
        ));
    }
    Ok(result)
}

fn find_workspace(
    start: &Path,
    member: &Path,
) -> Result<Option<(Document, Workspace, Vec<PathBuf>)>, String> {
    for directory in start.ancestors().skip(1) {
        let path = directory.join(MANIFEST);
        if !path.is_file() {
            continue;
        }
        let root = Document::read(path)?;
        if !root.table.contains_key("workspace") {
            continue;
        }
        let info = read_workspace(root)?;
        if info
            .2
            .iter()
            .any(|path| canonical(path).is_ok_and(|path| path == member))
        {
            return Ok(Some(info));
        }
    }
    Ok(None)
}

fn read_workspace(root: Document) -> Result<(Document, Workspace, Vec<PathBuf>), String> {
    let workspace: Workspace = root
        .table
        .get("workspace")
        .cloned()
        .ok_or_else(|| at(&root.path, "expected a workspace table"))?
        .try_into()
        .map_err(|err| at(&root.path, err))?;
    let excluded: BTreeSet<_> = expand_members(root.root(), &workspace.exclude)?
        .into_iter()
        .filter_map(|path| canonical(&path).ok())
        .collect();
    let mut members = Vec::new();
    let mut seen = BTreeSet::new();
    if root.package().is_some() {
        members.push(root.path.clone());
        seen.insert(canonical(&root.path)?);
    }
    for member in expand_members(root.root(), &workspace.members)? {
        let identity = canonical(&member)?;
        if !excluded.contains(&identity) && seen.insert(identity) {
            members.push(member);
        }
    }
    Ok((root, workspace, members))
}

fn expand_members(root: &Path, patterns: &[String]) -> Result<Vec<PathBuf>, String> {
    let mut results = Vec::new();
    for pattern in patterns {
        if pattern.is_empty()
            || Path::new(pattern).has_root()
            || matches!(
                Path::new(pattern).components().next(),
                Some(Component::Prefix(_))
            )
        {
            return Err(format!(
                "workspace member path {pattern:?} must be relative"
            ));
        }
        let mut candidates = vec![root.to_path_buf()];
        for component in Path::new(pattern).components() {
            let component = component.as_os_str();
            let Some(pattern) = component
                .to_str()
                .filter(|component| component.contains('*'))
            else {
                for candidate in &mut candidates {
                    candidate.push(component);
                }
                continue;
            };
            let mut next = Vec::new();
            for candidate in candidates {
                let entries = match fs::read_dir(&candidate) {
                    Ok(entries) => entries,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(at(&candidate, error)),
                };
                for entry in entries {
                    let entry = entry.map_err(|err| at(&candidate, err))?;
                    if entry
                        .file_type()
                        .map_err(|err| at(&entry.path(), err))?
                        .is_dir()
                        && entry
                            .file_name()
                            .to_str()
                            .is_some_and(|name| matches_component(pattern, name))
                    {
                        next.push(entry.path());
                    }
                }
            }
            candidates = next;
        }
        let wildcard = pattern.contains('*');
        results.extend(
            candidates
                .into_iter()
                .map(|path| path.join(MANIFEST))
                .filter(|path| !wildcard || path.is_file()),
        );
    }
    results.sort();
    results.dedup();
    Ok(results)
}

fn matches_component(pattern: &str, text: &str) -> bool {
    let (Some((first, tail)), Some((middle, last))) =
        (pattern.split_once('*'), pattern.rsplit_once('*'))
    else {
        return pattern == text;
    };
    let Some(mut text) = text
        .strip_prefix(first)
        .and_then(|rest| rest.strip_suffix(last))
    else {
        return false;
    };
    if !middle.contains('*') {
        return true;
    }
    for part in tail[..tail.len() - last.len()].split('*') {
        let Some((_, rest)) = text.split_once(part) else {
            return false;
        };
        text = rest;
    }
    true
}

fn into_project(
    mut member: Document,
    workspace: Option<(&Document, &Workspace)>,
) -> Result<Project, String> {
    let fail = |error: String| at(&member.path, error);
    let workspace_manifest = member.table.remove("workspace").is_some();
    if let Some(package) = member
        .table
        .get_mut("package")
        .and_then(Value::as_table_mut)
    {
        package.remove("workspace");
        let root_data = workspace.map(|(_, workspace)| &workspace.package);
        for (field, value) in package {
            if value
                .as_table()
                .and_then(|table| table.get("workspace"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                if value.as_table().is_some_and(|table| table.len() != 1) {
                    return Err(fail(format!(
                        "package.{field} can only specify workspace = true when inherited"
                    )));
                }
                let mut inherited = root_data
                    .and_then(|data| data.get(field))
                    .cloned()
                    .ok_or_else(|| fail(format!("workspace.package has no {field} to inherit")))?;
                if matches!(field.as_str(), "readme" | "license-file")
                    && let (Some((root, _)), Some(path)) = (workspace, inherited.as_str())
                {
                    inherited =
                        Value::String(root.root().join(path).to_string_lossy().into_owned());
                }
                *value = inherited;
            }
        }
    }
    inherit_dependencies(&mut member.table, workspace).map_err(fail)?;
    if let Some(rules) = member.table.get_mut("when").and_then(Value::as_array_mut) {
        for rule in rules.iter_mut().filter_map(Value::as_table_mut) {
            inherit_dependencies(rule, workspace).map_err(fail)?;
        }
    }

    if let Some((root, _)) = workspace
        && !workspace_manifest
        && let Some(defaults) = root.table.get("profile").and_then(Value::as_table)
    {
        let profiles = member
            .table
            .entry("profile")
            .or_insert_with(|| Value::Table(Table::new()));
        let profiles = profiles
            .as_table_mut()
            .ok_or_else(|| fail("profile must be a table".into()))?;
        for (name, value) in defaults {
            if let Some(defined) = profiles.get_mut(name) {
                if let (Some(defined), Some(defaults)) = (defined.as_table_mut(), value.as_table())
                {
                    for (key, value) in defaults {
                        defined.entry(key.as_str()).or_insert_with(|| value.clone());
                    }
                }
            } else {
                profiles.insert(name.clone(), value.clone());
            }
        }
    }
    Project::from_table(member.path, member.table)
}

fn inherit_dependencies(
    table: &mut Table,
    workspace: Option<(&Document, &Workspace)>,
) -> Result<(), String> {
    for key in ["dependencies", "dev-dependencies"] {
        if let Some(dependencies) = table.get_mut(key).and_then(Value::as_table_mut) {
            for (name, value) in dependencies {
                let Some(fields) = value.as_table() else {
                    continue;
                };
                if fields.get("workspace").and_then(Value::as_bool) != Some(true) {
                    continue;
                }
                let optional = fields.get("optional").cloned();
                let default = fields.get("default-features").cloned();
                let extra_features = fields.get("features");
                if fields.keys().any(|key| {
                    !matches!(
                        key.as_str(),
                        "workspace" | "optional" | "features" | "default-features"
                    )
                }) {
                    return Err(format!(
                        "inherited dependency {name:?} can adjust optional, features, and default-features"
                    ));
                }
                let Some((root, workspace)) = workspace else {
                    return Err(format!("dependency {name:?} needs a workspace"));
                };
                let mut source = workspace
                    .dependencies
                    .get(name)
                    .and_then(Value::as_table)
                    .cloned()
                    .ok_or_else(|| format!("workspace.dependencies has no {name:?} to inherit"))?;
                if let Some(path) = source.get("path").and_then(Value::as_str) {
                    let absolute = root
                        .root()
                        .join(path)
                        .to_str()
                        .ok_or_else(|| format!("dependency {name:?} path is not valid Unicode"))?
                        .to_string();
                    source.insert("path".into(), Value::String(absolute));
                }
                if let Some(extra_features) = extra_features {
                    let extra = extra_features
                        .as_array()
                        .ok_or_else(|| format!("dependency {name:?} features must be an array"))?;
                    let configured = source
                        .entry("features")
                        .or_insert_with(|| Value::Array(Vec::new()));
                    configured
                        .as_array_mut()
                        .ok_or_else(|| {
                            format!("workspace dependency {name:?} features must be an array")
                        })?
                        .extend(extra.iter().cloned());
                }
                if let Some(default) = default {
                    source.insert("default-features".into(), default);
                }
                if let Some(optional) = optional {
                    source.insert("optional".into(), optional);
                }
                *value = Value::Table(source);
            }
        }
    }
    Ok(())
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize().map_err(|err| at(path, err))
}
