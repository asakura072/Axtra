use axc::project::Sources;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicU64, Ordering};

pub struct Tool {
    executable: PathBuf,
}

impl Tool {
    pub fn find(name: &str, override_var: &str) -> Result<Self, String> {
        let cwd = env::current_dir().map_err(|error| format!("current directory: {error}"))?;
        let path = env::var_os("PATH").unwrap_or_default();
        let override_path = env::var_os(override_var).filter(|path| !path.is_empty());
        let companion = if override_path.is_none() {
            Some(env::current_exe().map_err(|error| format!("could not locate axship ({error})"))?)
        } else {
            None
        };
        let executable = resolve(name, override_path.as_deref(), companion.as_deref(), &path, &cwd)
            .ok_or_else(|| {
                if let Some(path) = override_path {
                    format!("{override_var} points to an unavailable executable {path:?}")
                } else {
                    format!("could not find {name}. Put it next to axship, add it to PATH, or set {override_var}.")
                }
            })?;
        Ok(Self { executable })
    }

    pub fn run(
        &self,
        sources: Sources,
        options: impl FnOnce(&mut Command),
    ) -> Result<ExitStatus, String> {
        let input = ProjectFile::write(&sources.into_compiler_input()?)?;
        let mut command = Command::new(&self.executable);
        command.arg("--project-input").arg(&input.0);
        options(&mut command);
        command
            .status()
            .map_err(|error| format!("could not run {} ({error})", self.executable.display()))
    }

    pub fn path(&self) -> &Path {
        &self.executable
    }
}

fn resolve(
    name: &str,
    explicit: Option<&OsStr>,
    companion: Option<&Path>,
    path: &OsStr,
    cwd: &Path,
) -> Option<PathBuf> {
    let in_path = |name: &Path| {
        env::split_paths(path)
            .filter(|directory| !directory.as_os_str().is_empty())
            .find_map(|directory| executable(cwd.join(directory).join(name)))
    };
    if let Some(path) = explicit {
        let path = Path::new(path);
        let mut components = path.components();
        if matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none() {
            return in_path(path);
        }
        return executable(cwd.join(path));
    }
    let name = Path::new(name);
    companion
        .and_then(Path::parent)
        .and_then(|directory| executable(directory.join(name)))
        .or_else(|| in_path(name))
}

fn executable(candidate: PathBuf) -> Option<PathBuf> {
    #[cfg(windows)]
    let candidate = if candidate.extension().is_none() {
        candidate.with_extension("exe")
    } else {
        candidate
    };
    let metadata = fs::metadata(&candidate).ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    Some(candidate)
}

struct ProjectFile(PathBuf);

impl ProjectFile {
    fn write(text: &str) -> Result<Self, String> {
        let (path, mut file) = Self::create()?;
        let input = Self(path);
        let written = file.write_all(text.as_bytes());
        drop(file);
        written.map_err(|error| format!("could not write project input ({error})"))?;
        Ok(input)
    }

    fn create() -> Result<(PathBuf, File), String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = env::temp_dir();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = directory.join(format!("axship-{}-{id}.toml", std::process::id()));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(file) => return Ok((path, file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!(
                        "could not create project input in {} ({error})",
                        directory.display()
                    ));
                }
            }
        }
    }
}

impl Drop for ProjectFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
