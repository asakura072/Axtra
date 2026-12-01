use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;

use regex_automata::nfa::thompson::{
    NFA, State, WhichCaptures,
    pikevm::{Cache, PikeVM},
};
use regex_automata::{Anchored, Input};
use regex_syntax::hir::{Hir, HirKind};

use super::super::{Fault, FaultResult};
use super::{Direction, RegexPattern, Width};

struct Regex {
    forward: PikeVM,
    cache: RefCell<Cache>,
    reverse: NFA,
    width: Width,
}

pub(super) fn compile(source: &str) -> FaultResult<Box<dyn RegexPattern>> {
    let hir = regex_syntax::parse(source).map_err(|error| {
        Fault::new("ValueError", format!("invalid regular expression: {error}"))
    })?;
    let config = NFA::config().nfa_size_limit(Some(16 * 1024 * 1024));
    let build_error = |error| {
        Fault::new(
            "ValueError",
            format!("could not compile regular expression: {error}"),
        )
    };
    let forward = NFA::compiler()
        .configure(config.clone().which_captures(WhichCaptures::Implicit))
        .build_from_hir(&hir)
        .map_err(build_error)?;
    let forward = PikeVM::builder()
        .build_from_nfa(forward)
        .map_err(build_error)?;
    let reverse = NFA::compiler()
        .configure(config.reverse(true).which_captures(WhichCaptures::None))
        .build_from_hir(&hir)
        .map_err(build_error)?;
    Ok(Box::new(Regex {
        cache: RefCell::new(forward.create_cache()),
        forward,
        reverse,
        width: width(&hir),
    }))
}

fn width(hir: &Hir) -> Width {
    match hir.kind() {
        HirKind::Empty | HirKind::Look(_) => Width::fixed(0),
        HirKind::Literal(bytes) => {
            Width::fixed(bytes.0.iter().filter(|&&byte| byte & 0xc0 != 0x80).count())
        }
        HirKind::Class(_) => Width::fixed(1),
        HirKind::Capture(capture) => width(&capture.sub),
        HirKind::Repetition(repeat) => {
            let child = width(&repeat.sub);
            Width {
                min: child.min.saturating_mul(repeat.min as usize),
                max: child
                    .max
                    .saturating_mul(repeat.max.map_or(usize::MAX, |max| max as usize)),
            }
        }
        HirKind::Concat(parts) => parts.iter().map(width).fold(Width::fixed(0), |a, b| Width {
            min: a.min.saturating_add(b.min),
            max: a.max.saturating_add(b.max),
        }),
        HirKind::Alternation(parts) => parts.iter().map(width).fold(
            Width {
                min: usize::MAX,
                max: 0,
            },
            |a, b| Width {
                min: a.min.min(b.min),
                max: a.max.max(b.max),
            },
        ),
    }
}

impl RegexPattern for Regex {
    fn width(&self) -> Width {
        self.width
    }

    fn forward_matches(&self, text: &str, all: bool, anchored: bool) -> Vec<Range<usize>> {
        let mut cache = self.cache.borrow_mut();
        let input = Input::new(text).anchored(if anchored {
            Anchored::Yes
        } else {
            Anchored::No
        });
        if all && !anchored {
            self.forward
                .find_iter(&mut cache, input)
                .map(|matched| matched.range())
                .collect()
        } else {
            self.forward
                .find(&mut cache, input)
                .into_iter()
                .map(|matched| matched.range())
                .collect()
        }
    }

    fn ends(&self, text: &str, start: usize, dir: Direction, first: bool) -> Vec<usize> {
        let reverse = dir == Direction::Reverse;
        if first && !reverse {
            let input = Input::new(text).range(start..).anchored(Anchored::Yes);
            return self
                .forward
                .find(&mut self.cache.borrow_mut(), input)
                .into_iter()
                .map(|matched| matched.end())
                .collect();
        }

        // Composition needs all possible endpoints in regex priority order.
        // Assertions still see the whole input, including surrounding patterns.
        let nfa = if reverse {
            &self.reverse
        } else {
            self.forward.get_nfa()
        };
        let mut pending = vec![(nfa.start_anchored(), start)];
        let mut seen = HashSet::new();
        let mut ends = Vec::new();
        let bytes = text.as_bytes();
        while let Some((state, at)) = pending.pop() {
            if !seen.insert((state, at)) {
                continue;
            }
            let byte_index = if reverse { at.checked_sub(1) } else { Some(at) };
            let byte = byte_index.and_then(|index| bytes.get(index)).copied();
            let next_at = if reverse {
                at.saturating_sub(1)
            } else {
                at + 1
            };
            match nfa.state(state) {
                State::ByteRange { trans } => {
                    if byte.is_some_and(|byte| trans.matches_byte(byte)) {
                        pending.push((trans.next, next_at));
                    }
                }
                State::Sparse(trans) => {
                    if let Some(next) = byte.and_then(|byte| trans.matches_byte(byte)) {
                        pending.push((next, next_at));
                    }
                }
                State::Dense(trans) => {
                    if let Some(next) = byte.and_then(|byte| trans.matches_byte(byte)) {
                        pending.push((next, next_at));
                    }
                }
                State::Look { look, next } => {
                    let look = if reverse { look.reversed() } else { *look };
                    if nfa.look_matcher().matches(look, bytes, at) {
                        pending.push((*next, at));
                    }
                }
                State::Union { alternates } => {
                    pending.extend(alternates.iter().rev().map(|&next| (next, at)))
                }
                State::BinaryUnion { alt1, alt2 } => pending.extend([(*alt2, at), (*alt1, at)]),
                State::Capture { next, .. } => pending.push((*next, at)),
                State::Match { .. } if text.is_char_boundary(at) => {
                    ends.push(at);
                    if first {
                        break;
                    }
                }
                State::Match { .. } | State::Fail => {}
            }
        }
        ends
    }
}
