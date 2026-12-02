use super::{Arg, End, Function, Instr, RuntimeKind, Slot, reachable};
use crate::{abi::*, fixed::Fixed};
use std::collections::HashMap;

type Location = (usize, usize);

fn location(function: usize, slot: Slot) -> Location {
    (if slot.global { 0 } else { function }, slot.index)
}

pub(super) fn is_read(reads: &[Vec<bool>], function: usize, slot: Slot) -> bool {
    let (frame, offset) = location(function, slot);
    reads[frame][offset]
}

pub(super) fn fold_branches(functions: &mut [Function]) {
    if functions
        .iter()
        .flat_map(|f| &f.blocks)
        .flat_map(|b| &b.instructions)
        .any(|i| matches!(i, Instr::Op { op: ADDRESS, .. }))
    {
        return;
    }
    for block in functions
        .iter_mut()
        .flat_map(|function| &mut function.blocks)
    {
        if let End::Branch(arg, yes, no) = block.end
            && let Some(taken) = constant_truth(arg, &block.instructions)
        {
            block.end = End::Jump(if taken { yes } else { no });
        }
    }
}

fn constant_truth(mut source: Arg, instructions: &[Instr]) -> Option<bool> {
    for instruction in instructions.iter().rev() {
        let Arg::Slot(slot) = source else { break };
        if slot.global && matches!(instruction, Instr::Call { .. }) {
            return None;
        }
        if instruction.target() != Some(slot) {
            continue;
        }
        match instruction {
            Instr::Set(_, arg) => source = *arg,
            Instr::Op {
                op: BOOL_LITERAL,
                text,
                catch: None,
                ..
            } => return crate::literal::boolean_text(text),
            _ => return None,
        }
    }
    matches!(source, Arg::Const(0)).then_some(false)
}

// Track values only inside one block. Calls and addressable slots can
// introduce writes that are not visible as assignments here.
pub(super) fn fold_fixed_constants(functions: &mut [Function]) {
    if functions.iter().flat_map(|f| &f.blocks).flat_map(|b| &b.instructions)
        .any(|i| matches!(i, Instr::Op { op: ADDRESS, .. }))
    {
        return;
    }
    for block in functions.iter_mut().flat_map(|f| &mut f.blocks) {
        let mut known = HashMap::<Slot, Fixed>::new();
        for instruction in &mut block.instructions {
            let Some(target) = instruction.target() else { continue };
            let value = |arg| match arg {
                Arg::Slot(slot) => known.get(&slot).copied(),
                _ => None,
            };
            match instruction {
                Instr::Call { .. } => known.clear(),
                Instr::Set(_, source) => {
                    if let Some(n) = value(*source) {
                        known.insert(target, n);
                    } else {
                        known.remove(&target);
                    }
                }
                Instr::Op { op, ty, args, text, catch, .. } => {
                    if *op == FIXED_LITERAL {
                        known.insert(target, Fixed::literal(text, *ty));
                        continue;
                    }
                    let result = value(args[0]).and_then(|a| {
                        let wrap = matches!(args[2], Arg::Const(mode) if mode & WRAP != 0);
                        if *op == CAST_FIXED {
                            return Some(Fixed::new(a.bits, *ty));
                        }
                        if *op == FIXED_NEG {
                            return if wrap {
                                Some(Fixed::new(a.bits.wrapping_neg(), *ty))
                            } else {
                                a.checked_neg().ok()
                            };
                        }
                        let b = value(args[1])?;
                        fold_fixed_binary(*op, a, b, wrap)
                    });
                    if let Some(n) = result {
                        *op = FIXED_LITERAL;
                        *ty = n.ty;
                        *args = [u64::from(n.ty).into(), 0.into(), 0.into()];
                        *text = n.display();
                        *catch = None;
                        known.insert(target, n);
                    } else {
                        known.remove(&target);
                    }
                }
            }
        }
    }
}

fn fold_fixed_binary(op: u32, a: Fixed, b: Fixed, wrap: bool) -> Option<Fixed> {
    macro_rules! fold {
        ($($op:ident),*) => {
            match op {
                $($op => if wrap { a.binary::<$op>(b) } else { a.checked_binary::<$op>(b) }.ok(),)*
                _ => None,
            }
        };
    }
    fold!(FIXED_ADD, FIXED_SUB, FIXED_MUL)
}

pub(super) fn remove_unused(functions: &mut [Function]) -> Vec<Vec<bool>> {
    let (live, _) = reachable(functions, RuntimeKind::Full);
    let mut reads: Vec<_> = functions.iter().map(|f| vec![false; f.slots]).collect();
    let mut dependencies: Vec<Vec<Vec<Location>>> =
        functions.iter().map(|f| vec![vec![]; f.slots]).collect();
    let mut pending = vec![];
    for (function, live_blocks) in functions.iter().zip(&live) {
        let operand_location = |arg: &Arg| match arg {
            Arg::Slot(slot) | Arg::Frame(slot) => Some(location(function.id, *slot)),
            Arg::Const(_) => None,
        };
        for (block, _) in function
            .blocks
            .iter()
            .zip(live_blocks)
            .filter(|(_, live)| **live)
        {
            for instruction in &block.instructions {
                let operands = instruction.operands().iter().filter_map(operand_location);
                if instruction.is_removable() {
                    let (frame, offset) = location(function.id, instruction.target().unwrap());
                    // A mutable slot may have multiple reaching definitions.
                    dependencies[frame][offset].extend(operands);
                } else {
                    pending.extend(operands);
                }
            }
            if let End::Branch(arg, ..) | End::Return(arg) = &block.end {
                pending.extend(operand_location(arg));
            }
        }
    }
    while let Some((frame, offset)) = pending.pop() {
        if !std::mem::replace(&mut reads[frame][offset], true) {
            pending.append(&mut dependencies[frame][offset]);
        }
    }
    for (function, live_blocks) in functions.iter_mut().zip(&live) {
        for (block, _) in function
            .blocks
            .iter_mut()
            .zip(live_blocks)
            .filter(|(_, live)| **live)
        {
            block.instructions.retain(|instruction| {
                !instruction.is_removable()
                    || is_read(&reads, function.id, instruction.target().unwrap())
            });
        }
    }
    reads
}
