use super::{Arg, End, Function, Instr, RuntimeKind, Slot, reachable};
use crate::abi::{ADDRESS, BOOL_LITERAL};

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
            } => {
                return match text.as_str() {
                    "true" | "1" => Some(true),
                    "false" | "0" => Some(false),
                    _ => None,
                };
            }
            _ => return None,
        }
    }
    matches!(source, Arg::Const(0)).then_some(false)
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
