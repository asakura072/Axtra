use crate::alib_codec::{Binary, Reader, write_blob, write_list};
use crate::ast::Stmt;
use crate::syntax::Pos;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAGIC: &[u8] = b"AXALIB\x01";
const SCHEMA: &[u8] = env!("AXC_ALIB_SCHEMA").as_bytes();

pub(crate) type Imports = Vec<(Vec<String>, Pos)>;

pub(crate) struct CompiledModule {
    source: String,
    pub imports: Imports,
    code: Vec<u8>,
}

impl CompiledModule {
    pub fn new(source: String, imports: Imports, statements: &[Stmt]) -> Self {
        let mut code = Vec::new();
        write_list(statements, &mut code);
        Self {
            source,
            imports,
            code,
        }
    }

    pub fn statements(&self, first_line: usize) -> Option<Vec<Stmt>> {
        let mut reader = Reader::new(&self.code, first_line.checked_sub(1)?);
        let code = Vec::read(&mut reader)?;
        reader.finished().then_some(code)
    }
}

impl Binary for CompiledModule {
    fn write(&self, output: &mut Vec<u8>) {
        self.source.write(output);
        self.imports.write(output);
        write_blob(&self.code, output);
    }

    fn read(input: &mut Reader<'_>) -> Option<Self> {
        Some(Self {
            source: String::read(input)?,
            imports: Imports::read(input)?,
            code: input.blob()?.to_vec(),
        })
    }
}

pub(crate) struct Library {
    target: String,
    features: Vec<String>,
    modules: BTreeMap<String, CompiledModule>,
    dirty: bool,
}

impl Library {
    pub fn open(path: &Path, target: &str, features: &BTreeSet<String>) -> Self {
        let bytes = fs::read(path).ok();
        let previous = bytes.as_deref().and_then(Self::decode);
        if let Some(library) = previous
            && library.target == target
            && library.features.iter().eq(features)
        {
            return library;
        }
        Self {
            target: target.into(),
            features: features.iter().cloned().collect(),
            modules: BTreeMap::new(),
            dirty: false,
        }
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let (bytes, stored) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
        let data = bytes.strip_prefix(MAGIC)?.strip_prefix(SCHEMA)?;
        if stored != checksum(bytes).to_le_bytes() {
            return None;
        }
        let mut reader = Reader::new(data, 0);
        let target = String::read(&mut reader)?;
        let features = Vec::read(&mut reader)?;
        let modules = BTreeMap::read(&mut reader)?;
        reader.finished().then_some(Self {
            target,
            features,
            modules,
            dirty: false,
        })
    }

    pub fn find(&self, path: &Path, source: &str) -> Option<&CompiledModule> {
        self.modules
            .get(path.to_str()?)
            .filter(|unit| unit.source == source)
    }

    pub fn insert(&mut self, path: &str, module: CompiledModule) {
        self.modules.insert(path.into(), module);
        self.dirty = true;
    }

    pub fn publish(&self, path: &Path) -> io::Result<bool> {
        if !self.dirty {
            return Ok(false);
        }
        let mut bytes = Vec::from(MAGIC);
        bytes.extend_from_slice(SCHEMA);
        self.target.write(&mut bytes);
        self.features.write(&mut bytes);
        self.modules.write(&mut bytes);
        bytes.extend_from_slice(&checksum(&bytes).to_le_bytes());
        store(path, &bytes)?;
        Ok(true)
    }
}

pub(crate) fn path(directory: &Path, alias: &str) -> PathBuf {
    // Escape aliases that would otherwise collide on case-insensitive filesystems.
    let mut name = String::from("lib-");
    for byte in alias.bytes() {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-') {
            name.push(char::from(byte));
        } else {
            write!(name, "~{byte:02x}").unwrap();
        }
    }
    name.push_str(".alib");
    directory.join(name)
}

fn checksum(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

pub(crate) fn store(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    loop {
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(".alib-{}-{sequence}.tmp", std::process::id()));
        let opened = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary);
        let mut file = match opened {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let write = file.write_all(bytes);
        drop(file);
        let result = write.and_then(|()| fs::rename(&temporary, path));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        return result;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    #[test]
    fn compiled_module_moves_all_source_positions_with_the_file() {
        let source = "def str sample(u16 n = 1)\n    (format(\"n={n + 2}\"))\nend def";
        let parsed = parser::parse(source).unwrap();
        let module = CompiledModule::new(source.into(), Vec::new(), &parsed);
        let decoded = module.statements(37).unwrap();
        let relocated = parser::parse_at(source, 37).unwrap();
        assert_eq!(format!("{decoded:?}"), format!("{relocated:?}"));
    }
}
