pub(crate) fn normalize(formula: &str, names: &[String]) -> String {
    // Symplex recognizes 2x and x y. Split the common mathematical shorthand
    // xy only when every letter is a declared one-letter variable.
    let mut normalized = String::with_capacity(formula.len());
    let mut chars = formula.chars().peekable();
    while let Some(ch) = chars.next() {
        if !ch.is_alphabetic() && ch != '_' {
            normalized.push(ch);
            continue;
        }
        let mut identifier = String::from(ch);
        while let Some(next) = chars.next_if(|ch| ch.is_alphanumeric() || *ch == '_') {
            identifier.push(next);
        }
        if !names.contains(&identifier)
            && !matches!(identifier.as_str(), "pi" | "inf" | "nan")
            && chars.peek() != Some(&'(')
            && identifier.chars().all(|ch| names.iter().any(|name| name.chars().eq([ch])))
        {
            for (index, ch) in identifier.chars().enumerate() {
                if index != 0 { normalized.push('*'); }
                normalized.push(ch);
            }
        } else {
            normalized.push_str(&identifier);
        }
    }
    normalized
}
