pub fn boolean(word: &str) -> Option<bool> {
    match word {
        "true" | "True" | "TRUE" => Some(true),
        "false" | "False" | "FALSE" => Some(false),
        _ => None,
    }
}

pub fn boolean_text(text: &str) -> Option<bool> {
    match text {
        "1" => Some(true),
        "0" => Some(false),
        _ => boolean(text),
    }
}

#[inline(never)]
pub fn radix(text: &str) -> Result<(&str, u32), &'static str> {
    if let Some((digits, suffix)) = text.rsplit_once('_') {
        let base = suffix
            .parse::<u32>()
            .ok()
            .filter(|base| (2..=36).contains(base))
            .ok_or("invalid literal radix")?;
        return Ok((digits, base));
    }
    Ok(match text.as_bytes().get(..2) {
        Some(b"0b" | b"0B") => (&text[2..], 2),
        Some(b"0o" | b"0O") => (&text[2..], 8),
        Some(b"0x" | b"0X") => (&text[2..], 16),
        _ => (text, 10),
    })
}
