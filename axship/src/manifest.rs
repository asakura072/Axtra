use axc::driver::{BackendArgs, LibraryKind, Optimization};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub type Dependencies = BTreeMap<String, Dependency>;
pub type Artifacts = BTreeMap<String, Artifact>;

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Manifest {
    pub package: Package,
    #[serde(default)]
    pub build: Build,
    #[serde(default)]
    pub dependencies: Dependencies,
    #[serde(default)]
    pub dev_dependencies: Dependencies,
    #[serde(default)]
    pub artifacts: Artifacts,
    pub lib: Option<Library>,
    #[serde(default)]
    pub bin: Vec<Target>,
    #[serde(default)]
    pub example: Vec<Target>,
    #[serde(default)]
    pub test: Vec<Target>,
    #[serde(default)]
    pub bench: Vec<Target>,
    #[serde(default)]
    pub features: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub profile: BTreeMap<String, Profile>,
    #[serde(default)]
    pub when: Vec<When>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub name: String,
    #[serde(rename = "default-run")]
    pub default_run: Option<String>,
    #[serde(rename = "axtra-version")]
    pub axtra_version: Option<String>,
    pub autolib: Option<bool>,
    pub autobins: Option<bool>,
    pub autoexamples: Option<bool>,
    pub autotests: Option<bool>,
    pub autobenches: Option<bool>,

    // These fields are package metadata, available in axship metadata.
    pub version: Option<String>,
    #[serde(rename = "authors")]
    _authors: Option<Vec<String>>,
    #[serde(rename = "description")]
    _description: Option<String>,
    #[serde(rename = "documentation")]
    _documentation: Option<String>,
    #[serde(rename = "readme")]
    _readme: Option<Readme>,
    #[serde(rename = "homepage")]
    _homepage: Option<String>,
    #[serde(rename = "repository")]
    _repository: Option<String>,
    #[serde(rename = "license")]
    _license: Option<String>,
    #[serde(rename = "license-file")]
    _license_file: Option<PathBuf>,
    #[serde(rename = "keywords")]
    _keywords: Option<Vec<String>>,
    #[serde(rename = "categories")]
    _categories: Option<Vec<String>>,
    #[serde(rename = "metadata")]
    _metadata: Option<toml::Table>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(untagged)]
enum Readme {
    Path(PathBuf),
    Enabled(bool),
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Build {
    pub entry: Option<PathBuf>,
    pub target: Option<String>,
    pub target_dir: Option<PathBuf>,
    pub static_crt: Option<bool>,
    pub opt_level: Option<Level>,
    #[serde(default)]
    pub library_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub backend: Backend,
}

impl Build {
    pub fn apply(&mut self, patch: &Build) {
        if let Some(entry) = &patch.entry {
            self.entry = Some(entry.clone());
        }
        if let Some(target_dir) = &patch.target_dir {
            self.target_dir = Some(target_dir.clone());
        }
        self.static_crt = patch.static_crt.or(self.static_crt);
        self.opt_level = patch.opt_level.or(self.opt_level);
        self.library_dirs.extend(patch.library_dirs.iter().cloned());
        self.backend.extend(&patch.backend);
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub path: Option<PathBuf>,
    pub kind: Option<LibraryKind>,
    #[serde(default)]
    pub exports: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Target {
    pub name: String,
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub required_features: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    url: Option<String>,
    path: Option<PathBuf>,
    rev: Option<String>,
    tag: Option<String>,
    branch: Option<String>,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(rename = "default-features")]
    pub default_features: Option<bool>,
}

impl Dependency {
    pub fn location(&self) -> ProjectLocation<'_> {
        ProjectLocation {
            path: self.path.as_deref(),
            url: self.url.as_deref(),
            rev: self.rev.as_deref(),
            tag: self.tag.as_deref(),
            branch: self.branch.as_deref(),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Artifact {
    url: Option<String>,
    path: Option<PathBuf>,
    rev: Option<String>,
    tag: Option<String>,
    branch: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    pub default_features: Option<bool>,
}

impl Artifact {
    pub fn location(&self) -> ProjectLocation<'_> {
        ProjectLocation {
            path: self.path.as_deref(),
            url: self.url.as_deref(),
            rev: self.rev.as_deref(),
            tag: self.tag.as_deref(),
            branch: self.branch.as_deref(),
        }
    }
}

pub struct ProjectLocation<'a> {
    pub path: Option<&'a Path>,
    pub url: Option<&'a str>,
    pub rev: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub branch: Option<&'a str>,
}

impl ProjectLocation<'_> {
    pub fn revision(&self) -> Option<String> {
        self.rev
            .map(str::to_owned)
            .or_else(|| self.tag.map(|tag| format!("refs/tags/{tag}")))
            .or_else(|| self.branch.map(|branch| format!("refs/remotes/origin/{branch}")))
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Profile {
    pub inherits: Option<String>,
    pub opt_level: Option<Level>,
    pub static_crt: Option<bool>,
    #[serde(default)]
    pub backend: Backend,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "LevelValue")]
pub struct Level(pub Optimization);

#[derive(Deserialize)]
#[serde(untagged)]
enum LevelValue {
    Number(u8),
    Size(String),
}

impl TryFrom<LevelValue> for Level {
    type Error = &'static str;

    fn try_from(value: LevelValue) -> Result<Self, Self::Error> {
        let optimization = match value {
            LevelValue::Number(0) => Optimization::O0,
            LevelValue::Number(1) => Optimization::O1,
            LevelValue::Number(2) => Optimization::O2,
            LevelValue::Number(3) => Optimization::O3,
            LevelValue::Size(mode) if mode == "s" => Optimization::Size,
            LevelValue::Size(mode) if mode == "z" => Optimization::MinSize,
            _ => return Err("opt-level must be 0, 1, 2, 3, 's', or 'z'"),
        };
        Ok(Self(optimization))
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Backend {
    #[serde(default)]
    driver_args: Vec<String>,
    #[serde(default)]
    llvm_args: Vec<String>,
    #[serde(default)]
    linker_args: Vec<String>,
    #[serde(default)]
    opt_args: Vec<String>,
    #[serde(default)]
    llc_args: Vec<String>,
}

impl Backend {
    pub fn extend(&mut self, source: &Self) {
        self.driver_args.extend(source.driver_args.iter().cloned());
        self.llvm_args.extend(source.llvm_args.iter().cloned());
        self.linker_args.extend(source.linker_args.iter().cloned());
        self.opt_args.extend(source.opt_args.iter().cloned());
        self.llc_args.extend(source.llc_args.iter().cloned());
    }

    pub fn arguments(&self) -> Result<BackendArgs, String> {
        let mut result = BackendArgs::default();
        for (flag, items) in [
            ("--driver-arg", &self.driver_args),
            ("--llvm-arg", &self.llvm_args),
            ("--linker-arg", &self.linker_args),
            ("--opt-arg", &self.opt_args),
            ("--llc-arg", &self.llc_args),
        ] {
            for item in items {
                result.parse(&format!("{flag}={item}"), &mut std::iter::empty())?;
            }
        }
        Ok(result)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct When {
    #[serde(rename = "if")]
    pub condition: String,
    #[serde(default)]
    pub build: Build,
    #[serde(default)]
    pub dependencies: Dependencies,
    #[serde(default)]
    pub dev_dependencies: Dependencies,
    #[serde(default)]
    pub artifacts: Artifacts,
}

#[derive(Default)]
pub struct Features {
    pub enabled: BTreeSet<String>,
    pub dependencies: BTreeSet<String>,
}

impl Manifest {
    pub fn features(
        &self,
        requested: &[String],
        with_default: bool,
        all: bool,
    ) -> Result<Features, String> {
        let optional: BTreeSet<_> = self
            .dependency_tables()
            .flat_map(|deps| deps.iter())
            .filter(|(_, dep)| dep.optional)
            .map(|(name, _)| name.as_str())
            .collect();
        select_features(&self.features, &optional, requested, with_default, all)
    }

    pub fn dependency_tables(&self) -> impl Iterator<Item = &Dependencies> {
        [&self.dependencies, &self.dev_dependencies]
            .into_iter()
            .chain(
                self.when
                    .iter()
                    .flat_map(|rule| [&rule.dependencies, &rule.dev_dependencies]),
            )
    }

    pub fn artifact_tables(&self) -> impl Iterator<Item = &Artifacts> {
        std::iter::once(&self.artifacts).chain(self.when.iter().map(|rule| &rule.artifacts))
    }
}

pub fn select_features(
    declared: &BTreeMap<String, Vec<String>>,
    optional: &BTreeSet<&str>,
    requested: &[String],
    with_default: bool,
    all: bool,
) -> Result<Features, String> {
    // Validate the entire feature graph, including the edges for features
    // that are not enabled for this invocation.
    for (name, values) in declared {
        for value in values {
            if let Some(alias) = value.strip_prefix("dep:") {
                if !optional.contains(alias) {
                    return Err(format!(
                        "feature {name:?} refers to non-optional dependency {alias:?}"
                    ));
                }
            } else if !declared.contains_key(value) && !optional.contains(value.as_str()) {
                return Err(format!(
                    "feature {name:?} refers to unknown feature {value:?}"
                ));
            }
        }
    }

    let mut pending: Vec<_> = requested.iter().map(String::as_str).collect();
    if with_default && declared.contains_key("default") {
        pending.push("default");
    }
    if all {
        pending.extend(declared.keys().map(String::as_str));
        pending.extend(optional.iter().copied());
    }
    let mut selected = Features::default();
    while let Some(name) = pending.pop() {
        if let Some(alias) = name.strip_prefix("dep:") {
            if !optional.contains(alias) {
                return Err(format!("unknown optional dependency {alias:?}"));
            }
            selected.dependencies.insert(alias.into());
        } else if let Some(children) = declared.get(name) {
            if selected.enabled.insert(name.into()) {
                pending.extend(children.iter().map(String::as_str));
            }
            if all && optional.contains(name) {
                selected.dependencies.insert(name.into());
            }
        } else if optional.contains(name) {
            selected.enabled.insert(name.into());
            selected.dependencies.insert(name.into());
        } else {
            return Err(format!("unknown feature {name:?}"));
        }
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_explicit_groups_enable_their_optional_dependencies() {
        let features = BTreeMap::from([
            ("default".into(), vec!["aggregate".into()]),
            ("aggregate".into(), vec!["dep:unicode".into()]),
        ]);
        let optional = BTreeSet::from(["unicode"]);
        let names = select_features(&features, &optional, &[], true, false).unwrap();
        assert!(names.enabled.contains("aggregate"));
        assert!(names.dependencies.contains("unicode"));
        let names = select_features(&features, &optional, &[], false, false).unwrap();
        assert!(names.enabled.is_empty());
        assert!(names.dependencies.is_empty());
    }
}
