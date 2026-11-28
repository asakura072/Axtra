use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub(super) fn missing_symbols<'a>(
    archive: &Path,
    required: &BTreeSet<&'a str>,
) -> Option<Vec<&'a str>> {
    if required.is_empty() {
        return Some(Vec::new());
    }
    missing_from_index(File::open(archive).ok()?, required)
}

fn missing_from_index<'a>(
    mut archive: impl Read,
    required: &BTreeSet<&'a str>,
) -> Option<Vec<&'a str>> {
    let mut header = [0; 68];
    archive.read_exact(&mut header).ok()?;
    if &header[..8] != b"!<arch>\n" || &header[66..] != b"`\n" {
        return None;
    }
    // COFF and GNU archives use a big-endian offset table followed by NUL-terminated names.
    // Other archive formats can still be checked by the target's linker.
    let width = match std::str::from_utf8(&header[8..24]).ok()?.trim() {
        "/" => 4,
        "/SYM64/" => 8,
        _ => return None,
    };
    let length: usize = std::str::from_utf8(&header[56..66])
        .ok()?
        .trim()
        .parse()
        .ok()?;
    if !(width..=16 * 1024 * 1024).contains(&length) {
        return None;
    }
    let mut payload = vec![0; length];
    archive.read_exact(&mut payload).ok()?;
    let count = if width == 4 {
        u64::from(u32::from_be_bytes(payload[..4].try_into().ok()?))
    } else {
        u64::from_be_bytes(payload[..8].try_into().ok()?)
    };
    let names_start = usize::try_from(count)
        .ok()?
        .checked_add(1)?
        .checked_mul(width)?;
    let names = payload.get(names_start..)?;
    let mut missing = required.clone();
    for name in names.split(|&byte| byte == 0) {
        if let Ok(name) = std::str::from_utf8(name) {
            // 32-bit COFF may prefix C exports with an underscore.
            missing.remove(name.strip_prefix('_').unwrap_or(name));
            if missing.is_empty() {
                break;
            }
        }
    }
    Some(missing.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_missing_exports_without_scanning_object_members() {
        let names = b"_ax_cli_get\0ax_cli_parse_process\0";
        let mut archive = format!(
            "!<arch>\n{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            "/",
            0,
            0,
            0,
            0,
            12 + names.len(),
        )
        .into_bytes();
        archive.extend_from_slice(&[0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
        archive.extend_from_slice(names);
        archive.extend_from_slice(b"ax_init_args\0");
        let required = BTreeSet::from(["ax_cli_get", "ax_cli_parse_process", "ax_init_args"]);
        assert_eq!(
            missing_from_index(archive.as_slice(), &required),
            Some(vec!["ax_init_args"])
        );
    }
}
