use axc::abi::*;
use axc::ir::{Arg, BlockId, End, Function, Instr, LOCAL_BASE, Slot, TypeEntry, TypeId, TypeTable};
use axrt::interpreter::{execute, fault, spawn_interpreted};
use std::sync::Arc;

pub struct Program {
    functions: Vec<Function>,
    types: TypeTable,
    addressed: bool,
}

struct Frame {
    id: u64,
    function: usize,
    block: BlockId,
    next: usize,
    caller: Option<(Slot, BlockId)>,
}

impl Frame {
    fn enter(function: &Function, caller: Option<(Slot, BlockId)>) -> Self {
        Self {
            id: axrt::ax_enter(function.locals as u64),
            function: function.id,
            block: 0,
            next: 0,
            caller,
        }
    }

    fn jump(&mut self, block: BlockId) {
        self.block = block;
        self.next = 0;
    }
}

impl Program {
    pub fn new(functions: Vec<Function>, types: TypeTable, interactive: bool) -> Self {
        let addressed = interactive
            || functions.iter().flat_map(|fun| &fun.blocks).any(|block| {
                block
                    .instructions
                    .iter()
                    .any(|instr| matches!(instr, Instr::Op { op: ADDRESS, .. }))
            });
        Self {
            functions,
            types,
            addressed,
        }
    }

    fn location(&self, frame: &Frame, slot: Slot) -> (u64, u64) {
        if slot.global {
            (0, slot.index as u64)
        } else {
            let offset = slot.index - LOCAL_BASE;
            (frame.id, offset as u64)
        }
    }

    pub fn globals(&self) -> usize {
        self.functions[0].globals
    }

    fn load(&self, frame: &Frame, arg: Arg) -> u64 {
        match arg {
            Arg::Const(value) => value,
            Arg::Frame(slot) => self.location(frame, slot).0,
            Arg::Slot(slot) => {
                let (owner, index) = self.location(frame, slot);
                if self.addressed {
                    axrt::ax_get_addressed(owner, index)
                } else {
                    axrt::ax_get(owner, index)
                }
            }
        }
    }

    fn store(&self, frame: &Frame, slot: Slot, value: u64) {
        let (owner, index) = self.location(frame, slot);
        if self.addressed {
            axrt::ax_set_addressed(owner, index, value);
        } else {
            axrt::ax_set(owner, index, value);
        }
    }

    pub fn execute(self: &Arc<Self>, entry: usize, argument: Option<u64>) -> u64 {
        let function = &self.functions[entry];
        let frame = Frame::enter(function, None);
        if let (Some(argument), Some(&slot)) = (argument, function.args.first()) {
            self.store(&frame, slot, axrt::ax_box_native(argument, U64));
        }
        let mut stack = vec![frame];
        loop {
            let frame = stack.last_mut().unwrap();
            let block = &self.functions[frame.function].blocks[frame.block];
            if let Some(instruction) = block.instructions.get(frame.next) {
                frame.next += 1;
                match instruction {
                    Instr::Set(slot, arg) => self.store(frame, *slot, self.load(frame, *arg)),
                    Instr::Collect => axrt::ax_collect(),
                    Instr::Op {
                        target,
                        op,
                        args,
                        text,
                        catch,
                        ..
                    } => {
                        let result = self.operation(frame, *op, *args, text);
                        if let Some(catch) = catch.filter(|_| axrt::ax_pending() != 0) {
                            frame.jump(catch);
                        } else {
                            self.store(frame, *target, result);
                        }
                    }
                    Instr::Call {
                        target,
                        fun,
                        args,
                        catch,
                    } => {
                        let callee = &self.functions[*fun];
                        let child = Frame::enter(callee, Some((*target, *catch)));
                        for (&slot, &arg) in callee.args.iter().zip(args) {
                            self.store(&child, slot, self.load(frame, arg));
                        }
                        stack.push(child);
                    }
                }
                continue;
            }

            let result = match &block.end {
                End::Jump(block) => {
                    frame.jump(*block);
                    continue;
                }
                End::Branch(arg, yes, no) => {
                    let flag = axrt::ax_truth(self.load(frame, *arg)) != 0;
                    frame.jump(if flag { *yes } else { *no });
                    continue;
                }
                End::Matches(kind, yes, no) => {
                    let flag = axrt::ax_matches(kind.as_ptr(), kind.len() as u64) != 0;
                    frame.jump(if flag { *yes } else { *no });
                    continue;
                }
                End::Return(arg) => self.load(frame, *arg),
                End::Open => fault("interpreter reached an unterminated block".into()),
            };
            let frame = stack.pop().unwrap();
            if self.addressed {
                axrt::ax_leave_addressed(frame.id);
            } else {
                axrt::ax_leave(frame.id);
            }
            let Some((target, catch)) = frame.caller else {
                return result;
            };
            let parent = stack.last_mut().unwrap();
            if axrt::ax_pending() == 0 {
                self.store(parent, target, result);
            } else {
                parent.jump(catch);
            }
        }
    }

    fn operation(self: &Arc<Self>, frame: &Frame, op: u32, args: [Arg; 3], text: &str) -> u64 {
        let [a, b, c] = args.map(|arg| self.load(frame, arg));
        match op {
            ADDRESS => {
                let Arg::Frame(slot) = args[0] else {
                    unreachable!("address operand must identify a slot");
                };
                execute(op, [a, self.location(frame, slot).1, c], text)
            }
            TSPAWN => {
                let program = Arc::clone(self);
                spawn_interpreted(b, move |argument| {
                    axrt::interpreter::ax_thread_result(program.execute(a as usize, Some(argument)))
                })
            }
            LAYOUT_SIZE | LAYOUT_ALIGN | LAYOUT_OFFSET => {
                let value = self.layout(a as TypeId).and_then(|layout| match op {
                    LAYOUT_SIZE => Some(layout.size),
                    LAYOUT_ALIGN => Some(layout.align),
                    _ => layout.offsets.get(b as usize).copied(),
                });
                match value {
                    Some(value) => axrt::ax_box_native(value, U64),
                    None => fault("native layout exceeds the supported size".into()),
                }
            }
            _ => execute(op, [a, b, c], text),
        }
    }

    fn layout(&self, id: TypeId) -> Option<Layout> {
        let (size, align, offsets) = match self.types.get(id) {
            Some(TypeEntry::Array { element, length }) => {
                let element = self.layout(*element)?;
                (element.size.checked_mul(*length)?, element.align, vec![])
            }
            Some(TypeEntry::Record { fields, .. }) => {
                let mut align = 1;
                let mut size = 0;
                let mut offsets = Vec::with_capacity(fields.len());
                for (_, field) in fields {
                    let field = self.layout(*field)?;
                    align = align.max(field.align);
                    size = align_up(size, field.align)?;
                    offsets.push(size);
                    size = size.checked_add(field.size)?;
                }
                (align_up(size, align)?, align, offsets)
            }
            None => {
                let (size, align) = match id {
                    BOOL | I8 | U8 => scalar_layout::<u8>(),
                    I16 | U16 => scalar_layout::<u16>(),
                    I32 | U32 | CHAR => scalar_layout::<u32>(),
                    I64 | U64 => scalar_layout::<u64>(),
                    I128 | U128 => scalar_layout::<u128>(),
                    R32 => scalar_layout::<f32>(),
                    R64 => scalar_layout::<f64>(),
                    NATIVE_POINTER => scalar_layout::<usize>(),
                    _ => return None,
                };
                (size, align, vec![])
            }
        };
        Some(Layout {
            size,
            align,
            offsets,
        })
    }
}

struct Layout {
    size: u64,
    align: u64,
    offsets: Vec<u64>,
}

fn scalar_layout<T>() -> (u64, u64) {
    (size_of::<T>() as u64, align_of::<T>() as u64)
}

fn align_up(size: u64, align: u64) -> Option<u64> {
    size.checked_add(align - 1).map(|size| size & !(align - 1))
}
