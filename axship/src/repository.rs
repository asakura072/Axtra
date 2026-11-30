use sha3::{Digest, Sha3_256};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn checkout(root: &Path, name: &str, url: &str, rev: Option<&str>) -> Result<PathBuf, String> {
    let mut digest = Sha3_256::new();
    digest.update(url.as_bytes());
    digest.update([0]);
    digest.update(rev.unwrap_or_default().as_bytes());
    let key = digest
        .finalize()
        .iter()
        .fold(String::new(), |mut key, byte| {
            write!(key, "{byte:02x}").unwrap();
            key
        });

    let cache = root.join("target/dependencies");
    let destination = cache.join(key);
    let installed = destination.join("source");
    if installed.join(".git").is_dir() {
        return Ok(installed);
    }
    fs::create_dir_all(&cache).map_err(|e| format!("{}: {e}", cache.display()))?;
    let temporary = Temporary::new(&cache)?;
    let directory = temporary.0.join("source");
    let hooks = temporary.0.join("hooks");
    fs::create_dir(&hooks).map_err(|e| format!("{}: {e}", hooks.display()))?;

    let output = git(name, |command| {
        command
            .args(["clone", "--no-checkout", "--no-recurse-submodules", "--"])
            .arg(url)
            .arg(&directory);
    })?;
    if !output.status.success() {
        return Err(format!(
            "Git could not clone dependency {name:?} ({})",
            output.status
        ));
    }

    let revision = rev.unwrap_or("HEAD");
    let commit = commit_id(name, &directory, revision)?
        .or(commit_id(
            name,
            &directory,
            &format!("refs/remotes/origin/{revision}"),
        )?)
        .ok_or_else(|| {
            format!("Git could not resolve revision {revision:?} for dependency {name:?}")
        })?;
    let mut hook_config = std::ffi::OsString::from("core.hooksPath=");
    hook_config.push(&hooks);
    let output = git(name, |command| {
        command
            .arg("-c")
            .arg(hook_config)
            .arg("-C")
            .arg(&directory)
            .args([
                "checkout",
                "--detach",
                "--no-recurse-submodules",
                &commit,
                "--",
            ]);
    })?;
    if !output.status.success() {
        return Err(format!(
            "Git could not check out dependency {name:?} ({})",
            output.status
        ));
    }

    if let Err(error) = fs::rename(&temporary.0, &destination)
        && !installed.join(".git").is_dir()
    {
        return Err(format!("{}: {error}", destination.display()));
    }
    Ok(installed)
}

fn commit_id(name: &str, directory: &Path, revision: &str) -> Result<Option<String>, String> {
    let output = git(name, |command| {
        command.arg("-C").arg(directory).args([
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ]);
    })?;
    if !output.status.success() {
        return Ok(None);
    }
    let hash = String::from_utf8_lossy(&output.stdout);
    let hash = hash.trim();
    if matches!(hash.len(), 40 | 64) && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(Some(hash.to_owned()))
    } else {
        Err(format!(
            "Git returned an invalid commit for dependency {name:?}"
        ))
    }
}

fn git(name: &str, configure: impl FnOnce(&mut Command)) -> Result<Output, String> {
    let mut command = Command::new("git");
    configure(&mut command);
    command
        .output()
        .map_err(|e| format!("could not run Git for dependency {name:?} ({e})"))
}

struct Temporary(PathBuf);

impl Temporary {
    fn new(parent: &Path) -> Result<Self, String> {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = parent.join(format!(".checkout-{}-{time}", std::process::id()));
        fs::create_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self(path))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
