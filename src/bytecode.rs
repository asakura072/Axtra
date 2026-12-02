use crate::abi::{ADDRESS, TSPAWN};
use crate::alib_codec::{Binary, Reader, record, variants, write_blob, write_list};
use crate::ir::{
    self, Arg, Block, End, Function, Instr, LOCAL_BASE, Slot, TYPE_AGGREGATE_BASE, TypeEntry,
    TypeTable,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use zlib_rs::{
    DeflateConfig, InflateConfig, ReturnCode, compress_bound, compress_slice, decompress_slice,
};

const BYTECODE: &[u8] = b"AXBC\x02";
const ARCHIVE: &[u8] = b"AXZP\x03";
const LEGACY_BYTECODE: &[u8] = b"AXBC\x01";
const LEGACY_ARCHIVE: &[u8] = b"AXZP\x02";
const MEMBER: &[u8] = b"AXBM\x01";
// Preserve the existing VM ABI for unchanged instruction encodings and semantics.
const SCHEMA: &[u8] = b"76b5df9c7223e776";
const LEGACY_CLI_PARSE_TOKENS: u32 = 113;
const INVALID_BYTECODE: &str = "invalid Axtra bytecode";
const MAX_SIZE: usize = 128 * 1024 * 1024;
const MAX_ARCHIVE: usize = MAX_SIZE + 8 * 1024 * 1024;
const MAX_SLOTS: usize = 1024 * 1024;
type Program = (Vec<Function>, TypeTable);

#[derive(Clone, Copy)]
pub enum Format {
    Bytecode,
    Archive,
}

pub fn write(
    path: &Path,
    functions: &[Function],
    types: &TypeTable,
    format: Format,
) -> Result<(), String> {
    if functions
        .iter()
        .any(|function| function.foreign.is_some() || function.export.is_some())
    {
        return Err("native library interfaces cannot be written to interpreted bytecode".into());
    }
    let output = match format {
        Format::Bytecode => encode(functions, types)?,
        Format::Archive => pack(functions, types)?,
    };
    crate::alib::store(path, &output).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn read(path: &Path, target: &str, format: Format) -> Result<Program, String> {
    use std::io::Read;
    let fail = |error: std::io::Error| format!("{}: {error}", path.display());
    let file = std::fs::File::open(path).map_err(fail)?;
    let mut bytes = Vec::new();
    file.take((MAX_ARCHIVE + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    match format {
        Format::Bytecode => decode(&bytes, target),
        Format::Archive => unpack(&bytes, target),
    }
}

fn encode(functions: &[Function], types: &TypeTable) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::from(BYTECODE);
    bytes.extend_from_slice(SCHEMA);
    write_list(types.entries(), &mut bytes);
    write_list(functions, &mut bytes);
    let crc = zlib_rs::crc32::crc32(0, &bytes);
    bytes.extend_from_slice(&crc.to_le_bytes());
    if bytes.len() > MAX_SIZE {
        return Err("bytecode exceeds the 128 MiB format limit".into());
    }
    Ok(bytes)
}

fn decode(input: &[u8], target: &str) -> Result<Program, String> {
    let invalid = || "invalid Axtra bytecode".to_string();
    let (payload, crc) = input
        .split_at_checked(input.len().checked_sub(4).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    if input.len() > MAX_SIZE || crc != zlib_rs::crc32::crc32(0, payload).to_le_bytes() {
        return Err("bytecode checksum or size is invalid".into());
    }
    let mut reader = read_header(payload, BYTECODE, LEGACY_BYTECODE, "bytecode")?;
    let entries = Vec::<TypeEntry>::read(&mut reader).ok_or_else(invalid)?;
    let functions = Vec::<Function>::read(&mut reader).ok_or_else(invalid)?;
    if !reader.finished() {
        return Err(invalid());
    }
    link(functions, entries, target)
}

fn read_header<'a>(
    payload: &'a [u8],
    current: &[u8],
    legacy: &[u8],
    kind: &str,
) -> Result<Reader<'a>, String> {
    let invalid = || format!("invalid Axtra {kind}");
    let (body, has_legacy_target) = if let Some(body) = payload.strip_prefix(current) {
        (body, false)
    } else {
        (payload.strip_prefix(legacy).ok_or_else(invalid)?, true)
    };
    let body = body.strip_prefix(SCHEMA)
        .ok_or_else(|| format!("{kind} uses a different Axtra VM ABI"))?;
    let mut reader = Reader::new(body, 0);
    if has_legacy_target {
        reader.blob().ok_or_else(invalid)?;
    }
    Ok(reader)
}

fn link(functions: Vec<Function>, entries: Vec<TypeEntry>, target: &str) -> Result<Program, String> {
    validate(&functions, &entries)?;
    let mut table = TypeTable::default();
    for (index, entry) in entries.into_iter().enumerate() {
        if table.intern(entry) as usize != TYPE_AGGREGATE_BASE as usize + index {
            return Err(INVALID_BYTECODE.into());
        }
    }
    if let Some(name) = ir::unavailable_system_api(&functions, target) {
        return Err(format!("system API {name} is unavailable on {target}"));
    }
    Ok((functions, table))
}

fn member_name(key: &[String]) -> String {
    match key {
        [root, rest @ ..] if root == "#project" => {
            if rest.is_empty() {
                "project.axb".into()
            } else {
                format!("project/{}.axb", rest.join("/"))
            }
        }
        [_, rest @ ..] => format!("dependencies/{}.axb", rest.join("/")),
        [] => unreachable!("package functions have a module"),
    }
}

fn pack(functions: &[Function], types: &TypeTable) -> Result<Vec<u8>, String> {
    let (entry, functions) = functions
        .split_first()
        .ok_or("archive has no entry point")?;
    let first = entry
        .module_blocks
        .first()
        .ok_or("archive has no bytecode modules")?
        .1
        .start;
    let mut owners = BTreeMap::<&[String], Vec<&Function>>::new();
    for function in functions {
        owners.entry(&function.module).or_default().push(function);
    }

    let mut archive = Vec::from(ARCHIVE);
    archive.extend_from_slice(SCHEMA);
    write_list(types.entries(), &mut archive);
    entry.globals.write(&mut archive);
    entry.locals.write(&mut archive);
    write_list(&entry.blocks[..first], &mut archive);
    "project.axb".to_string().write(&mut archive);
    entry.module_blocks.len().write(&mut archive);
    let mut expanded = 0;
    for (module, blocks) in &entry.module_blocks {
        let mut member = Vec::from(MEMBER);
        blocks.start.write(&mut member);
        write_list(&entry.blocks[blocks.clone()], &mut member);
        let owned = owners.remove(module.as_slice()).unwrap_or_default();
        owned.len().write(&mut member);
        for function in owned {
            function.write(&mut member);
        }
        expanded += member.len();
        if expanded > MAX_SIZE {
            return Err("Axtra archive exceeds the 128 MiB expanded bytecode limit".into());
        }
        let mut compressed = vec![0; compress_bound(member.len())];
        let (body, status) = compress_slice(&mut compressed, &member, DeflateConfig::default());
        if status != ReturnCode::Ok {
            return Err(format!("could not compress {}", member_name(module)));
        }
        member_name(module).write(&mut archive);
        member.len().write(&mut archive);
        write_blob(body, &mut archive);
    }
    if !owners.is_empty() || archive.len() > MAX_ARCHIVE - 4 {
        return Err(
            "Axtra archive has unassigned bytecode or exceeds the format size limit".into(),
        );
    }
    let crc = zlib_rs::crc32::crc32(0, &archive);
    archive.extend_from_slice(&crc.to_le_bytes());
    Ok(archive)
}

fn unpack(input: &[u8], target: &str) -> Result<Program, String> {
    if input.len() > MAX_ARCHIVE {
        return Err("Axtra archive exceeds the file size limit".into());
    }
    let invalid = || "invalid Axtra archive".to_string();
    let (payload, crc) = input
        .split_at_checked(input.len().checked_sub(4).ok_or_else(invalid)?)
        .ok_or_else(invalid)?;
    if crc != zlib_rs::crc32::crc32(0, payload).to_le_bytes() {
        return Err("archive checksum is invalid".into());
    }
    let mut reader = read_header(payload, ARCHIVE, LEGACY_ARCHIVE, "archive")?;
    let entries = Vec::<TypeEntry>::read(&mut reader).ok_or_else(invalid)?;
    let mut entry = Function::new(0);
    entry.globals = usize::read(&mut reader).ok_or_else(invalid)?;
    entry.locals = usize::read(&mut reader).ok_or_else(invalid)?;
    entry.blocks = Vec::read(&mut reader).ok_or_else(invalid)?;
    let main = String::read(&mut reader).ok_or_else(invalid)?;
    let count = usize::read(&mut reader).ok_or_else(invalid)?;
    let mut names = BTreeSet::new();
    let mut functions = Vec::new();
    let mut expanded = 0_usize;
    for index in 0..count {
        let name = String::read(&mut reader).ok_or_else(invalid)?;
        if !name.ends_with(".axb") || (name == main) != (index + 1 == count) || !names.insert(name)
        {
            return Err(invalid());
        }
        let size = usize::read(&mut reader).ok_or_else(invalid)?;
        expanded = expanded
            .checked_add(size)
            .filter(|&size| size <= MAX_SIZE)
            .ok_or_else(invalid)?;
        let compressed = reader.blob().ok_or_else(invalid)?;
        let mut image = vec![0; size];
        let (body, status) = decompress_slice(&mut image, compressed, InflateConfig::default());
        if status != ReturnCode::Ok || body.len() != size {
            return Err("Axtra archive contains corrupt bytecode".into());
        }
        let mut member = Reader::new(body.strip_prefix(MEMBER).ok_or_else(invalid)?, 0);
        if usize::read(&mut member) != Some(entry.blocks.len()) {
            return Err(invalid());
        }
        entry
            .blocks
            .extend(Vec::<Block>::read(&mut member).ok_or_else(invalid)?);
        functions.extend(Vec::<Function>::read(&mut member).ok_or_else(invalid)?);
        if !member.finished() {
            return Err(invalid());
        }
    }
    if !reader.finished() || count == 0 || functions.iter().any(|function| function.id == 0) {
        return Err(invalid());
    }
    functions.push(entry);
    functions.sort_unstable_by_key(|function| function.id);
    link(functions, entries, target)
}

fn validate(functions: &[Function], types: &[TypeEntry]) -> Result<(), &'static str> {
    let Some(entry) = functions.first() else {
        return Err(INVALID_BYTECODE);
    };
    if !entry.args.is_empty() || entry.globals > LOCAL_BASE {
        return Err(INVALID_BYTECODE);
    }
    let mut depths = Vec::with_capacity(types.len());
    for kind in types {
        let mut depth = 0;
        let mut add = |id: u32| {
            if let Some(index) = id.checked_sub(TYPE_AGGREGATE_BASE) {
                let Some(&nested) = depths.get(index as usize) else {
                    return false;
                };
                depth = depth.max(nested);
            }
            true
        };
        let valid = match kind {
            TypeEntry::Array { element, .. } => add(*element),
            TypeEntry::Record { fields, .. } => fields.iter().all(|(_, id)| add(*id)),
        };
        if !valid || depth >= 256 {
            return Err(INVALID_BYTECODE);
        }
        depths.push(depth + 1);
    }
    for (id, function) in functions.iter().enumerate() {
        let slot = |slot: Slot| {
            if slot.global {
                slot.index < entry.globals
            } else {
                slot.index
                    .checked_sub(LOCAL_BASE)
                    .is_some_and(|index| index < function.locals)
            }
        };
        let arg = |arg: Arg| match arg {
            Arg::Slot(value) | Arg::Frame(value) => slot(value),
            Arg::Const(_) => true,
        };
        let jump = |target: usize| target < function.blocks.len();
        if function.id != id
            || function.blocks.is_empty()
            || function.locals > MAX_SLOTS
            || function.args.len() != function.arg_types.len()
            || !function
                .args
                .iter()
                .all(|&parameter| !parameter.global && slot(parameter))
        {
            return Err(INVALID_BYTECODE);
        }
        for block in &function.blocks {
            if !match block.end {
                End::Open => true,
                End::Jump(target) => jump(target),
                End::Branch(value, yes, no) => arg(value) && jump(yes) && jump(no),
                End::Matches(_, yes, no) => jump(yes) && jump(no),
                End::Return(value) => arg(value),
            } {
                return Err(INVALID_BYTECODE);
            }
            for instruction in &block.instructions {
                let valid = match instruction {
                    Instr::Set(target, value) => slot(*target) && arg(*value),
                    Instr::Call {
                        target,
                        fun,
                        args,
                        catch,
                    } => {
                        slot(*target)
                            && jump(*catch)
                            && functions
                                .get(*fun)
                                .is_some_and(|callee| args.len() == callee.args.len())
                            && args.iter().copied().all(arg)
                    }
                    Instr::Op {
                        target,
                        op,
                        args,
                        catch,
                        ..
                    } => {
                        if *op == LEGACY_CLI_PARSE_TOKENS {
                            return Err("bytecode passes an explicit argument array to parse_args, which now accepts only a CLI configuration name");
                        }
                        slot(*target)
                            && catch.is_none_or(jump)
                            && args.iter().copied().all(arg)
                            && ir::valid_vm_opcode(*op)
                            && (*op != ADDRESS || matches!(args[0], Arg::Frame(_)))
                            && (*op != TSPAWN
                                || matches!(args[0], Arg::Const(id)
                            if id != 0 && id < functions.len() as u64))
                    }
                };
                if !valid {
                    return Err(INVALID_BYTECODE);
                }
            }
        }
    }
    for function in functions {
        for instr in function.blocks.iter().flat_map(|block| &block.instructions) {
            if let Instr::Op {
                op: TSPAWN,
                args: [Arg::Const(id), ..],
                ..
            } = instr
                && ir::thread_uses_globals(functions, *id as usize)
            {
                return Err(INVALID_BYTECODE);
            }
        }
    }
    Ok(())
}

impl Binary for [Arg; 3] {
    fn write(&self, output: &mut Vec<u8>) {
        for arg in self {
            arg.write(output);
        }
    }
    fn read(input: &mut Reader<'_>) -> Option<Self> {
        Some([Arg::read(input)?, Arg::read(input)?, Arg::read(input)?])
    }
}

impl Binary for Function {
    fn write(&self, output: &mut Vec<u8>) {
        self.id.write(output);
        self.globals.write(output);
        self.locals.write(output);
        self.args.write(output);
        self.arg_types.write(output);
        self.result_type.write(output);
        self.blocks.write(output);
    }
    fn read(input: &mut Reader<'_>) -> Option<Self> {
        let id = usize::read(input)?;
        let globals = usize::read(input)?;
        let locals = usize::read(input)?;
        let mut function = Self::new(id);
        function.globals = globals;
        function.locals = locals;
        function.slots = if locals == 0 {
            globals
        } else {
            LOCAL_BASE.checked_add(locals)?
        };
        function.args = Vec::read(input)?;
        function.arg_types = Vec::read(input)?;
        function.result_type = u32::read(input)?;
        function.blocks = Vec::read(input)?;
        Some(function)
    }
}

record!(Slot { index, global });
record!(Block { instructions, end });
variants!(Arg { 0 Slot(value), 1 Frame(value), 2 Const(value) });
variants!(End {
    0 Open, 1 Jump(target), 2 Branch(value, yes, no), 3 Matches(kind, yes, no), 4 Return(value)
});
variants!(Instr {
    0 Op { target, op, ty, args, text, catch }, 1 Call { target, fun, args, catch },
    2 Set(target, value)
});
variants!(TypeEntry { 0 Array { element, length }, 1 Record { name, fields } });

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parser, sema};

    const ANDROID: &str = "aarch64-linux-android";
    const WINDOWS: &str = "x86_64-pc-windows-msvc";
    const LINUX_32: &str = "i686-unknown-linux-gnu";

    #[test]
    fn bytecode_rejects_only_the_removed_cli_opcode() {
        let ast = parser::parse(
            "args Options\n    flag verbose\n    end flag\nend args\nval _parsed = parse_args(Options)",
        ).unwrap();
        let (mut functions, types, _) = sema::compile_for(&ast, 64, WINDOWS).unwrap();
        assert!(decode(&encode(&functions, &types).unwrap(), WINDOWS).is_ok());
        let op = functions.iter_mut()
            .flat_map(|function| &mut function.blocks)
            .flat_map(|block| &mut block.instructions)
            .find_map(|instruction| match instruction {
                Instr::Op { op, .. } if *op == crate::abi::CLI_PARSE_PROCESS => Some(op),
                _ => None,
            }).unwrap();
        *op = LEGACY_CLI_PARSE_TOKENS;
        let error = decode(&encode(&functions, &types).unwrap(), WINDOWS).err().unwrap();
        assert!(error.contains("explicit argument array"));
    }

    fn with_legacy_target(bytes: &[u8], magic: &[u8], target: &str) -> Vec<u8> {
        let mut legacy = magic.to_vec();
        legacy.extend_from_slice(SCHEMA);
        target.to_owned().write(&mut legacy);
        legacy.extend_from_slice(&bytes[magic.len() + SCHEMA.len()..bytes.len() - 4]);
        let crc = zlib_rs::crc32::crc32(0, &legacy);
        legacy.extend_from_slice(&crc.to_le_bytes());
        legacy
    }

    #[test]
    fn bytecode_is_portable_and_accepts_legacy_headers() {
        let ast = parser::parse("val u64 value = 18446744073709551615\nprintln(\"{value}\")").unwrap();
        let (functions, types, _) = sema::compile_for(&ast, 64, ANDROID).unwrap();
        let bytes = encode(&functions, &types).unwrap();
        let (windows_functions, windows_types, _) = sema::compile_for(&ast, 64, WINDOWS).unwrap();
        assert_eq!(bytes, encode(&windows_functions, &windows_types).unwrap());
        assert!(decode(&bytes, LINUX_32).is_ok());
        let legacy = with_legacy_target(&bytes, LEGACY_BYTECODE, ANDROID);
        assert!(decode(&legacy, WINDOWS).is_ok());
    }

    #[test]
    fn system_api_uses_the_vm_platform() {
        let ast = parser::parse("use posix.unistd.getpid\nprintln(\"{getpid()}\")").unwrap();
        let (functions, types, _) = sema::compile_for(&ast, 32, LINUX_32).unwrap();
        let bytes = encode(&functions, &types).unwrap();
        assert!(decode(&bytes, "aarch64-apple-darwin").is_ok());
        assert_eq!(
            decode(&bytes, WINDOWS).err().unwrap(),
            format!("system API getpid is unavailable on {WINDOWS}")
        );

        let ast = parser::parse(
            "def i32 unused()\n    use posix.unistd.getpid\n    (getpid() as i32)\nend def\nprintln(\"Hi\")",
        ).unwrap();
        let (functions, types, _) = sema::compile_for(&ast, 32, LINUX_32).unwrap();
        assert!(decode(&encode(&functions, &types).unwrap(), WINDOWS).is_ok());
    }

    #[test]
    fn archive_has_separate_dependency_and_entry_bytecode() {
        let units = [
            (
                vec!["#deps".into(), "sample".into()],
                parser::parse("def i32 value()\n    (42)\nend def").unwrap(),
            ),
            (
                vec!["#project".into()],
                parser::parse("use sample.value\nprintln(\"{value()}\")").unwrap(),
            ),
        ];
        let (functions, types, _) = sema::modules::compile(
            &units, BTreeSet::from(["sample".into()]), BTreeSet::new(), BTreeMap::new(),
            64, ANDROID, &[], true, true,
        ).unwrap();
        let bytes = pack(&functions, &types).unwrap();
        for name in [b"dependencies/sample.axb".as_slice(), b"project.axb"] {
            assert!(bytes.windows(name.len()).any(|window| window == name));
        }
        assert!(decode(&bytes, WINDOWS).is_err());
        let (linked, _) = unpack(&bytes, WINDOWS).unwrap();
        assert_eq!(linked.len(), functions.len());
        assert_eq!(linked[0].blocks.len(), functions[0].blocks.len());
        let legacy = with_legacy_target(&bytes, LEGACY_ARCHIVE, ANDROID);
        assert!(unpack(&legacy, WINDOWS).is_ok());
    }
}
