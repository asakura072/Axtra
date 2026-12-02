mod artifacts;
mod manifest;
mod progress;
mod project;
mod repository;
mod tool;
mod workspace;

use axc::driver;
use axc::project::Sources;
use progress::{Color, Progress};
use project::{BuildConfig, Entry, Kind, Project, Resolved};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Build,
    Pack,
    Check,
    Run,
    Test,
    Bench,
    Metadata,
}

#[derive(Default)]
struct Options {
    manifest: Option<PathBuf>,
    target: Option<String>,
    profile: Option<String>,
    selection: Option<(Kind, Option<String>)>,
    package: Option<String>,
    workspace: bool,
    release: bool,
    static_crt: Option<bool>,
    features: Vec<String>,
    no_default_features: bool,
    all_features: bool,
    interpret: bool,
    program_args: Vec<OsString>,
    artifact_path: bool,
    progress: Progress,
}

fn main() {
    match run(std::env::args_os().skip(1)) {
        Ok(0) => {}
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("axship: {error}");
            std::process::exit(1);
        }
    }
}

fn run(mut args: impl Iterator<Item = OsString>) -> Result<i32, String> {
    let Some(command) = args.next() else {
        help();
        return Ok(0);
    };
    let action = match command.to_str() {
        Some("help" | "-h" | "--help") => {
            help();
            return Ok(0);
        }
        Some("-V" | "--version") => {
            println!("axship {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        Some("new") => {
            let path = args
                .next()
                .filter(|path| !path.is_empty())
                .ok_or("usage: axship new <path>")?;
            if path == "-h" || path == "--help" {
                println!("Usage: axship new <path>");
                return Ok(0);
            }
            if args.next().is_some() {
                return Err("usage: axship new <path>".into());
            }
            let path = Path::new(&path);
            project::scaffold(path)?;
            println!("Created {}", path.display());
            return Ok(0);
        }
        Some("build") => Action::Build,
        Some("pack") => Action::Pack,
        Some("check") => Action::Check,
        Some("run") => Action::Run,
        Some("test") => Action::Test,
        Some("bench") => Action::Bench,
        Some("metadata") => Action::Metadata,
        _ => return Err(format!("unknown command {command:?}. See axship --help")),
    };

    let Some(options) = parse_options(action, args)? else {
        return Ok(0);
    };
    let path = workspace::locate(options.manifest.as_deref())?;
    if action == Action::Metadata {
        print!("{}", workspace::metadata(path)?);
        return Ok(0);
    }
    let projects = workspace::projects(path, options.package.as_deref(), options.workspace)?;
    if action == Action::Run && projects.len() != 1 {
        return Err("select one project with --package".into());
    }
    let tool = if action == Action::Pack {
        None
    } else if options.interpret {
        Some(tool::Tool::find("axtra", "AXTRA")?)
    } else {
        Some(tool::Tool::find("axc", "AXC")?)
    };
    for project in &projects {
        let code = run_project(project, action, &options, tool.as_ref())?;
        if code != 0 {
            return Ok(code);
        }
    }
    Ok(0)
}

fn run_project(
    project: &Project,
    action: Action,
    options: &Options,
    tool: Option<&tool::Tool>,
) -> Result<i32, String> {
    let default_kind = match action {
        Action::Test => Kind::Test,
        Action::Bench => Kind::Bench,
        _ => Kind::Binary,
    };
    let default_profile = match action {
        Action::Test => "test",
        Action::Bench => "bench",
        _ => "dev",
    };
    let (kind, name) = options
        .selection
        .as_ref()
        .map_or((default_kind, None), |(kind, name)| {
            (*kind, name.as_deref())
        });
    let settings = project.resolve(
        options.target.as_deref(),
        BuildConfig {
            profile: options.profile.as_deref().unwrap_or(default_profile),
            release: options.release,
            host: options.interpret,
            static_crt: options.static_crt,
            features: &options.features,
            default_features: !options.no_default_features,
            all_features: options.all_features,
            development: matches!(kind, Kind::Example | Kind::Test | Kind::Bench),
        },
    )?;
    if matches!(action, Action::Run | Action::Test | Action::Bench)
        && settings.target != driver::HOST
    {
        return Err(
            "executing a project requires the host target. Use axship build for cross-compilation."
                .into(),
        );
    }
    let library_fallback =
        options.selection.is_none() && matches!(action, Action::Build | Action::Check);
    let (kind, entries) = settings.targets(
        kind,
        name,
        matches!(action, Action::Run | Action::Pack),
        library_fallback,
        false,
    )?;
    let library = if kind == Kind::Library {
        settings.native_library()?
    } else {
        None
    };
    let progress = &options.progress;
    if action == Action::Pack {
        let started = Instant::now();
        let mut directory = settings.output_directory();
        let cache = directory.join("dependencies");
        if let Some(subdirectory) = kind.artifact_directory() {
            directory.push(subdirectory);
        }
        let mut archives = Vec::new();
        for (entry, sources) in
            load_targets(&settings, entries, &cache, "Packing", progress, Some(project))?
        {
            if !sources.referenced_artifacts().is_empty() {
                return Err("native artifact imports require a compiled project".into());
            }
            let (functions, types) = sources.analyze_for_archive()?;
            let output = directory.join(format!("{}.axz", entry.name));
            axc::bytecode::write(
                &output,
                &functions,
                &types,
                axc::bytecode::Format::Archive,
            )?;
            archives.push(output);
        }
        progress.finished(settings.profile, settings.optimization, started);
        if options.artifact_path {
            for archive in archives {
                println!("{:>12} {}", "Artifact", archive.display());
            }
        }
        return Ok(0);
    }
    let tool = tool.expect("external tool selected for build or execution");
    if action == Action::Check || (kind == Kind::Library && library.is_none()) {
        if options.artifact_path {
            return Err("--artifact-path requires an executable or native library target".into());
        }
        let started = Instant::now();
        let cache = settings.output_directory().join("dependencies");
        let inputs = load_targets(&settings, entries, &cache, "Checking", progress, Some(project))?;
        let selected = inputs.iter().flat_map(|(_, sources)| sources.referenced_artifacts().iter().cloned()).collect();
        let companions = artifacts::Subprojects::new(&cache, None, progress).collect(&settings, Some(&selected))?;
        for (_, mut sources) in inputs {
            sources.add_artifact_interfaces(&companions.interfaces);
            let status = tool.run(sources, |command| {
                command
                    .current_dir(&project.root)
                    .args(["--check", "--target", settings.target]);
                forward_library(command, library);
            })?;
            if !status.success() {
                return Ok(status.code().unwrap_or(1));
            }
        }
        progress.finished(settings.profile, settings.optimization, started);
        return Ok(0);
    }
    if options.interpret {
        let entry = &entries[0];
        let sources = settings.sources(&entry.source, None, |_, _, _| {})?;
        if !sources.referenced_artifacts().is_empty() {
            return Err("native artifact imports require a compiled project".into());
        }
        progress.status(
            "Running",
            format_args!("`{}` with axtra", entry.source.display()),
        );
        let status = tool.run(sources, |command| {
            command
                .current_dir(&project.root)
                .arg("--")
                .args(&options.program_args);
        })?;
        return Ok(status.code().unwrap_or(1));
    }
    compile_targets(
        &settings, entries, kind, action, options, tool, project, library,
    )
}

fn forward_library(command: &mut Command, library: Option<(driver::LibraryKind, &[String])>) {
    if let Some((kind, exports)) = library {
        command.args(["--library", kind.as_str()]);
        for export in exports {
            command.arg("--export").arg(export);
        }
    }
}

fn output_path(
    directory: &Path,
    entry: &Entry,
    target: &str,
    library: Option<(driver::LibraryKind, &[String])>,
) -> PathBuf {
    if let Some((kind, _)) = library {
        return directory.join(kind.filename(&entry.name, target));
    }
    let mut output = directory.join(&entry.name);
    let extension = driver::target_extension(target);
    if !extension.is_empty() {
        output.set_extension(extension);
    }
    output
}

fn compile_output(
    tool: &tool::Tool,
    project: &Project,
    settings: &Resolved<'_>,
    sources: Sources,
    output: &Path,
    library: Option<(driver::LibraryKind, &[String])>,
) -> Result<std::process::ExitStatus, String> {
    let root = &project.root;
    let backend = settings.build.backend.arguments()?;
    let status = tool.run(sources, |command| {
        command
            .current_dir(root)
            .args(["--target", settings.target])
            .arg("-o")
            .arg(output)
            .arg(format!("-O{}", settings.optimization.level()));
        if settings.build.static_crt == Some(true) {
            command.arg("--static-crt");
        }
        backend.forward_to(command);
        for path in &settings.build.library_dirs {
            command.arg("--library-dir").arg(root.join(path));
        }
        for path in [root.join("lib"), root.to_path_buf()] {
            command.arg("--library-dir").arg(path);
        }
        forward_library(command, library);
    })?;
    if status.success() && !output.is_file() {
        return Err(format!("{} did not produce {}", tool.path().display(), output.display()));
    }
    Ok(status)
}

fn compile_targets(
    settings: &Resolved<'_>,
    entries: Vec<Entry>,
    kind: Kind,
    action: Action,
    options: &Options,
    tool: &tool::Tool,
    project: &Project,
    library: Option<(driver::LibraryKind, &[String])>,
) -> Result<i32, String> {
    let root = &project.root;
    let progress = &options.progress;
    let started = Instant::now();
    let mut directory = settings.output_directory();
    let cache = directory.join("dependencies");
    let mut legacy = cache.clone();
    if let Some(subdirectory) = kind.artifact_directory() {
        directory.push(subdirectory);
        legacy.push(subdirectory);
    }
    let inputs = load_targets(settings, entries, &cache, "Compiling", progress, None)?;
    let mut subprojects = artifacts::Subprojects::new(&cache, Some(tool), progress);
    let companions = if inputs.is_empty() {
        artifacts::Companions::default()
    } else {
        subprojects.collect(settings, None)?
    };
    let artifact_key = |path: &Path| {
        let name = path.file_name().expect("artifact file name");
        if settings.target.contains("-windows-") { name.to_ascii_lowercase() } else { name.to_owned() }
    };
    let mut names = BTreeSet::new();
    for path in companions.files.iter().cloned().chain(inputs.iter().map(|(entry, _)| {
        output_path(&directory, entry, settings.target, library)
    })) {
        if !names.insert(artifact_key(&path)) {
            return Err(format!("multiple targets produce {} in {}", path.file_name().unwrap().to_string_lossy(), directory.display()));
        }
    }
    if !inputs.is_empty() {
        progress.status("Compiling", format_args!("{} ({})", project.package_label(), root.display()));
    }
    let mut executables = Vec::new();
    for (entry, mut sources) in inputs {
        sources.add_artifact_interfaces(&companions.interfaces);
        sources.deploy_artifacts(companions.files.clone());
        let output = output_path(&directory, &entry, settings.target, library);
        let status = compile_output(tool, project, settings, sources, &output, library)?;
        if !status.success() {
            return Ok(status.code().unwrap_or(1));
        }
        let obsolete = legacy.join(format!("{}.ll", entry.name));
        match fs::remove_file(&obsolete) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", obsolete.display())),
        }
        executables.push(output);
    }

    progress.finished(settings.profile, settings.optimization, started);
    if action == Action::Build {
        if options.artifact_path {
            for executable in executables {
                println!("{:>12} {}", "Artifact", executable.display());
            }
        }
        return Ok(0);
    }
    for executable in executables {
        let display = executable.strip_prefix(root).unwrap_or(&executable);
        progress.status("Running", format_args!("`{}`", display.display()));
        let status = Command::new(&executable)
            .current_dir(root)
            .args(&options.program_args)
            .status()
            .map_err(|err| format!("could not run {}: {err}", executable.display()))?;
        if !status.success() {
            return Ok(status.code().unwrap_or(1));
        }
    }
    Ok(0)
}

fn load_targets(
    settings: &Resolved<'_>,
    entries: Vec<Entry>,
    cache: &Path,
    status: &str,
    progress: &Progress,
    project: Option<&Project>,
) -> Result<Vec<(Entry, Sources)>, String> {
    let mut reported = BTreeSet::new();
    let inputs = entries
        .into_iter()
        .map(|entry| {
            let mut dependencies = Vec::new();
            let sources = settings.sources(&entry.source, Some(cache), |alias, label, root| {
                dependencies.push((alias.to_owned(), label.to_owned(), root.to_path_buf()));
            })?;
            for (alias, label, root) in dependencies {
                if sources.rebuilt_dependency(&alias) && reported.insert(alias) {
                    progress.status(status, format_args!("{label} ({})", root.display()));
                }
            }
            Ok((entry, sources))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if let Some(project) = project && !inputs.is_empty() {
        progress.status(
            status,
            format_args!("{} ({})", project.package_label(), project.root.display()),
        );
    }
    Ok(inputs)
}

fn parse_options(
    action: Action,
    mut args: impl Iterator<Item = OsString>,
) -> Result<Option<Options>, String> {
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        let flag = match arg.to_str().unwrap_or_default() {
            "-m" => "--manifest-path",
            "-w" => "--workspace",
            "-P" => "--profile",
            "-r" => "--release",
            "-a" => "--artifact-path",
            "-C" => "--color",
            "-s" => "--static-crt",
            "-S" => "--no-static-crt",
            "-i" => "--interpret",
            "-A" => "--all-features",
            "-N" => "--no-default-features",
            "-b" => "--bin",
            "-e" => "--example",
            "-T" => "--test",
            "-B" => "--bench",
            "-l" => "--lib",
            flag => flag,
        };
        match flag {
            "-h" | "--help" => {
                help();
                return Ok(None);
            }
            "--" if matches!(action, Action::Run | Action::Test | Action::Bench) => {
                options.program_args.extend(args);
                break;
            }
            "--manifest-path" if options.manifest.is_none() => {
                options.manifest = Some(take_value(flag, &mut args)?.into());
            }
            _ if action == Action::Metadata => {
                return Err(format!("unexpected argument {arg:?}. See axship --help"));
            }
            "--package" | "-p" if options.package.is_none() => {
                options.package = Some(text_value(flag, &mut args)?);
            }
            "--workspace" => options.workspace = true,
            "--target" | "-t" if options.target.is_none() => {
                options.target = Some(text_value(flag, &mut args)?);
            }
            "--profile" if options.profile.is_none() => {
                options.profile = Some(text_value(flag, &mut args)?);
            }
            "--manifest-path" | "--target" | "-t" | "--profile" | "--package" | "-p" => {
                return Err(format!("option {arg:?} specified more than once"));
            }
            "--release" => options.release = true,
            "--artifact-path" if matches!(action, Action::Build | Action::Pack) => {
                options.artifact_path = true
            }
            "--quiet" | "-q" => options.progress.quiet = true,
            "--color" => options.progress.color = Color::parse(&text_value(flag, &mut args)?)?,
            flag if flag.starts_with("--color=") || flag.starts_with("-C=") => {
                options.progress.color = Color::parse(flag.split_once('=').unwrap().1)?
            }
            "--static-crt" | "--no-static-crt"
                if !matches!(action, Action::Check | Action::Pack) =>
            {
                options.static_crt = Some(flag == "--static-crt");
            }
            "--interpret" if action == Action::Run => options.interpret = true,
            "--features" | "-F" => {
                options.features.extend(
                    text_value(flag, &mut args)?
                        .split(|ch: char| ch == ',' || ch.is_whitespace())
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned),
                );
            }
            "--all-features" => options.all_features = true,
            "--no-default-features" => options.no_default_features = true,
            "--bin" | "--example"
                if matches!(
                    action,
                    Action::Build | Action::Check | Action::Run | Action::Pack
                ) =>
            {
                let kind = if flag == "--bin" {
                    Kind::Binary
                } else {
                    Kind::Example
                };
                select(&mut options, kind, Some(text_value(flag, &mut args)?))?;
            }
            "--test" if matches!(action, Action::Build | Action::Check | Action::Test) => {
                select(&mut options, Kind::Test, Some(text_value(flag, &mut args)?))?;
            }
            "--bench" if matches!(action, Action::Build | Action::Check | Action::Bench) => {
                select(
                    &mut options,
                    Kind::Bench,
                    Some(text_value(flag, &mut args)?),
                )?;
            }
            "--lib" if matches!(action, Action::Build | Action::Check) => {
                select(&mut options, Kind::Library, None)?;
            }
            _ => return Err(format!("unexpected argument {arg:?}. See axship --help")),
        }
    }
    if options.workspace && options.package.is_some() {
        return Err("use either --package or --workspace".into());
    }
    if options.profile.is_some() && options.release {
        return Err("use either --profile or --release".into());
    }
    if options.interpret
        && (options.target.is_some()
            || options.release
            || options.profile.is_some()
            || options.static_crt.is_some())
    {
        return Err(
            "--interpret is only available for the host with no native build options".into(),
        );
    }
    Ok(Some(options))
}

fn select(options: &mut Options, kind: Kind, name: Option<String>) -> Result<(), String> {
    if options.selection.replace((kind, name)).is_some() {
        return Err("specify only one target selector".into());
    }
    Ok(())
}

fn text_value(name: &str, args: &mut impl Iterator<Item = OsString>) -> Result<String, String> {
    take_value(name, args)?
        .into_string()
        .map_err(|_| format!("{name} requires a Unicode value"))
}

fn take_value(name: &str, args: &mut impl Iterator<Item = OsString>) -> Result<OsString, String> {
    args.next()
        .filter(|arg| !arg.is_empty() && !arg.as_encoded_bytes().starts_with(b"-"))
        .ok_or_else(|| format!("{name} requires a value"))
}

fn help() {
    println!(
        "Usage: axship <new|check|build|pack|run|test|bench|metadata> [options]\n\
         \n\
           new <path>                      Create Axship.toml and src/main.ax\n\
           check                           Check syntax and types without linking\n\
           build                           Compile project targets\n\
           pack                            Package a project and its dependencies as VM bytecode (.axz)\n\
           run [-- <arguments>...]         Build and execute a binary or example\n\
           test                            Build and run test programs\n\
           bench                           Build and run benchmark programs\n\
           metadata                        Print the project manifest\n\
         \n\
           -m, --manifest-path <path>    Select Axship.toml\n\
           -t, --target <target>         Select a Rust target name\n\
           -p, --package <name>          Select a workspace package\n\
           -w, --workspace               Select all workspace packages\n\
           -P, --profile <name>          Select a build profile\n\
           -r, --release                 Use the release profile\n\
           -b, --bin <name>              Select a binary\n\
           -e, --example <name>          Select an example\n\
           -T, --test <name>             Select a test\n\
           -B, --bench <name>            Select a benchmark\n\
           -l, --lib                     Select the library target\n\
           -F, --features <names>        Enable comma-separated features\n\
           -A, --all-features            Enable every declared feature\n\
           -N, --no-default-features     Skip the default feature group\n\
           -s, --static-crt              Bundle the CRT in native Windows MSVC builds\n\
           -S, --no-static-crt           Use dynamic CRT linkage\n\
           -i, --interpret               Run the selected project target with axtra\n\
           -q, --quiet                   Hide progress messages\n\
           -C, --color <mode>            Color mode (auto, always, never)\n\
           -a, --artifact-path           Show labeled artifact paths after a successful build\n\
           -h, --help                    Show help\n\
           -V, --version                 Show the version\n\
         \n\
         AXC and AXTRA override the tool executables. Otherwise axship searches its own directory and PATH."
    );
}
