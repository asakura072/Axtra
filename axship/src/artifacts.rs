use crate::manifest::Artifact;
use crate::progress::Progress;
use crate::project::{Kind, Project, Resolved, at};
use crate::tool::Tool;
use axc::driver;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
struct BuildKey {
    manifest: PathBuf,
    profile: String,
    features: BTreeSet<String>,
    static_crt: Option<bool>,
    optimization: &'static str,
}

#[derive(Clone, Default)]
struct Built {
    files: BTreeSet<PathBuf>,
    interface: Option<String>,
}

#[derive(Default)]
pub struct Companions {
    pub files: BTreeSet<PathBuf>,
    pub interfaces: BTreeMap<String, String>,
}

pub struct Subprojects<'a> {
    cache: &'a Path,
    tool: Option<&'a Tool>,
    progress: &'a Progress,
    active: BTreeSet<PathBuf>,
    built: BTreeMap<BuildKey, Built>,
}

impl<'a> Subprojects<'a> {
    pub fn new(cache: &'a Path, tool: Option<&'a Tool>, progress: &'a Progress) -> Self {
        Self {
            cache,
            tool,
            progress,
            active: BTreeSet::new(),
            built: BTreeMap::new(),
        }
    }

    pub fn collect(
        &mut self,
        settings: &Resolved<'_>,
        selected: Option<&BTreeSet<String>>,
    ) -> Result<Companions, String> {
        let mut companions = Companions::default();
        for (name, manifest, artifact) in settings.artifact_projects(selected)? {
            let result = self.build(manifest, settings, artifact)?;
            companions.files.extend(result.files);
            if let Some(interface) = result.interface {
                companions.interfaces.insert(name.into(), interface);
            }
        }
        Ok(companions)
    }

    fn build(
        &mut self,
        manifest: PathBuf,
        parent: &Resolved<'_>,
        artifact: &Artifact,
    ) -> Result<Built, String> {
        let identity = manifest
            .canonicalize()
            .map_err(|error| at(&manifest, error))?;
        let project = crate::workspace::artifact_project(manifest)?;
        let settings = project.resolve_artifact(parent, artifact)?;
        let key = BuildKey {
            manifest: identity.clone(),
            profile: settings.profile.to_owned(),
            features: settings.features.clone(),
            static_crt: settings.build.static_crt,
            optimization: settings.optimization.level(),
        };
        if let Some(files) = self.built.get(&key) {
            return Ok(files.clone());
        }
        if !self.active.insert(identity.clone()) {
            return Err(format!(
                "cyclic artifact project at {}",
                project.root.display()
            ));
        }
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        let directory = self
            .cache
            .join("artifacts")
            .join(format!("{:016x}", hasher.finish()));
        let result = if let Some(tool) = self.tool {
            self.build_targets(&project, &settings, &directory, tool)
        } else {
            self.check_interface(&settings, &directory)
        };
        self.active.remove(&identity);
        let files = result?;
        self.built.insert(key, files.clone());
        Ok(files)
    }

    fn check_interface(
        &mut self,
        settings: &Resolved<'_>,
        directory: &Path,
    ) -> Result<Built, String> {
        let Some((driver::LibraryKind::Dynamic, exports)) = settings.native_library()? else {
            return Ok(Built::default());
        };
        let entry = settings
            .library()?
            .ok_or("native artifact needs a library entry")?;
        let cache = directory.join("dependencies");
        let mut sources = settings.sources(&entry.source, Some(&cache), |_, _, _| {})?;
        let dependencies = self.collect(settings, Some(sources.referenced_artifacts()))?;
        sources.add_artifact_interfaces(&dependencies.interfaces);
        let (interface, _) = sources.native_interface(&entry.name, exports, false)?;
        Ok(Built {
            interface: Some(interface),
            ..Built::default()
        })
    }

    fn build_targets(
        &mut self,
        project: &Project,
        settings: &Resolved<'_>,
        directory: &Path,
        tool: &Tool,
    ) -> Result<Built, String> {
        let library = settings.native_library()?;
        let (_, binaries) = settings.targets(Kind::Binary, None, false, false, true)?;
        let mut targets: Vec<_> = binaries.into_iter().map(|entry| (entry, None)).collect();
        if let Some(library) = library {
            let entry = settings
                .library()?
                .ok_or("native artifact needs a library entry")?;
            targets.push((entry, Some(library)));
        }
        if targets.is_empty() {
            return Ok(Built::default());
        }
        let source_cache = directory.join("dependencies");
        let dependencies = self.collect(settings, None)?;
        let mut files = dependencies.files;
        let mut interface = None;
        let mut reported = false;
        for (entry, library) in targets {
            let mut sources = settings.sources(&entry.source, Some(&source_cache), |_, _, _| {})?;
            sources.add_artifact_interfaces(&dependencies.interfaces);
            let exports = library.map_or(&[][..], |(_, exports)| exports);
            let optimize = settings.optimization.level() != "0";
            let imports = if matches!(library, Some((driver::LibraryKind::Dynamic, _))) {
                let (declarations, imports) =
                    sources.native_interface(&entry.name, exports, optimize)?;
                interface = Some(declarations);
                imports
            } else {
                sources.required_native_libraries(exports, optimize)?
            };
            let required = imports
                .iter()
                .map(|name| driver::LibraryKind::Dynamic.filename(name, settings.target));
            let file_key = |name: &str| {
                if settings.target.contains("-windows-") {
                    name.to_ascii_lowercase()
                } else {
                    name.into()
                }
            };
            let mut required: BTreeMap<_, _> =
                required.map(|name| (file_key(&name), name)).collect();
            let providers: BTreeSet<_> = files
                .iter()
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| required.remove(&file_key(name)).is_some())
                })
                .cloned()
                .collect();
            let output = super::output_path(directory, &entry, settings.target, library);
            sources.deploy_artifacts(providers);
            if !reported {
                self.progress.status(
                    "Compiling",
                    format_args!("{} ({})", project.package_label(), project.root.display()),
                );
                reported = true;
            }
            let status = super::compile_output(tool, project, settings, sources, &output, library)?;
            if !status.success() {
                return Err(format!(
                    "could not build artifact project {}",
                    project.package_label()
                ));
            }
            files.insert(output);
            files.extend(required.into_values().map(|name| directory.join(name)));
        }
        Ok(Built { files, interface })
    }
}
