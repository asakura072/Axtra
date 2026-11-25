mod native;
mod optimize;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use crate::abi::*;

macro_rules! declare_runtime_symbols {
    ($($op:ident => $entry:ident,)*) => {
        fn runtime_symbol(op: u32) -> &'static str {
            match op {
                $($op => stringify!($entry),)*
                _ => unreachable!("unknown runtime opcode {op}"),
            }
        }
    };
}

runtime_entries!(declare_runtime_symbols);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Slot {
    pub index: usize,
    pub global: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Arg {
    Slot(Slot),
    Frame(Slot),
    Const(u64),
}

impl From<Slot> for Arg {
    fn from(slot: Slot) -> Self {
        Self::Slot(slot)
    }
}

impl From<u64> for Arg {
    fn from(value: u64) -> Self {
        Self::Const(value)
    }
}

pub type BlockId = usize;

/// Identifies a value type in the emitted module. Scalar codes keep their ABI
/// numbers; aggregates are interned above [`TYPE_AGGREGATE_BASE`].
pub type TypeId = u32;
/// A value that is represented by a runtime handle.
pub const TYPE_BOXED: TypeId = 0;
const TYPE_AGGREGATE_BASE: TypeId = 1 << 16;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeEntry {
    Array {
        element: TypeId,
        length: u64,
    },
    Record {
        name: String,
        fields: Vec<(String, TypeId)>,
    },
}

/// Interned aggregate layouts. The scalar entries are the ABI codes themselves,
/// so every scalar keeps its current identity in the IR.
#[derive(Clone, Default)]
pub struct TypeTable {
    entries: Vec<TypeEntry>,
    index: std::collections::HashMap<TypeEntry, TypeId>,
    records: std::collections::HashMap<String, TypeId>,
}

impl TypeTable {
    pub fn intern(&mut self, entry: TypeEntry) -> TypeId {
        if let Some(id) = self.index.get(&entry) {
            return *id;
        }
        let id = TYPE_AGGREGATE_BASE + self.entries.len() as TypeId;
        self.entries.push(entry.clone());
        self.index.insert(entry, id);
        id
    }

    pub fn get(&self, id: TypeId) -> Option<&TypeEntry> {
        id.checked_sub(TYPE_AGGREGATE_BASE)
            .and_then(|index| self.entries.get(index as usize))
    }

    /// The canonical type of a declared struct, keyed by name.
    pub fn record_id(&self, name: &str) -> Option<TypeId> {
        self.records.get(name).copied()
    }

    pub fn set_record_id(&mut self, name: String, id: TypeId) {
        self.records.insert(name, id);
    }

    /// Returns the field offsets and total size of an aggregate, or `None` for
    /// a boxed value. Layouts follow natural alignment with a maximum of 8.
    pub fn layout(&self, id: TypeId) -> Option<(Vec<u64>, u64)> {
        if id == TYPE_BOXED {
            return None;
        }
        match self.get(id) {
            Some(TypeEntry::Array { element, length }) => {
                let (_, size) = self.layout(*element)?;
                Some((vec![0], size * length))
            }
            Some(TypeEntry::Record { fields, .. }) => {
                let mut offsets = Vec::with_capacity(fields.len());
                let mut size = 0_u64;
                for (_, field) in fields {
                    let (_, field_size) = self.layout(*field)?;
                    let align = field_size.min(8).max(1);
                    size = size.div_ceil(align) * align;
                    offsets.push(size);
                    size += field_size;
                }
                let align = size.min(8).max(1);
                Some((offsets, size.div_ceil(align) * align))
            }
            None => Some((vec![], scalar_size(id))),
        }
    }
}

/// Byte size of a scalar ABI code.
pub fn scalar_size(code: u32) -> u64 {
    match code {
        BOOL => 1,
        CHAR | R32 => 4,
        R64 => 8,
        NATIVE_POINTER => 8,
        code if (I8..=I128).contains(&code) => 1_u64 << (code - I8),
        code if (U8..=U128).contains(&code) => 1_u64 << (code - U8),
        _ => 8,
    }
}

pub fn is_aggregate(id: TypeId) -> bool {
    id >= TYPE_AGGREGATE_BASE
}

pub enum Instr {
    Op {
        target: Slot,
        op: u32,
        ty: u32,
        args: [Arg; 3],
        text: String,
        catch: Option<BlockId>,
    },
    Call {
        target: Slot,
        fun: usize,
        args: Vec<Arg>,
        catch: BlockId,
    },
    Set(Slot, Arg),
    Collect,
}

impl Instr {
    fn target(&self) -> Option<Slot> {
        match self {
            Self::Op { target, .. } | Self::Call { target, .. } | Self::Set(target, _) => {
                Some(*target)
            }
            Self::Collect => None,
        }
    }

    fn operands(&self) -> &[Arg] {
        match self {
            Self::Op { args, .. } => args,
            Self::Call { args, .. } => args,
            Self::Set(_, arg) => std::slice::from_ref(arg),
            Self::Collect => &[],
        }
    }

    fn is_removable(&self) -> bool {
        match self {
            Self::Set(..) => true,
            Self::Op {
                op,
                args,
                text,
                catch: None,
                ..
            } => pure_operation(*op, args, text),
            _ => false,
        }
    }
}

pub fn pure_operation(op: u32, args: &[Arg; 3], text: &str) -> bool {
    let fixed_integer = |context: Arg| {
        matches!(context, Arg::Const(bits)
        if (I8..=U128).contains(&((bits & 255) as u32)))
    };
    match op {
        // The semantic pass has validated literal spelling, type and precision.
        LITERAL | TEXT_LITERAL | BOOL_LITERAL | CHAR_LITERAL | OBJECT | ENUM | FIXED_LITERAL
        | FIXED_ADD | FIXED_SUB | FIXED_MUL | FIXED_AND | FIXED_OR | FIXED_XOR | FIXED_NEG
        | FIXED_NOT | CAST_FIXED | CAST_FIXED_REAL | CAST_REAL | LOGIC | CHECK_NULL
        | COMPARE_SCALAR | COMPARE_FIXED | REAL_LITERAL | REAL_ADD | REAL_SUB | REAL_MUL
        | REAL_DIV | REAL_REM | REAL_POW | REAL_NEG | COMPARE_REAL | INTEGER_LITERAL
        | INTEGER_ADD | INTEGER_SUB | INTEGER_MUL | INTEGER_AND | INTEGER_OR | INTEGER_XOR
        | INTEGER_NEG | INTEGER_NOT | COMPARE_INTEGER => true,
        BINARY => {
            matches!(
                text,
                "==" | "!=" | "<" | "<=" | ">" | ">=" | "null==" | "null!=" | "and" | "or" | "xor"
            ) || fixed_integer(args[2]) && matches!(text, "+" | "-" | "*" | "&" | "|" | "^")
        }
        UNARY => text == "not" || fixed_integer(args[1]) && matches!(text, "+" | "-" | "~"),
        _ => false,
    }
}

pub enum End {
    Open,
    Jump(BlockId),
    Branch(Arg, BlockId, BlockId),
    Matches(String, BlockId, BlockId),
    Return(Arg),
}

pub struct Block {
    pub instructions: Vec<Instr>,
    pub end: End,
}

impl Default for Block {
    fn default() -> Self {
        Self {
            instructions: vec![],
            end: End::Open,
        }
    }
}

pub struct Function {
    pub id: usize,
    pub slots: usize,
    pub globals: usize,
    pub locals: usize,
    pub args: Vec<Slot>,
    pub arg_types: Vec<u32>,
    pub result_type: TypeId,
    pub blocks: Vec<Block>,
}

impl Function {
    pub fn new(id: usize) -> Self {
        Self {
            id,
            slots: 0,
            globals: 0,
            locals: 0,
            args: vec![],
            arg_types: vec![],
            result_type: TYPE_BOXED,
            blocks: vec![
                Block::default(),
                Block {
                    instructions: vec![],
                    end: End::Return(0.into()),
                },
            ],
        }
    }

    pub fn slot(&mut self, global: bool) -> Slot {
        // Globals keep low indices so a per-function local index can never
        // collide with one; locals start above the reserved range.
        const LOCAL_BASE: usize = 1 << 12;
        let index = if global {
            self.globals += 1;
            self.globals - 1
        } else {
            self.locals += 1;
            LOCAL_BASE + self.locals - 1
        };
        self.slots = self.slots.max(index + 1);
        Slot { index, global }
    }

    pub fn block(&mut self) -> BlockId {
        let id = self.blocks.len();
        self.blocks.push(Block::default());
        id
    }

    pub fn reaches(&self, destination: BlockId) -> bool {
        self.reaches_from(0, destination)
    }

    pub fn reaches_from(&self, start: BlockId, destination: BlockId) -> bool {
        let mut todo = vec![start];
        let mut visited = vec![false; self.blocks.len()];
        while let Some(id) = todo.pop() {
            if visited[id] {
                continue;
            }
            visited[id] = true;
            if id == destination {
                return true;
            }
            let block = &self.blocks[id];
            for instruction in &block.instructions {
                match instruction {
                    Instr::Op {
                        catch: Some(block), ..
                    }
                    | Instr::Call { catch: block, .. } => todo.push(*block),
                    _ => {}
                }
            }
            match block.end {
                End::Jump(x) => todo.push(x),
                End::Branch(_, x, y) | End::Matches(_, x, y) => todo.extend([x, y]),
                _ => {}
            }
        }
        false
    }
}

#[derive(Default)]
struct Writer {
    types: TypeTable,
    aggregate_types: HashMap<TypeId, String>,
    native_results: Vec<u32>,
    native_globals: BTreeMap<usize, u32>,
    used_memcpy: bool,
    native_slots: Vec<u32>,
    native_main: bool,
    native_parameters: Vec<Vec<u32>>,
    native_values: HashMap<Slot, String>,
    native_temps: Vec<bool>,
    used_native_box: bool,
    used_wide_box: bool,
    addressed: bool,
    cache_loads: bool,
    slot_values: HashMap<Slot, String>,
    lines: String,
    strings: BTreeMap<String, usize>,
    runtime_call_symbols: BTreeSet<&'static str>,
    value: usize,
    continuation: usize,
}

impl Writer {
    fn line(&mut self, text: impl std::fmt::Display) {
        writeln!(self.lines, "{text}").unwrap();
    }

    fn instruction(&mut self, instruction: impl std::fmt::Display) {
        writeln!(self.lines, "  {instruction}").unwrap();
    }

    fn result(&mut self, instruction: impl std::fmt::Display) -> String {
        let name = format!("%v{}", self.value);
        self.value += 1;
        self.instruction(format_args!("{name} = {instruction}"));
        name
    }

    fn string(&mut self, text: &str) -> String {
        if text.is_empty() {
            return "ptr null, i64 0".into();
        }
        let size = self.strings.len();
        let index = *self.strings.entry(text.into()).or_insert(size);
        format!("ptr @s{index}, i64 {}", text.len())
    }

    fn wide_string(&self, text: &str) -> String {
        if text.is_empty() {
            return "ptr null, i64 0".into();
        }
        let index = self.strings[text];
        format!("ptr @w{index}, i64 {}", text.encode_utf16().count())
    }

    fn frame(slot: Slot) -> &'static str {
        if slot.global { "0" } else { "%frame" }
    }

    /// LLVM spelling of a value type. Scalars keep their integer/float forms;
    /// aggregates become literal struct/array types from the module table.
    fn type_of(&mut self, id: TypeId) -> String {
        if !is_aggregate(id) {
            return native::llvm_type(id);
        }
        if let Some(text) = self.aggregate_types.get(&id) {
            return text.clone();
        }
        let entry = self.types.get(id).cloned();
        let text = match entry {
            Some(TypeEntry::Record { fields, .. }) => {
                let mut parts = Vec::with_capacity(fields.len());
                for (_, field) in fields {
                    parts.push(self.type_of(field));
                }
                format!("{{ {} }}", parts.join(", "))
            }
            Some(TypeEntry::Array { element, length }) => {
                let element = self.type_of(element);
                format!("[{length} x {element}]")
            }
            None => "i64".into(),
        };
        self.aggregate_types.insert(id, text.clone());
        text
    }

    fn load(&mut self, arg: Arg) -> String {
        let symbol = if self.addressed {
            "ax_get_addressed"
        } else {
            "ax_get"
        };
        match arg {
            Arg::Const(n) => n.to_string(),
            Arg::Frame(slot) => Self::frame(slot).into(),
            Arg::Slot(s) => {
                if self.native_kind(arg) != 0 {
                    return self.box_native(arg);
                }
                if let Some(value) = self.slot_values.get(&s) {
                    return value.clone();
                }
                let value = self.result(format_args!(
                    "call i64 @{symbol}(i64 {}, i64 {})",
                    Self::frame(s),
                    s.index
                ));
                if self.cache_loads {
                    self.slot_values.insert(s, value.clone());
                }
                value
            }
        }
    }

    fn store(&mut self, slot: Slot, value: &str) {
        let symbol = if self.addressed {
            "ax_set_addressed"
        } else {
            "ax_set"
        };
        self.instruction(format_args!(
            "call void @{symbol}(i64 {}, i64 {}, i64 {value})",
            Self::frame(slot),
            slot.index
        ));
        if self.cache_loads {
            self.slot_values.insert(slot, value.to_owned());
        }
    }

    fn check(&mut self, catch: BlockId) {
        let raw = self.result("call i32 @ax_pending()");
        let flag = self.result(format_args!("icmp ne i32 {raw}, 0"));
        self.branch_on_error(&flag, format_args!("b{catch}"));
    }

    fn branch_on_error(&mut self, flag: &str, catch: impl std::fmt::Display) {
        let next = self.continuation;
        self.continuation += 1;
        self.instruction(format_args!(
            "br i1 {flag}, label %{catch}, label %next{next}"
        ));
        self.line(format_args!("next{next}:"));
    }

    fn function(
        &mut self,
        function: &Function,
        live_blocks: &[bool],
        runtime: RuntimeKind,
        reads: Option<&[Vec<bool>]>,
        slots: &[u32],
    ) {
        let needs_runtime = runtime == RuntimeKind::Full;
        let used = |slot| reads.is_none_or(|reads| optimize::is_read(reads, function.id, slot));
        self.value = 0;
        self.continuation = 0;
        self.slot_values.clear();
        self.native_values.clear();
        self.native_main = function.id == 0;
        self.native_slots = slots.to_vec();
        let native_temps = native::local_temps(function, live_blocks, slots, &self.types);
        self.native_temps = native_temps;
        let args = (0..function.args.len())
            .map(|i| {
                let ty = self.native_parameters[function.id][i];
                let llvm = if ty == 0 {
                    "i64".into()
                } else {
                    self.type_of(ty)
                };
                format!("{llvm} %a{i}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        let result_ty = if self.native_results[function.id] == 0 {
            "i64".to_string()
        } else {
            self.type_of(self.native_results[function.id])
        };
        self.line(format_args!(
            "define internal {result_ty} @ax_f{}({args}) {{",
            function.id
        ));
        self.line("entry:");
        let globals: BTreeSet<usize> = function
            .blocks
            .iter()
            .flat_map(|block| &block.instructions)
            .flat_map(|instruction| instruction.operands())
            .filter_map(|arg| match arg {
                Arg::Slot(slot) if slot.global => Some(slot.index),
                _ => None,
            })
            .collect();
        for (index, &kind) in slots.iter().enumerate() {
            if kind != 0 && !self.native_temps[index] && !globals.contains(&index) {
                // Memory-backed aggregates are far too large for the machine
                // stack, so they get their storage from the runtime heap.
                if crate::ir::native::is_memory(&self.types, kind) {
                    let size = self.types.layout(kind).map_or(0, |(_, size)| size);
                    self.instruction(format_args!(
                        "%n{index} = call ptr @ax_alloc_zeroed(i64 {size})"
                    ));
                } else {
                    let ty = self.type_of(kind);
                    self.instruction(format_args!("%n{index} = alloca {ty}"));
                }
            }
        }
        if needs_runtime {
            let slots = reads.map_or(function.slots, |reads| {
                reads[function.id]
                    .iter()
                    .rposition(|read| *read)
                    .map_or(0, |last| last + 1)
            });
            self.instruction(format_args!("%frame = call i64 @ax_enter(i64 {})", slots));
            for (i, slot) in function.args.iter().enumerate() {
                if used(*slot) {
                    if self.native_kind((*slot).into()) != 0 {
                        self.store_native(*slot, &format!("%a{i}"));
                    } else {
                        self.store(*slot, &format!("%a{i}"));
                    }
                }
            }
        }
        self.instruction("br label %b0");
        for (id, block) in function.blocks.iter().enumerate() {
            if !live_blocks[id] {
                continue;
            }
            self.slot_values.clear();
            self.native_values.clear();
            self.line(format_args!("b{id}:"));
            for instr in &block.instructions {
                match instr {
                    Instr::Op {
                        target,
                        op,
                        args,
                        ty,
                        text,
                        catch,
                        ..
                    } if self.native_kind((*target).into()) != 0
                        || matches!(*op, crate::abi::PLACE_INDEX..=crate::abi::PLACE_STORE) => {
                        if let Some(value) = self.native_op(*op, *target, *args, *ty, text, *catch) {
                            self.store_native(*target, &value);
                        }
                    }
                    Instr::Op {
                        op: PRINT_LITERAL,
                        text,
                        ..
                    } if runtime.has_literal_output() => {
                        let bytes = self.string(text);
                        let status = if runtime == RuntimeKind::WindowsOutput {
                            let units = self.wide_string(text);
                            self.result(format_args!(
                                "call i32 @ax_windows_stdout({bytes}, {units})"
                            ))
                        } else {
                            self.result(format_args!("call i32 @ax_linux_stdout({bytes})"))
                        };
                        let failed = self.result(format_args!("icmp ne i32 {status}, 0"));
                        self.branch_on_error(&failed, "output_failed");
                    }
                    Instr::Op {
                        op,
                        target,
                        args,
                        ty,
                        text,
                        catch,
                    } => {

                        let [a, b, c] = args.map(|arg| self.load(arg));
                        let text = self.string(text);
                        let symbol = runtime_symbol(*op);
                        self.runtime_call_symbols.insert(symbol);
                        let result = self.result(format_args!(
                            "call i64 @{symbol}(i64 {a}, i64 {b}, i64 {c}, {text})"
                        ));
                        if let Some(catch) = catch {
                            self.check(*catch);
                        }
                        if used(*target) {
                            self.store(*target, &result);
                        }
                    }
                    Instr::Call {
                        fun,
                        target,
                        args,
                        catch,
                    } => {
                        let args = args
                            .iter()
                            .enumerate()
                            .map(|(i, arg)| {
                                let ty = self.native_parameters[*fun][i];
                                if ty == 0 {
                                    format!("i64 {}", self.load(*arg))
                                } else {
                                    format!("{} {}", self.type_of(ty), self.load_native(*arg))
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        let native = self.native_results[*fun];
                        let result_ty = if native == 0 {
                            "i64".into()
                        } else {
                            self.type_of(native)
                        };
                        let value =
                            self.result(format_args!("call {result_ty} @ax_f{fun}({args})"));
                        // Calls may write global slots. The caller's local roots stay live.
                        if self.cache_loads {
                            self.slot_values.retain(|slot, _| !slot.global);
                        }
                        if needs_runtime {
                            self.check(*catch);
                            if used(*target) {
                                if native == 0 {
                                    self.store(*target, &value);
                                } else {
                                    let value = value.clone();
                                    self.store_native(*target, &value);
                                }
                            }
                        } else if runtime.has_literal_output() {
                            let failed = self.result(format_args!("icmp ne i64 {value}, 0"));
                            self.branch_on_error(&failed, "output_failed");
                        }
                    }
                    Instr::Set(slot, arg) => {
                        if self.native_kind((*slot).into()) != 0 {
                            let value = self.load_native(*arg);
                            self.store_native(*slot, &value);
                        } else {
                            let value = self.load(*arg);
                            self.store(*slot, &value);
                        }
                    }
                    Instr::Collect => {
                        self.instruction("call void @ax_collect()");
                    }
                }
            }
            match &block.end {
                End::Open => self.instruction("unreachable"),
                End::Jump(target) => self.instruction(format_args!("br label %b{target}")),
                End::Branch(arg, yes, no) => {
                    let flag = if self.native_kind(*arg) == BOOL {
                        self.load_native(*arg)
                    } else {
                        let value = self.load(*arg);
                        let result = self.result(format_args!("call i32 @ax_truth(i64 {value})"));
                        self.result(format_args!("icmp ne i32 {result}, 0"))
                    };
                    self.instruction(format_args!("br i1 {flag}, label %b{yes}, label %b{no}"));
                }
                End::Matches(kind, yes, no) => {
                    let text = self.string(kind);
                    let result = self.result(format_args!("call i32 @ax_matches({text})"));
                    let flag = self.result(format_args!("icmp ne i32 {result}, 0"));
                    self.instruction(format_args!("br i1 {flag}, label %b{yes}, label %b{no}"));
                }
                End::Return(arg) => {
                    let native = self.native_results[function.id];
                    let result = match (native, arg) {
                        // A literal result is materialised in the native type.
                        (native, Arg::Const(value)) if native != 0 => format!("{value}"),
                        (0, arg) => self.load(*arg),
                        (_, arg) => self.load_native(*arg),
                    };
                    if needs_runtime {
                        let symbol = if self.addressed {
                            "ax_leave_addressed"
                        } else {
                            "ax_leave"
                        };
                        self.instruction(format_args!("call void @{symbol}(i64 %frame)"));
                    }
                    let result_ty = if native == 0 {
                        "i64".to_string()
                    } else {
                        self.type_of(native)
                    };
                    self.instruction(format_args!("ret {result_ty} {result}"));
                }
            }
        }
        if runtime.has_literal_output() {
            self.line("output_failed:");
            self.instruction("ret i64 1");
        }
        self.line("}");
        self.line("");
    }
}

pub struct Module {
    pub text: String,
    pub runtime: RuntimeKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum RuntimeKind {
    None,
    WindowsOutput,
    LinuxOutput,
    Full,
}

impl RuntimeKind {
    fn has_literal_output(self) -> bool {
        matches!(self, Self::WindowsOutput | Self::LinuxOutput)
    }
}

fn reachable(functions: &[Function], literal_output: RuntimeKind) -> (Vec<Vec<bool>>, RuntimeKind) {
    let mut live: Vec<_> = functions
        .iter()
        .map(|f| vec![false; f.blocks.len()])
        .collect();
    let mut runtime = RuntimeKind::None;
    let mut pending = vec![(0, 0)];
    while let Some((fun, id)) = pending.pop() {
        if std::mem::replace(&mut live[fun][id], true) {
            continue;
        }
        let function = &functions[fun];
        let block = &function.blocks[id];
        if !function.args.is_empty() {
            runtime = RuntimeKind::Full;
        }
        for instruction in &block.instructions {
            match instruction {
                Instr::Op { op, catch, .. } => {
                    let needed = if *op == PRINT_LITERAL && *catch == Some(1) {
                        literal_output
                    } else {
                        RuntimeKind::Full
                    };
                    runtime = runtime.max(needed);
                    if let Some(catch) = catch {
                        pending.push((fun, *catch));
                    }
                }
                Instr::Call {
                    fun: callee, catch, ..
                } => {
                    if *catch != 1 {
                        runtime = RuntimeKind::Full;
                    }
                    pending.extend([(*callee, 0), (fun, *catch)]);
                }
                Instr::Set(..) => runtime = RuntimeKind::Full,
                Instr::Collect => runtime = RuntimeKind::Full,
            }
        }
        match block.end {
            End::Jump(next) => pending.push((fun, next)),
            End::Branch(_, yes, no) | End::Matches(_, yes, no) => {
                runtime = RuntimeKind::Full;
                pending.extend([(fun, yes), (fun, no)]);
            }
            End::Return(Arg::Slot(_) | Arg::Frame(_)) => runtime = RuntimeKind::Full,
            End::Open | End::Return(Arg::Const(_)) => {}
        }
    }
    (live, runtime)
}

pub fn emit(
    functions: &mut [Function],
    types: &TypeTable,
    literal_output: RuntimeKind,
    optimize: bool,
) -> Module {
    let reads = optimize.then(|| {
        optimize::fold_branches(functions);
        optimize::remove_unused(functions)
    });
    let (live_blocks, runtime) = reachable(functions, literal_output);
    let mut writer = Writer {
        types: types.clone(),
        addressed: functions.iter().zip(&live_blocks).any(|(f, live)| {
            f.blocks.iter().zip(live).any(|(b, &live)| {
                live && b
                    .instructions
                    .iter()
                    .any(|i| matches!(i, Instr::Op { op: ADDRESS, .. }))
            })
        }),
        ..Writer::default()
    };
    writer.cache_loads = reads.is_some() && !writer.addressed;
    let (plans, results) = native::plan_program(functions, &live_blocks, &types);
    writer.native_results = results;
    // A global's representation is decided where it is defined (main); every
    // other function reads that kind back through this table.
    let mut global_slots = BTreeSet::new();
    for function in functions.iter() {
        for block in &function.blocks {
            for instruction in &block.instructions {
                for arg in instruction.operands() {
                    if let Arg::Slot(slot) = arg
                        && slot.global
                    {
                        global_slots.insert(slot.index);
                    }
                }
            }
        }
    }
    for index in global_slots {
        if let Some(&kind) = plans[0].get(index)
            && kind != 0
        {
            writer.native_globals.insert(index, kind);
        }
    }
    writer.native_parameters = functions
        .iter()
        .zip(&plans)
        .map(|(f, plan)| {
            f.args
                .iter()
                .map(|slot| plan.get(slot.index).copied().unwrap_or(0))
                .collect()
        })
        .collect();
    for ((fun, live), slots) in functions.iter().zip(&live_blocks).zip(&plans) {
        if live[0] {
            writer.function(fun, live, runtime, reads.as_deref(), slots);
        }
    }
    let mut output = String::from("; Axtra LLVM module\n");
    for (index, kind) in writer.native_globals.clone() {
        let ty = writer.type_of(kind);
        writeln!(output, "@g{index} = internal global {ty} zeroinitializer").unwrap();
    }
    if runtime == RuntimeKind::Full {
        output.push_str(
            "declare i64 @ax_enter(i64)\n\
         declare void @ax_leave(i64)\n\
         declare i64 @ax_get(i64, i64)\n\
         declare void @ax_set_addressed(i64, i64, i64)\n\
         declare i64 @ax_get_addressed(i64, i64)\n\
         declare void @ax_leave_addressed(i64)\n\
         declare void @ax_set(i64, i64, i64)\n\
         declare void @ax_collect()\n\
         declare i32 @ax_truth(i64)\n\
         declare i32 @ax_pending()\n\
         declare i32 @ax_matches(ptr, i64)\n\
         declare i32 @ax_finish()\n\
         declare ptr @ax_alloc_zeroed(i64)\n\n",
        );
    } else if runtime == RuntimeKind::WindowsOutput {
        output.push_str("declare i32 @ax_windows_stdout(ptr, i64, ptr, i64)\n");
    } else if runtime == RuntimeKind::LinuxOutput {
        output.push_str(include_str!("linux_stdout.ll"));
    }
    for symbol in writer.runtime_call_symbols {
        writeln!(output, "declare i64 @{symbol}(i64, i64, i64, ptr, i64)").unwrap();
    }
    if writer.used_native_box {
        output.push_str("declare i64 @ax_box_native(i64, i32)\n");
    }
    if writer.used_wide_box {
        output.push_str("declare i64 @ax_box_wide(i64, i64, i32)\n");
    }
    if writer.used_memcpy {
        output.push_str("declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)\n");
    }
    for (s, id) in writer.strings {
        let encoded = s
            .as_bytes()
            .iter()
            .map(|b| format!("\\{b:02X}"))
            .collect::<String>();
        writeln!(
            output,
            "@s{id} = private unnamed_addr constant [{} x i8] c\"{encoded}\"",
            s.len()
        )
        .unwrap();
        if runtime == RuntimeKind::WindowsOutput {
            let values: Vec<_> = s.encode_utf16().map(|unit| format!("i16 {unit}")).collect();
            writeln!(
                output,
                "@w{id} = private unnamed_addr constant [{} x i16] [{}], align 2",
                values.len(),
                values.join(", ")
            )
            .unwrap();
        }
    }
    output.push('\n');
    output.push_str(&writer.lines);
    output.push_str("define i32 @main() {\n");
    match runtime {
        RuntimeKind::None => output.push_str("  call i64 @ax_f0()\n  ret i32 0\n"),
        RuntimeKind::WindowsOutput | RuntimeKind::LinuxOutput => output.push_str(
            "  %raw = call i64 @ax_f0()\n  %status = trunc i64 %raw to i32\n  ret i32 %status\n",
        ),
        RuntimeKind::Full => output.push_str(
            "  call i64 @ax_f0()\n  %status = call i32 @ax_finish()\n  ret i32 %status\n",
        ),
    }
    output.push_str("}\n");
    Module {
        text: output,
        runtime,
    }
}

#[cfg(test)]
mod tests {
    use super::{RuntimeKind, TypeEntry, TypeTable, emit, is_aggregate};
    use crate::abi::{I32, I64};
    use crate::{parser, sema};

    #[test]
    fn type_table_interns_records_and_layouts() {
        let mut types = TypeTable::default();
        let record = TypeEntry::Record {
            name: "Pair".into(),
            fields: vec![("steps".into(), I32), ("peak".into(), I64)],
        };
        let first = types.intern(record.clone());
        let second = types.intern(record);
        assert_eq!(first, second);
        assert!(is_aggregate(first));
        assert_eq!(types.layout(first), Some((vec![0, 8], 16)));
    }

    fn generated(source: &str) -> String {
        let ast = parser::parse(source).unwrap();
        let (mut functions, types, _) = sema::compile(&ast, usize::BITS).unwrap();
        emit(&mut functions, &types, RuntimeKind::Full, true).text
    }

    #[test]
    fn integer_program_does_not_depend_on_generic_numeric_operations() {
        let ir = generated("var int n = 21\nif n > 0\n    println(\"{n * 2}\")\nend if");
        assert!(ir.contains("mul i32"));
        assert!(ir.contains("icmp sgt i32"));
        for symbol in ["ax_box_native", "ax_format_fixed"] {
            assert!(ir.contains(&format!("@{symbol}(")), "missing {symbol}");
        }
        for symbol in [
            "ax_literal",
            "ax_fixed_mul",
            "ax_binary",
            "ax_fixed_div",
            "ax_format",
            "ax_std_math",
        ] {
            assert!(!ir.contains(&format!("@{symbol}(")), "unused {symbol}");
        }
    }

    #[test]
    fn importing_library_items_does_not_link_the_rest_of_the_module() {
        let ir = generated(
            "use std..math..{sin, cos}\nuse std..fio\nprintln(\"{sin(1.0)} {fio..exists(\"example\")}\")",
        );
        assert!(ir.contains("@ax_math_sin("));
        assert!(ir.contains("@ax_fio_exists("));
        assert!(ir.contains("@ax_box_native("));
        assert!(ir.contains("@ax_format_real("));
        for symbol in ["ax_math_cos", "ax_fio_write_text", "ax_fio_read_text"] {
            assert!(!ir.contains(&format!("@{symbol}(")), "unused {symbol}");
        }
    }

    #[test]
    fn fixed_array_uses_fixed_indexing_and_formatting() {
        let ir = generated("var int values[] = (1, 2)\nvalues[3] = 8\nprintln(\"{values:?}\")");
        assert!(ir.contains("@ax_array_set_fixed("));
        assert!(ir.contains("@ax_format_fixed_array("));
        assert!(!ir.contains("@ax_array_set("));
        assert!(!ir.contains("@ax_format("));
    }

    #[test]
    fn collection_is_only_emitted_for_an_explicit_call() {
        let source = "var int n = 0\nwhile n < 3\n    n += 1\nend while\nprintln(\"{n}\")";
        assert!(!generated(source).contains("call void @ax_collect("));
        assert_eq!(
            generated(&format!("{source}\ncollect()"))
                .matches("call void @ax_collect(")
                .count(),
            1
        );
    }
}
