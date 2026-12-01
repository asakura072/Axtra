use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use gix_encoding::{Converter, Encoding};
use unicode_general_category::{GeneralCategory, get_general_category};

use super::*;

mod regex_pattern;

type Node = Rc<Pattern>;

pub(super) enum Pattern {
    Literal(Rc<str>),
    Range(char, char),
    Class(fn(char) -> bool),
    Encoded(ScalarTest),
    Any(bool),
    Repeat(Node, usize, Option<usize>, bool),
    Not(Node, Width),
    Pair(Combine, Node, Node),
    Regex(Box<dyn RegexPattern>),
}

// Native programs using only Axtra patterns can link the ordinary matcher
// without linking the regex engine.
pub(super) trait RegexPattern {
    fn width(&self) -> Width;
    fn ends(&self, text: &str, start: usize, dir: Direction, first: bool) -> Vec<usize>;
    fn forward_matches(&self, text: &str, all: bool, anchored: bool) -> Vec<Range<usize>>;
}

#[derive(Clone, Copy)]
pub(super) enum Combine {
    Sequence,
    Before,
    After,
    Either,
    Both,
}

#[derive(Clone, Copy)]
pub(super) struct Width {
    min: usize,
    max: usize,
}

impl Width {
    fn fixed(n: usize) -> Self {
        Self { min: n, max: n }
    }
}

impl Pattern {
    fn width<const REGEX: bool>(&self) -> Width {
        match self {
            Self::Literal(s) => Width::fixed(s.chars().count()),
            Self::Range(..) | Self::Class(_) | Self::Encoded(_) => Width::fixed(1),
            Self::Any(_) => Width {
                min: 0,
                max: usize::MAX,
            },
            Self::Not(_, width) => *width,
            Self::Regex(regex) if REGEX => regex.width(),
            Self::Regex(_) => unreachable!(),
            Self::Repeat(child, min, max, _) => {
                let child = child.width::<REGEX>();
                Width {
                    min: child.min.saturating_mul(*min),
                    max: child.max.saturating_mul(max.unwrap_or(usize::MAX)),
                }
            }
            Self::Pair(op, a, b) => {
                let a = a.width::<REGEX>();
                match op {
                    Combine::Before | Combine::After => a,
                    _ => {
                        let b = b.width::<REGEX>();
                        match op {
                            Combine::Sequence => Width {
                                min: a.min.saturating_add(b.min),
                                max: a.max.saturating_add(b.max),
                            },
                            Combine::Either => Width {
                                min: a.min.min(b.min),
                                max: a.max.max(b.max),
                            },
                            Combine::Both => Width {
                                min: a.min.max(b.min),
                                max: a.max.min(b.max),
                            },
                            _ => unreachable!(),
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(super) enum Direction {
    Forward,
    Reverse,
}

type Ends = Rc<[usize]>;

struct Matcher<'a, const REGEX: bool> {
    source: &'a str,
    offsets: Vec<usize>,
    chars: Vec<char>,
    memo: HashMap<(*const Pattern, usize, Direction), Ends>,
}

impl<'a, const REGEX: bool> Matcher<'a, REGEX> {
    fn new(source: &'a str) -> Self {
        let (mut offsets, chars): (Vec<_>, Vec<_>) = source.char_indices().unzip();
        offsets.push(source.len());
        Self {
            source,
            offsets,
            chars,
            memo: HashMap::new(),
        }
    }

    fn step(&self, start: usize, width: usize, dir: Direction) -> Option<usize> {
        match dir {
            Direction::Forward => start
                .checked_add(width)
                .filter(|&end| end <= self.chars.len()),
            Direction::Reverse => start.checked_sub(width),
        }
    }

    fn span(&self, a: usize, b: usize) -> Range<usize> {
        self.offsets[a.min(b)]..self.offsets[a.max(b)]
    }

    fn literal(&self, start: usize, value: &str, dir: Direction) -> Option<usize> {
        let where_ = self.offsets[start];
        let end = match dir {
            Direction::Forward if self.source[where_..].starts_with(value) => where_ + value.len(),
            Direction::Reverse if self.source[..where_].ends_with(value) => where_ - value.len(),
            _ => return None,
        };
        self.offsets.binary_search(&end).ok()
    }

    fn atom(&self, pattern: &Pattern, start: usize, dir: Direction) -> Option<Option<usize>> {
        let one = |test: &dyn Fn(char) -> bool| {
            let end = self.step(start, 1, dir)?;
            test(self.chars[start.min(end)]).then_some(end)
        };
        Some(match pattern {
            Pattern::Literal(s) => self.literal(start, s, dir),
            Pattern::Range(lo, hi) => one(&|c| (*lo..=*hi).contains(&c)),
            Pattern::Class(test) => one(test),
            Pattern::Encoded(test) => one(test.as_ref()),
            _ => return None,
        })
    }

    fn regex_ends(
        &self,
        regex: &dyn RegexPattern,
        start: usize,
        dir: Direction,
        first: bool,
    ) -> impl Iterator<Item = usize> {
        regex.ends(self.source, self.offsets[start], dir, first)
            .into_iter()
            .map(|end| {
                self.offsets
                    .binary_search(&end)
                    .expect("regex match is a UTF-8 boundary")
            })
    }

    fn edges(&mut self, pattern: &Node, start: usize, dir: Direction) -> Ends {
        if let Some(end) = self.atom(pattern, start, dir) {
            return end.into_iter().collect();
        }
        let key = (Rc::as_ptr(pattern), start, dir);
        if let Some(ends) = self.memo.get(&key) {
            return ends.clone();
        }
        let ends: Ends = match pattern.as_ref() {
            Pattern::Any(lazy) => {
                let limit = self.remaining(start, dir);
                let widths = 0..=limit;
                if *lazy {
                    widths.map(|n| self.step(start, n, dir).unwrap()).collect()
                } else {
                    widths
                        .rev()
                        .map(|n| self.step(start, n, dir).unwrap())
                        .collect()
                }
            }
            Pattern::Not(child, width) => {
                let excluded: HashSet<_> = self.edges(child, start, dir).iter().copied().collect();
                (width.min..=width.max.min(self.remaining(start, dir)))
                    .rev()
                    .map(|n| self.step(start, n, dir).unwrap())
                    .filter(|end| !excluded.contains(end))
                    .collect()
            }
            Pattern::Repeat(child, min, max, lazy) => {
                self.repeat(child, start, dir, *min, *max, *lazy).into()
            }
            Pattern::Pair(op, a, b) => self.combine(*op, a, b, start, dir).into(),
            Pattern::Regex(regex) if REGEX => {
                self.regex_ends(regex.as_ref(), start, dir, false).collect()
            }
            _ => unreachable!(),
        };
        self.memo.insert(key, ends.clone());
        ends
    }

    fn first(&mut self, pattern: &Node, start: usize, dir: Direction) -> Option<usize> {
        use Combine::*;
        use Direction::*;
        if let Some(end) = self.atom(pattern, start, dir) {
            return end;
        }
        match pattern.as_ref() {
            Pattern::Any(true) => Some(start),
            Pattern::Any(false) => self.step(start, self.remaining(start, dir), dir),
            Pattern::Literal(s) => self.literal(start, s, dir),
            Pattern::Regex(regex) if REGEX => {
                self.regex_ends(regex.as_ref(), start, dir, true).next()
            }
            Pattern::Pair(Either, a, b) => self
                .first(a, start, dir)
                .or_else(|| self.first(b, start, dir)),
            Pattern::Pair(Sequence, a, b) => {
                let (first, second) = if dir == Forward { (a, b) } else { (b, a) };
                if let Pattern::Any(lazy) = first.as_ref() {
                    if let Pattern::Literal(literal) = second.as_ref() {
                        let at = self.offsets[start];
                        let end = match (dir, lazy) {
                            (Forward, true) => {
                                at + self.source[at..].find(literal.as_ref())? + literal.len()
                            }
                            (Forward, false) => {
                                at + self.source[at..].rfind(literal.as_ref())? + literal.len()
                            }
                            (Reverse, true) => self.source[..at].rfind(literal.as_ref())?,
                            (Reverse, false) => self.source[..at].find(literal.as_ref())?,
                        };
                        return self.offsets.binary_search(&end).ok();
                    }
                    let last = self.remaining(start, dir);
                    return (0..=last).find_map(|n| {
                        let width = if *lazy { n } else { last - n };
                        let edge = self.step(start, width, dir).unwrap();
                        self.first(second, edge, dir)
                    });
                }
                self.edges(first, start, dir)
                    .iter()
                    .find_map(|&edge| self.first(second, edge, dir))
            }
            Pattern::Pair(Before | After, a, b) => {
                let before = matches!(pattern.as_ref(), Pattern::Pair(Before, ..));
                if before == (dir == Forward) {
                    self.edges(a, start, dir)
                        .iter()
                        .copied()
                        .find(|&end| self.first(b, end, dir).is_some())
                } else {
                    let opposite = if dir == Forward { Reverse } else { Forward };
                    self.first(b, start, opposite)?;
                    self.first(a, start, dir)
                }
            }
            _ => self.edges(pattern, start, dir).first().copied(),
        }
    }

    fn remaining(&self, start: usize, dir: Direction) -> usize {
        match dir {
            Direction::Forward => self.chars.len() - start,
            Direction::Reverse => start,
        }
    }

    fn combine(
        &mut self,
        op: Combine,
        a: &Node,
        b: &Node,
        start: usize,
        dir: Direction,
    ) -> Vec<usize> {
        use Combine::*;
        use Direction::*;
        match (op, dir) {
            (Sequence, _) => {
                let (first, second) = if dir == Forward { (a, b) } else { (b, a) };
                let mut seen = HashSet::new();
                let mut ends = Vec::new();
                for &edge in self.edges(first, start, dir).iter() {
                    ends.extend(
                        self.edges(second, edge, dir)
                            .iter()
                            .copied()
                            .filter(|end| seen.insert(*end)),
                    );
                }
                ends
            }
            (Before, Forward) | (After, Reverse) => self
                .edges(a, start, dir)
                .iter()
                .copied()
                .filter(|&end| !self.edges(b, end, dir).is_empty())
                .collect(),
            (Before, Reverse) | (After, Forward) => {
                let context_dir = if dir == Forward { Reverse } else { Forward };
                if self.edges(b, start, context_dir).is_empty() {
                    Vec::new()
                } else {
                    self.edges(a, start, dir).to_vec()
                }
            }
            (Either, _) | (Both, _) => {
                let left = self.edges(a, start, dir);
                let right = self.edges(b, start, dir);
                if matches!(op, Either) {
                    let mut seen = HashSet::new();
                    left.iter()
                        .chain(right.iter())
                        .copied()
                        .filter(|end| seen.insert(*end))
                        .collect()
                } else {
                    let right: HashSet<_> = right.iter().copied().collect();
                    left.iter()
                        .copied()
                        .filter(|end| right.contains(end))
                        .collect()
                }
            }
        }
    }

    fn repeat(
        &mut self,
        child: &Node,
        start: usize,
        dir: Direction,
        min: usize,
        max: Option<usize>,
        lazy: bool,
    ) -> Vec<usize> {
        let max = max.unwrap_or(usize::MAX);
        let mut frontier = vec![start];
        let mut result = HashSet::new();
        for count in 0..=max {
            if count >= min {
                result.extend(frontier.iter().copied());
            }
            if count == max {
                break;
            }
            let mut next = Vec::new();
            for &point in &frontier {
                next.extend_from_slice(&self.edges(child, point, dir));
            }
            next.sort_unstable();
            next.dedup();
            if next.is_empty() {
                break;
            }
            if next == frontier {
                // An unchanged frontier remains unchanged at every later count.
                result.extend(next);
                break;
            }
            frontier = next;
        }
        let mut edges: Vec<_> = result.into_iter().collect();
        edges.sort_unstable_by_key(|end| {
            let distance = start.abs_diff(*end);
            if lazy {
                distance
            } else {
                usize::MAX - distance
            }
        });
        edges
    }
}

fn literal_matches(
    source: &str,
    value: &str,
    dir: Direction,
    all: bool,
    anchored: bool,
) -> Vec<Range<usize>> {
    use Direction::*;
    if anchored {
        let location = match dir {
            Forward => source.starts_with(value).then_some(0),
            Reverse => source.ends_with(value).then(|| source.len() - value.len()),
        };
        return location
            .into_iter()
            .map(|at| at..at + value.len())
            .collect();
    }
    let limit = if all { usize::MAX } else { 1 };
    match dir {
        Forward => source
            .match_indices(value)
            .take(limit)
            .map(|(at, m)| at..at + m.len())
            .collect(),
        Reverse => source
            .rmatch_indices(value)
            .take(limit)
            .map(|(at, m)| at..at + m.len())
            .collect(),
    }
}

fn matches<const REGEX: bool>(
    source: &str,
    pattern: &Node,
    dir: Direction,
    all: bool,
    anchored: bool,
) -> Vec<Range<usize>> {
    use Direction::*;
    if let Pattern::Literal(value) = pattern.as_ref() {
        return literal_matches(source, value, dir, all, anchored);
    }
    if REGEX
        && dir == Forward
        && let Pattern::Regex(regex) = pattern.as_ref()
    {
        return regex.forward_matches(source, all, anchored);
    }
    let mut matcher = Matcher::<REGEX>::new(source);
    let mut start = if dir == Forward {
        0
    } else {
        matcher.chars.len()
    };
    let mut found = Vec::new();
    loop {
        let end = matcher.first(pattern, start, dir);
        if let Some(end) = end {
            found.push(matcher.span(start, end));
            if !all || anchored {
                break;
            }
            if end != start {
                start = end;
                continue;
            }
        }
        if anchored {
            break;
        }
        let Some(next) = matcher.step(start, 1, dir) else {
            break;
        };
        start = next;
    }
    found
}

#[cfg(test)]
mod regex_tests {
    use super::*;

    #[test]
    fn regex_edges_preserve_context_and_can_complete_a_sequence() {
        let regex = |source| Rc::new(Pattern::Regex(regex_pattern::compile(source).ok().unwrap()));
        let sequence = Rc::new(Pattern::Pair(
            Combine::Sequence,
            regex("a|ab"),
            Rc::new(Pattern::Literal("c".into())),
        ));
        assert_eq!(
            matches::<true>("abc", &sequence, Direction::Forward, false, false),
            [0..3]
        );
        assert_eq!(
            matches::<true>("abc", &sequence, Direction::Reverse, false, true),
            [0..3]
        );
        assert!(matches::<true>("ba", &regex("^a"), Direction::Reverse, false, true).is_empty());
        let text = "山 café";
        assert_eq!(
            matches::<true>(text, &regex(r"\bcafé\b"), Direction::Reverse, false, true),
            [4..9]
        );
    }
}

fn decimal_digit(c: char) -> bool {
    get_general_category(c) == GeneralCategory::DecimalNumber
}

fn letter(c: char) -> bool {
    matches!(
        get_general_category(c),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
    )
}

fn class(name: &str) -> fn(char) -> bool {
    match name {
        "letter" => letter,
        "digit" => decimal_digit,
        "whitespace" => char::is_whitespace,
        "lowercase" => char::is_lowercase,
        "uppercase" => char::is_uppercase,
        "alphanumeric" => |c| letter(c) || decimal_digit(c),
        _ => unreachable!("unknown character class"),
    }
}

type ScalarTest = Box<dyn Fn(char) -> bool>;

fn unicode_contains(hex: &str) -> ScalarTest {
    let digits = hex.len();
    let needle = u32::from_str_radix(hex, 16).expect("validated hexadecimal code");
    let mask = (1 << (4 * digits)) - 1;
    Box::new(move |character| {
        let code = character as u32;
        let width = (32 - code.leading_zeros()).max(1).div_ceil(4) as usize;
        width >= digits && (0..=width - digits).any(|p| (code >> (4 * p)) & mask == needle)
    })
}

fn test_bytes(bytes: &[u8], byte: u8, index: Option<usize>) -> bool {
    match index {
        Some(i) => bytes.get(i) == Some(&byte),
        None => bytes.contains(&byte),
    }
}

fn utf_contains(label: &str, hex: &str, index: Option<usize>) -> ScalarTest {
    let byte = u8::from_str_radix(hex, 16).expect("validated hexadecimal byte");
    let encoding = match label {
        "utf-8" | "utf8" => (8, false),
        "utf-16le" => (16, true),
        "utf-16be" => (16, false),
        "utf-32le" => (32, true),
        "utf-32be" => (32, false),
        _ => unreachable!("validated Unicode encoding"),
    };
    Box::new(move |character| {
        let mut bytes = [0; 4];
        let length = match encoding {
            (8, _) => character.encode_utf8(&mut bytes).len(),
            (16, little) => {
                let mut units = [0; 2];
                let units = character.encode_utf16(&mut units);
                for (chunk, &unit) in bytes.chunks_exact_mut(2).zip(units.iter()) {
                    let pair = if little {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    };
                    chunk.copy_from_slice(&pair);
                }
                units.len() * 2
            }
            (_, little) => {
                let scalar = character as u32;
                bytes = if little {
                    scalar.to_le_bytes()
                } else {
                    scalar.to_be_bytes()
                };
                4
            }
        };
        test_bytes(&bytes[..length], byte, index)
    })
}

fn encoded(hex: &str, label: &str, index: Option<usize>) -> FaultResult<ScalarTest> {
    let byte = u8::from_str_radix(hex, 16).expect("validated hexadecimal byte");
    let encoding = Encoding::for_label(label.as_bytes())
        .ok_or_else(|| Fault::new("ValueError", format!("unknown encoding {label}")))?;
    Ok(Box::new(move |character| {
        let mut input = [0; 4];
        let mut bytes = [0; 16];
        let mut converter = Converter::new(Encoding::Utf8, encoding);
        let Ok(progress) = converter.convert(
            character.encode_utf8(&mut input).as_bytes(),
            &mut bytes,
            true,
        ) else {
            return false;
        };
        let mut length = progress.written;
        if encoding == Encoding::Iso2022Jp && length > 1 && bytes[0] == 0x1b {
            // Each scalar is encoded as a complete, standalone sequence.
            bytes[length..length + 3].copy_from_slice(b"\x1b(B");
            length += 3;
        }
        let bytes = &bytes[..length];
        match index {
            Some(i) => bytes.get(i) == Some(&byte),
            None => bytes.contains(&byte),
        }
    }))
}

impl State {
    fn text_pattern(&self, id: Handle) -> FaultResult<Node> {
        match self.value(id) {
            Some(Value::Pattern(pattern)) => Ok(pattern.clone()),
            Some(Value::Text(s)) => Ok(Rc::new(Pattern::Literal(s.clone()))),
            Some(Value::Char(c)) => Ok(Rc::new(Pattern::Literal(c.to_string().into()))),
            _ => Err(Fault::new("ValueError", "expected a Pattern, str or char")),
        }
    }

    fn text_index(&self, value: Handle) -> FaultResult<Option<usize>> {
        if value == 0 {
            return Ok(None);
        }
        Ok(Some(self.text_unsigned(value)?.unwrap_or(usize::MAX)))
    }

    fn text_unsigned(&self, value: Handle) -> FaultResult<Option<usize>> {
        Ok(usize::try_from(self.fixed(value)?.bits).ok())
    }

    fn text_count(&self, value: Handle) -> FaultResult<usize> {
        self.text_unsigned(value)?
            .ok_or_else(|| Fault::new("ValueError", "pattern repetition count is out of range"))
    }

    pub(super) fn pattern_operation<const OP: u32, const REGEX: bool>(
        &mut self,
        a: Handle,
        b: Handle,
        c: Handle,
        text: &str,
    ) -> FaultResult<Handle> {
        let pattern = match OP {
            PAT_LITERAL => return Ok(self.allocate(Value::Pattern(self.text_pattern(a)?))),
            PAT_RANGE => {
                let scalar = |id| {
                    let word = self.word(id)?;
                    let mut chars = word.chars();
                    chars
                        .next()
                        .filter(|_| chars.next().is_none())
                        .ok_or_else(|| {
                            Fault::new(
                                "ValueError",
                                "character range endpoints must contain one character",
                            )
                        })
                };
                let (lo, hi) = (scalar(a)?, scalar(b)?);
                if lo > hi {
                    return Err(Fault::new(
                        "ValueError",
                        "character range start exceeds its end",
                    ));
                }
                Pattern::Range(lo, hi)
            }
            PAT_CLASS => Pattern::Class(class(text)),
            PAT_ANY => Pattern::Any(text == "lazy"),
            PAT_REPEAT => {
                let min = if b == 0 { 0 } else { self.text_count(b)? };
                let max = match text {
                    "fixed" => Some(min),
                    "bounded" => Some(self.text_count(c)?),
                    _ => None,
                };
                if max.is_some_and(|max| max < min) {
                    return Err(Fault::new(
                        "ValueError",
                        "repetition minimum exceeds its maximum",
                    ));
                }
                Pattern::Repeat(self.text_pattern(a)?, min, max, text == "lazy")
            }
            PAT_NOT => {
                let child = self.text_pattern(a)?;
                let mut width = child.width::<REGEX>();
                // Disjoint lengths still have a useful scalar complement.
                if width.min > width.max {
                    width = Width::fixed(1);
                }
                Pattern::Not(child, width)
            }
            PAT_COMBINE => {
                let op = match text {
                    "+" => Combine::Sequence,
                    "or" => Combine::Either,
                    "and" => Combine::Both,
                    "before" => Combine::Before,
                    "after" => Combine::After,
                    _ => unreachable!("unknown pattern operator"),
                };
                let (a, b) = (self.text_pattern(a)?, self.text_pattern(b)?);
                if matches!(op, Combine::Sequence)
                    && let (Pattern::Literal(a), Pattern::Literal(b)) = (a.as_ref(), b.as_ref())
                {
                    Pattern::Literal(format!("{a}{b}").into())
                } else {
                    Pattern::Pair(op, a, b)
                }
            }
            PAT_COUNT => {
                let count = self.number(a)?.integer()?.to_u128().unwrap_or(u128::MAX);
                return Ok(self.allocate(Value::Number(Number::Fixed(Fixed::new(count, U128)))));
            }
            PAT_UNICODE => Pattern::Encoded(unicode_contains(text)),
            PAT_REGEX => Pattern::Regex(regex_pattern::compile(&self.word(a)?)?),
            PAT_ENCODED | PAT_UTF => {
                let (label, hex) = text.split_once(':').expect("validated encoding and hex");
                let index = self.text_index(a)?;
                let test = match OP {
                    PAT_UNICODE => unicode_contains(hex),
                    PAT_UTF => utf_contains(label, hex, index),
                    _ => encoded(hex, label, index)?,
                };
                Pattern::Encoded(test)
            }
            _ => unreachable!(),
        };
        Ok(self.allocate(Value::Pattern(Rc::new(pattern))))
    }

    pub(super) fn text_operation<const OP: u32, const LITERAL: bool, const REGEX: bool>(
        &mut self,
        a: Handle,
        b: Handle,
        c: Handle,
    ) -> FaultResult<Handle> {
        use Direction::*;
        if OP == TEXT_OPTIONS {
            return Ok(self.allocate(Value::Array {
                values: Rc::new(vec![a, b, c]),
                bound: None,
                zero: 0,
            }));
        }
        if OP == TEXT_JOIN {
            let Some(Value::Array { values, .. }) = self.value(a) else {
                return Err(Fault::new("ValueError", "expected an array of strings"));
            };
            let separator = self.word(b)?;
            let mut out = String::new();
            for (i, &part) in values.iter().enumerate() {
                if i != 0 {
                    out.push_str(&separator);
                }
                out.push_str(&self.word(part)?);
            }
            return Ok(self.std_box_text(out));
        }
        let source = self.word(a)?;
        let options = match self.value(c) {
            Some(Value::Array { values, .. }) => [values[0], values[1], values[2]],
            _ => [0; 3],
        };
        let (dir, all, anchored) = match OP {
            TEXT_STARTS | TEXT_REMOVE_PREFIX => (Forward, false, true),
            TEXT_ENDS | TEXT_REMOVE_SUFFIX => (Reverse, false, true),
            TEXT_CONTAINS => (Forward, false, false),
            TEXT_FIND => (
                if self.boolean(options[2]) {
                    Reverse
                } else {
                    Forward
                },
                self.boolean(options[1]),
                false,
            ),
            TEXT_REPLACE => (Forward, self.boolean(options[1]), false),
            TEXT_SPLIT | TEXT_REMOVE => (Forward, self.boolean(c), false),
            _ => unreachable!(),
        };
        let found = if LITERAL {
            literal_matches(&source, &self.word(b)?, dir, all, anchored)
        } else {
            matches::<REGEX>(&source, &self.text_pattern(b)?, dir, all, anchored)
        };
        match OP {
            TEXT_CONTAINS | TEXT_STARTS | TEXT_ENDS => {
                Ok(self.allocate(Value::Bool(!found.is_empty())))
            }
            TEXT_FIND => {
                let result: Vec<_> = found
                    .into_iter()
                    .map(|part| source[part].to_owned())
                    .collect();
                Ok(self.std_box_strings(result))
            }
            TEXT_SPLIT => {
                let mut result = Vec::with_capacity(found.len() + 1);
                let mut at = 0;
                for part in found {
                    result.push(source[at..part.start].to_owned());
                    at = part.end;
                }
                result.push(source[at..].to_owned());
                Ok(self.std_box_strings(result))
            }
            TEXT_REPLACE | TEXT_REMOVE | TEXT_REMOVE_PREFIX | TEXT_REMOVE_SUFFIX => {
                if found.is_empty() {
                    return Ok(a);
                }
                let replacement = if OP == TEXT_REPLACE {
                    self.word(options[0])?
                } else {
                    Cow::Borrowed("")
                };
                let mut result = String::with_capacity(source.len());
                let mut at = 0;
                for part in found {
                    result.push_str(&source[at..part.start]);
                    result.push_str(&replacement);
                    at = part.end;
                }
                result.push_str(&source[at..]);
                Ok(self.std_box_text(result))
            }
            _ => unreachable!(),
        }
    }
}
