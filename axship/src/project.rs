use crate::manifest::{
    Artifact, Artifacts, Build, Dependencies, Library, Manifest, ProjectLocation, Target,
};
use axc::driver::{self, Optimization};
use axc::project::{Configuration, DependencySource, Sources};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

pub const MANIFEST: &str = "Axship.toml";
const DEFAULT_ENTRY: &str = "src/main.ax";

pub struct Project {
    pub root: PathBuf,
    location: PathBuf,
    manifest: Manifest,
}

pub struct BuildConfig<'a> {
    pub profile: &'a str,
    pub release: bool,
    pub host: bool,
    pub static_crt: Option<bool>,
    pub features: &'a [String],
    pub default_features: bool,
    pub all_features: bool,
    pub development: bool,
}

pub struct Resolved<'a> {
    project: &'a Project,
    pub build: Build,
    pub target: &'a str,
    pub explicit_target: bool,
    pub optimization: Optimization,
    pub profile: &'a str,
    pub profile_directory: &'a str,
    pub features: BTreeSet<String>,
    configuration: Configuration,
    dependencies: Dependencies,
    artifacts: Artifacts,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Binary,
    Example,
    Test,
    Bench,
    Library,
}

impl Kind {
    fn source_directory(self) -> &'static str {
        match self {
            Self::Binary => "src/bin",
            Self::Example => "examples",
            Self::Test => "tests",
            Self::Bench => "benches",
            Self::Library => "src",
        }
    }

    pub fn artifact_directory(self) -> Option<&'static str> {
        match self {
            Self::Binary | Self::Library => None,
            _ => Some(self.source_directory()),
        }
    }
}

pub struct Entry {
    pub name: String,
    pub source: PathBuf,
}

impl Project {
    pub fn from_table(location: PathBuf, table: toml::Table) -> Result<Self, String> {
        let manifest: Manifest = toml::Value::Table(table)
            .try_into()
            .map_err(|err| at(&location, err))?;
        let fail = |error| at(&location, error);
        validate_name(&manifest.package.name).map_err(fail)?;
        if let Some(version) = &manifest.package.axtra_version {
            let requested = version_parts(version)?;
            let installed = version_parts(env!("CARGO_PKG_VERSION"))?;
            if requested > installed {
                return Err(fail(format!("package needs Axtra {version} or later")));
            }
        }
        for table in manifest.dependency_tables() {
            for (name, dependency) in table {
                dependency
                    .location()
                    .validate("dependency", name)
                    .map_err(fail)?;
            }
        }
        for table in manifest.artifact_tables() {
            for (name, artifact) in table {
                artifact.location().validate("artifact", name).map_err(fail)?;
            }
        }
        let root = location
            .parent()
            .expect("absolute manifest path")
            .to_path_buf();
        Ok(Self {
            root,
            location,
            manifest,
        })
    }

    pub fn package_label(&self) -> String {
        let package = &self.manifest.package;
        package_label(&package.name, package.version.as_deref())
    }

    pub fn resolve_artifact<'a>(
        &'a self,
        parent: &Resolved<'a>,
        artifact: &'a Artifact,
    ) -> Result<Resolved<'a>, String> {
        let inherits_profile = matches!(parent.profile, "dev" | "release" | "test" | "bench")
            || self.manifest.profile.contains_key(parent.profile);
        let profile = if inherits_profile { parent.profile } else { "dev" };
        let mut settings = self.resolve(Some(parent.target), BuildConfig {
            profile,
            release: false,
            host: false,
            static_crt: parent.build.static_crt,
            features: &artifact.features,
            default_features: artifact.default_features != Some(false),
            all_features: false,
            development: false,
        })?;
        if !inherits_profile {
            settings.optimization = parent.optimization;
        }
        Ok(settings)
    }

    pub fn resolve<'a>(
        &'a self,
        cli_target: Option<&'a str>,
        options: BuildConfig<'a>,
    ) -> Result<Resolved<'a>, String> {
        self.resolve_settings(cli_target, options)
            .map_err(|err| at(&self.location, err))
    }

    fn resolve_settings<'a>(
        &'a self,
        cli_target: Option<&'a str>,
        options: BuildConfig<'a>,
    ) -> Result<Resolved<'a>, String> {
        let manifest = &self.manifest;
        let configured_target = if options.host {
            None
        } else {
            cli_target.or(manifest.build.target.as_deref())
        };
        let target = driver::rust_target_name(configured_target)?;
        let features = manifest.features(
            options.features,
            options.default_features,
            options.all_features,
        )?;
        let configuration = Configuration::new(target, features.enabled.clone());
        let mut build = manifest.build.clone();
        let mut dependencies = manifest.dependencies.clone();
        let mut artifacts = manifest.artifacts.clone();
        if options.development {
            dependencies.extend(manifest.dev_dependencies.clone());
        }
        for (index, rule) in manifest.when.iter().enumerate() {
            if rule.build.target.is_some() {
                return Err(format!("when #{} cannot set build.target", index + 1));
            }
            let matches = configuration.condition(&rule.condition).map_err(|error| {
                format!("when #{} has an invalid if expression ({error})", index + 1)
            })?;
            if matches {
                build.apply(&rule.build);
                dependencies.extend(rule.dependencies.clone());
                artifacts.extend(rule.artifacts.clone());
                if options.development {
                    dependencies.extend(rule.dev_dependencies.clone());
                }
            }
        }
        dependencies.retain(|name, dep| !dep.optional || features.dependencies.contains(name));
        let profile = if options.release {
            "release"
        } else {
            options.profile
        };
        let optimization = self.apply_profile(profile, &mut build, &mut BTreeSet::new())?;
        build.static_crt = options.static_crt.or(build.static_crt);
        if let Some(entry) = &build.entry {
            relative(entry, "build.entry")?;
        }
        if build
            .target_dir
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            return Err("build.target-dir must not be empty".into());
        }
        let profile_directory = match profile {
            "dev" | "test" => "debug",
            "bench" | "release" => "release",
            other => other,
        };
        Ok(Resolved {
            project: self,
            target,
            explicit_target: configured_target.is_some(),
            profile,
            profile_directory,
            optimization,
            build,
            features: features.enabled,
            configuration,
            dependencies,
            artifacts,
        })
    }

    fn apply_profile<'a>(
        &'a self,
        name: &'a str,
        build: &mut Build,
        pending: &mut BTreeSet<&'a str>,
    ) -> Result<Optimization, String> {
        validate_name(name)?;
        if !pending.insert(name) {
            return Err(format!("cyclic inheritance for profile {name:?}"));
        }
        let known = matches!(name, "dev" | "release" | "test" | "bench");
        let profile = self.manifest.profile.get(name);
        if !known && profile.is_none() {
            return Err(format!("unknown profile {name:?}"));
        }
        let base = match name {
            "dev" => None,
            "release" => None,
            "test" => Some("dev"),
            "bench" => Some("release"),
            _ => None,
        };
        let parent = profile
            .and_then(|profile| profile.inherits.as_deref())
            .or(base);
        let mut optimization = if let Some(parent) = parent {
            self.apply_profile(parent, build, pending)?
        } else if known {
            build
                .opt_level
                .map(|level| level.0)
                .unwrap_or(if name == "release" {
                    Optimization::O3
                } else {
                    Optimization::O0
                })
        } else {
            return Err(format!("custom profile {name:?} needs inherits"));
        };
        if let Some(profile) = profile {
            if let Some(level) = profile.opt_level {
                optimization = level.0;
            }
            build.static_crt = profile.static_crt.or(build.static_crt);
            build.backend.extend(&profile.backend);
        }
        pending.remove(name);
        Ok(optimization)
    }
}

impl Resolved<'_> {
    pub fn artifact_projects(&self, selected: Option<&BTreeSet<String>>) -> Result<Vec<(&str, PathBuf, &Artifact)>, String> {
        self.artifacts
            .iter()
            .filter(|(name, _)| selected.is_none_or(|selected| selected.contains(*name)))
            .map(|(name, artifact)| {
                let manifest = self
                    .project_root("artifact", name, artifact.location())?
                    .join(MANIFEST);
                if !manifest.is_file() {
                    return Err(at(&manifest, "artifact project needs an Axship.toml"));
                }
                Ok((name.as_str(), manifest, artifact))
            })
            .collect()
    }

    pub fn native_library(&self) -> Result<Option<(driver::LibraryKind, &[String])>, String> {
        let Some(library) = &self.project.manifest.lib else {
            return Ok(None);
        };
        match library.kind {
            Some(kind) if !library.exports.is_empty() => Ok(Some((kind, &library.exports))),
            Some(_) => Err("a native [lib] target requires exports".into()),
            None if !library.exports.is_empty() => Err("[lib].exports requires [lib].kind".into()),
            None => Ok(None),
        }
    }

    pub fn output_directory(&self) -> PathBuf {
        let mut path = self.project.root.join(
            self.build
                .target_dir
                .as_deref()
                .unwrap_or(Path::new("target")),
        );
        if self.explicit_target {
            path.push(self.target);
        }
        path.push(self.profile_directory);
        path
    }

    pub fn sources(
        &self,
        entry: &Path,
        cache: Option<&Path>,
        mut dependency: impl FnMut(&str, &str, &Path),
    ) -> Result<Sources, String> {
        Sources::load_cached(
            &self.project.root,
            entry,
            self.dependencies.keys().cloned().collect(),
            self.configuration.clone().with_artifacts(self.artifacts.keys().cloned().collect()),
            cache,
            |name| self.dependency_source(name, &mut dependency),
        )
    }

    fn project_root(
        &self,
        kind: &str,
        name: &str,
        location: ProjectLocation<'_>,
    ) -> Result<PathBuf, String> {
        if let Some(path) = location.path {
            let path: PathBuf = self.project.root.join(path).components().collect();
            if !path.is_dir() {
                return Err(format!(
                    "{kind} {name:?} directory does not exist at {}",
                    path.display()
                ));
            }
            Ok(path)
        } else {
            super::repository::checkout(
                &self.project.root,
                name,
                location.url.expect("validated Git URL"),
                location.revision().as_deref(),
            )
        }
    }

    fn dependency_source(
        &self,
        name: &str,
        dependency: &mut impl FnMut(&str, &str, &Path),
    ) -> Result<DependencySource, String> {
        let dep = &self.dependencies[name];
        let root = self.project_root("dependency", name, dep.location())?;

        #[derive(Default, Deserialize)]
        struct LibraryPackage {
            name: Option<String>,
            version: Option<toml::Value>,
            autolib: Option<bool>,
        }
        #[derive(Default, Deserialize)]
        struct LibraryManifest {
            #[serde(default)]
            package: LibraryPackage,
            lib: Option<Library>,
            #[serde(default)]
            features: BTreeMap<String, Vec<String>>,
            #[serde(default)]
            dependencies: BTreeMap<String, toml::Table>,
        }
        let file = root.join(MANIFEST);
        let manifest: LibraryManifest = match fs::read_to_string(&file) {
            Ok(source) => toml::from_str(&source).map_err(|error| at(&file, error))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => LibraryManifest::default(),
            Err(error) => return Err(at(&file, error)),
        };
        let library = library_path(&root, manifest.lib.as_ref(), manifest.package.autolib)
            .map_err(|error| at(&file, error))?;
        let optional = manifest
            .dependencies
            .iter()
            .filter(|(_, dep)| dep.get("optional").and_then(toml::Value::as_bool) == Some(true))
            .map(|(name, _)| name.as_str())
            .collect();
        let features = crate::manifest::select_features(
            &manifest.features,
            &optional,
            &dep.features,
            dep.default_features != Some(false),
            false,
        )
        .map_err(|error| at(&file, error))?
        .enabled;
        let label = package_label(
            manifest.package.name.as_deref().unwrap_or(name),
            manifest
                .package
                .version
                .as_ref()
                .and_then(toml::Value::as_str),
        );
        dependency(name, &label, &root);
        Ok(DependencySource {
            root,
            library,
            features,
        })
    }

    pub fn targets(
        &self,
        kind: Kind,
        selected: Option<&str>,
        single: bool,
        library_fallback: bool,
        allow_empty: bool,
    ) -> Result<(Kind, Vec<Entry>), String> {
        let manifest = &self.project.manifest;
        let package = &manifest.package;
        if kind == Kind::Library {
            let library = self
                .library()?
                .ok_or("project does not have a library target")?;
            return Ok((kind, vec![library]));
        }

        let (declared, auto) = match kind {
            Kind::Binary => (&manifest.bin, package.autobins),
            Kind::Example => (&manifest.example, package.autoexamples),
            Kind::Test => (&manifest.test, package.autotests),
            Kind::Bench => (&manifest.bench, package.autobenches),
            Kind::Library => unreachable!(),
        };
        let mut discovered = if auto != Some(false) {
            discover(&self.project.root.join(kind.source_directory()))?
        } else {
            BTreeMap::new()
        };
        if kind == Kind::Binary {
            let main = self.project.root.join(
                self.build
                    .entry
                    .as_deref()
                    .unwrap_or(Path::new(DEFAULT_ENTRY)),
            );
            if self.build.entry.is_some() || (auto != Some(false) && main.is_file()) {
                discovered.insert(package.name.clone(), main);
            }
        }

        let mut declared_names = BTreeSet::new();
        let mut blocked = BTreeMap::new();
        for Target {
            name,
            path,
            required_features,
        } in declared
        {
            validate_name(name)?;
            if !declared_names.insert(name) {
                return Err(format!("duplicate target {name:?}"));
            }
            let guessed = discovered.remove(name);
            let missing: Vec<_> = required_features
                .iter()
                .filter(|feature| !self.features.contains(*feature))
                .cloned()
                .collect();
            if !missing.is_empty() {
                blocked.insert(name.clone(), missing);
                continue;
            }
            let source = if let Some(path) = path {
                relative(path, "target.path")?;
                self.project.root.join(path)
            } else {
                guessed.unwrap_or_else(|| {
                    self.project
                        .root
                        .join(kind.source_directory())
                        .join(format!("{name}.ax"))
                })
            };
            discovered.insert(name.clone(), source);
        }

        let requested = selected.or_else(|| {
            (single && kind == Kind::Binary)
                .then(|| {
                    package.default_run.as_deref().or_else(|| {
                        discovered
                            .contains_key(&package.name)
                            .then_some(package.name.as_str())
                    })
                })
                .flatten()
        });
        if let Some(name) = requested {
            if let Some(source) = discovered.remove(name) {
                return Ok((
                    kind,
                    vec![Entry {
                        name: name.into(),
                        source,
                    }],
                ));
            }
            if let Some(missing) = blocked.get(name) {
                return Err(format!(
                    "target {name:?} requires features {}",
                    missing.join(", ")
                ));
            }
            return Err(format!("unknown target {name:?}"));
        }
        if discovered.is_empty()
            && kind == Kind::Binary
            && library_fallback
            && let Some(library) = self.library()?
        {
            return Ok((Kind::Library, vec![library]));
        }
        if !allow_empty && discovered.is_empty() && kind == Kind::Binary && blocked.is_empty() {
            return Err("project does not have a binary target".into());
        }
        if single && discovered.len() != 1 {
            return Err("select a target with --bin or --example".into());
        }
        let entries = discovered
            .into_iter()
            .map(|(name, source)| Entry { name, source })
            .collect();
        Ok((kind, entries))
    }

    pub fn library(&self) -> Result<Option<Entry>, String> {
        let manifest = &self.project.manifest;
        let source = library_path(
            &self.project.root,
            manifest.lib.as_ref(),
            manifest.package.autolib,
        )?;
        Ok(source.map(|source| Entry {
            name: manifest.package.name.clone(),
            source,
        }))
    }
}

fn package_label(name: &str, version: Option<&str>) -> String {
    match version {
        Some(version) => format!("{name} v{version}"),
        None => name.into(),
    }
}

fn library_path(
    root: &Path,
    library: Option<&Library>,
    auto: Option<bool>,
) -> Result<Option<PathBuf>, String> {
    let path = library
        .and_then(|library| library.path.as_deref())
        .unwrap_or(Path::new("src/lib.ax"));
    relative(path, "lib.path")?;
    let path = root.join(path);
    Ok((library.is_some() || (auto != Some(false) && path.is_file())).then_some(path))
}

fn discover(root: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(at(root, error)),
    };
    let mut found = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|error| at(root, error))?;
        let file = entry.path();
        let (name, source) = if file.is_dir() && file.join("main.ax").is_file() {
            (file.file_name(), file.join("main.ax"))
        } else if file.extension().is_some_and(|extension| extension == "ax") && file.is_file() {
            (file.file_stem(), file.clone())
        } else {
            continue;
        };
        let name = name
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("invalid target name at {}", file.display()))?;
        validate_name(name)?;
        if let Some(other) = found.insert(name.to_string(), source) {
            return Err(format!(
                "ambiguous target {name:?} ({} and {})",
                other.display(),
                file.display()
            ));
        }
    }
    Ok(found)
}

fn relative(path: &Path, field: &str) -> Result<(), String> {
    if path.as_os_str().is_empty()
        || path.has_root()
        || matches!(path.components().next(), Some(Component::Prefix(_)))
    {
        return Err(format!("{field} must be a path relative to Axship.toml"));
    }
    Ok(())
}

impl ProjectLocation<'_> {
    fn validate(&self, kind: &str, name: &str) -> Result<(), String> {
        let fail = |message: &str| format!("{kind} {name:?} {message}");
        let versions: Vec<_> = [self.rev, self.tag, self.branch]
            .into_iter()
            .flatten()
            .collect();
        if versions.len() > 1 {
            return Err(fail("can specify only one of rev, tag, or branch"));
        }
        if versions.iter().any(|value| value.trim().is_empty()) {
            return Err(fail("requires a nonempty rev, tag, or branch"));
        }
        match (self.url, self.path) {
            (Some(url), None) if network_url(url) => {}
            (Some(_), None) => return Err(fail("requires an absolute Git URL in url")),
            (None, Some(path)) if !path.as_os_str().is_empty() => {
                if !versions.is_empty() {
                    return Err(fail("can only specify a Git revision with url"));
                }
            }
            _ => return Err(fail("requires exactly one of url or path")),
        }
        Ok(())
    }
}

fn version_parts(version: &str) -> Result<[u64; 3], String> {
    let version = version.split_once('-').map_or(version, |(core, _)| core);
    let mut output = [0; 3];
    for (index, part) in version.split('.').enumerate() {
        let slot = output
            .get_mut(index)
            .ok_or_else(|| format!("invalid axtra-version {version:?}"))?;
        *slot = part
            .parse()
            .map_err(|_| format!("invalid axtra-version {version:?}"))?;
    }
    Ok(output)
}

fn network_url(url: &str) -> bool {
    let Some((scheme, address)) = url.split_once("://") else {
        return false;
    };
    let authority = address.split(['/', '?', '#']).next().unwrap_or_default();
    matches!(scheme, "https" | "http" | "ssh" | "git")
        && !authority.is_empty()
        && !address.contains(|ch: char| ch.is_whitespace() || ch.is_control() || ch == '\\')
}

pub fn find_manifest() -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|error| format!("current directory: {error}"))?;
    for directory in cwd.ancestors() {
        let path = directory.join(MANIFEST);
        match path.symlink_metadata() {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(at(&path, error)),
        }
    }
    Err(format!("could not find {MANIFEST} from {}", cwd.display()))
}

fn validate_name(name: &str) -> Result<(), String> {
    let mut bytes = name.bytes();
    if bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        Ok(())
    } else {
        Err(format!(
            "invalid package name {name:?}: start with an ASCII letter or underscore and use only ASCII letters, digits, '-' and '_'"
        ))
    }
}

pub fn scaffold(directory: &Path) -> Result<(), String> {
    let name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("the project path must end in a package name")?;
    validate_name(name)?;
    fs::create_dir(directory).map_err(|error| at(directory, error))?;
    let source = directory.join("src");
    fs::create_dir(&source).map_err(|error| at(&source, error))?;
    create_file(
        &directory.join(MANIFEST),
        &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"),
    )?;
    create_file(
        &directory.join(DEFAULT_ENTRY),
        "println(\"Hello, Axtra!\")\n",
    )?;
    create_file(&directory.join(".gitignore"), "/target/\n")
}

fn create_file(path: &Path, text: &str) -> Result<(), String> {
    fs::File::create_new(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|error| at(path, error))
}

pub fn at(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_projects_are_separate_from_source_dependencies() {
        let location = std::path::absolute(MANIFEST).unwrap();
        let mut project = Project::from_table(
            location,
            toml::from_str(
                "[package]\nname = 'demo'\n[dependencies]\n\
                 companion = { path = 'missing-source-package' }\n",
            )
            .unwrap(),
        )
        .unwrap();
        let config = || BuildConfig {
            profile: "dev",
            release: false,
            host: true,
            static_crt: None,
            features: &[],
            default_features: true,
            all_features: false,
            development: false,
        };
        let settings = project.resolve(None, config()).unwrap();
        assert!(settings.artifact_projects(None).unwrap().is_empty());

        project.manifest.artifacts =
            toml::from_str("companion = { path = 'missing-artifact-package' }").unwrap();
        let settings = project.resolve(None, config()).unwrap();
        assert_eq!(
            settings.dependencies["companion"].location().path,
            Some(Path::new("missing-source-package"))
        );
        let error = settings
            .artifact_projects(None)
            .err()
            .expect("missing companion");
        assert!(error.contains("missing-artifact-package"), "{error}");
        assert!(toml::from_str::<Manifest>(
            "[package]\nname = 'demo'\n[dependencies]\nold = { path = 'old', artifacts = true }\n",
        ).is_err());
    }

    #[test]
    fn network_dependencies_require_urls() {
        let manifest: Manifest =
            toml::from_str("[package]\nname = 'demo'\n[dependencies]\nmath = { rev = 'v1' }\n")
                .unwrap();
        assert_eq!(
            manifest.dependencies["math"]
                .location()
                .validate("dependency", "math")
                .unwrap_err(),
            "dependency \"math\" requires exactly one of url or path"
        );
        assert!(
            toml::from_str::<Manifest>("[package]\nname = 'demo'\n[dependencies]\nmath = '1.0'\n",)
                .is_err()
        );
    }

    #[test]
    fn manifest_accepts_network_and_local_sources() {
        let manifest: Manifest = toml::from_str(
            "[package]\nname = 'demo'\n[dependencies]\n\
             math = { url = 'https://example.com/math.git', rev = 'v1' }\n\
             shared = { path = '../shared' }\n",
        )
        .unwrap();
        for (name, dependency) in manifest.dependencies {
            dependency.location().validate("dependency", &name).unwrap();
        }
        assert!(manifest.build.entry.is_none());
    }
}
