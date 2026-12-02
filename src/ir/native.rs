use super::*;

use crate::literal;

fn native_fixed(ty: u32) -> bool {
    fixed_integer(ty)
}

fn native_scalar(ty: u32) -> bool {
    native_fixed(ty) || native_real(ty) || ty == BOOL || ty == NATIVE_POINTER
}

fn width(ty: u32) -> u32 {
    if ty == BOOL {
        1
    } else if (I8..=I128).contains(&ty) {
        8 << (ty - I8)
    } else if (U8..=U128).contains(&ty) {
        8 << (ty - U8)
    } else if ty == NATIVE_POINTER {
        64
    } else {
        // Aggregates never take part in scalar arithmetic; falling back to the
        // machine word keeps a stray type id from corrupting the IR.
        64
    }
}

pub(super) fn llvm_type(ty: u32) -> String {
    if ty == NATIVE_POINTER {
        "ptr".into()
    } else if native_real(ty) {
        "double".into()
    } else {
        format!("i{}", width(ty))
    }
}

/// The value kind produced by an op. Address operations yield a native pointer
/// even though their declared type is the pointee type.
fn result_kind(op: u32, ty: u32) -> u32 {
    match op {
        PLACE_INDEX | PLACE_FIELD => NATIVE_POINTER,
        _ => ty,
    }
}

macro_rules! math_symbol {
    (llvm($name:literal, $arity:literal)) => { (concat!("llvm.", $name, ".f64"), $arity) };
    (rust($symbol:ident, $function:ident, $arity:literal)) => { (stringify!($symbol), $arity) };
}

macro_rules! declare_native_math {
    ($($op:ident => $kind:ident($($args:tt)*),)*) => {
        fn native_math(op: u32) -> Option<(&'static str, usize)> {
            match op {
                $($op => Some(math_symbol!($kind($($args)*))),)*
                _ => None,
            }
        }
    };
}

native_math_entries!(declare_native_math);

// The number of leading operands that must already have a non-null native representation.
fn native_inputs(op: u32, ty: u32, args: [Arg; 3], text: &str) -> Option<usize> {
    if is_aggregate(ty) {
        return Some(match op {
            OBJECT => 0,
            EMPTY => 0,
            FIELD_SET => 2,
            SET_FIXED => 3,
            COPY => 1,
            PLACE_INDEX | PLACE_FIELD | PLACE_LOAD => 1,
            PLACE_STORE => 2,
            _ => return None,
        });
    }
    if !native_scalar(ty) {
        return None;
    }
    Some(match op {
        LAYOUT_SIZE | LAYOUT_ALIGN | LAYOUT_OFFSET => 0,
        FIXED_LITERAL | BOOL_LITERAL => 0,
        REAL_LITERAL if matches!(args[1], Arg::Const(_)) => 0,
        FIXED_NEG | FIXED_NOT | REAL_NEG | CAST_FIXED | CAST_FIXED_REAL | CAST_REAL => 1,
        LOGIC if text == "not" => 1,
        FIELD | INDEX_FIXED | LEN | PLACE_INDEX | PLACE_FIELD | PLACE_LOAD => 1,
        PLACE_STORE => 2,
        FIXED_POW if !matches!(args[2], Arg::Const(mode) if mode & WRAP != 0) => return None,
        FIXED_ADD..=FIXED_POW | REAL_ADD..=REAL_POW | COMPARE_FIXED | COMPARE_REAL | LOGIC => 2,
        _ => return native_math(op).map(|(_, arity)| arity),
    })
}

fn is_record(types: &TypeTable, id: TypeId) -> bool {
    matches!(types.get(id), Some(TypeEntry::Record { .. }))
}

/// A value that lives in memory instead of in registers: arrays, and records
/// that contain one.
pub(super) fn is_memory(types: &TypeTable, id: TypeId) -> bool {
    match types.get(id) {
        Some(TypeEntry::Array { .. }) => true,
        Some(TypeEntry::Record { fields, .. }) => {
            fields.iter().any(|(_, field)| is_memory(types, *field))
        }
        _ => false,
    }
}

pub(super) fn array_kind(types: &TypeTable, id: TypeId) -> Option<(TypeId, u64)> {
    match types.get(id) {
        Some(TypeEntry::Array { element, length }) => Some((*element, *length)),
        _ => None,
    }
}

fn field_index(types: &TypeTable, id: TypeId, name: &str) -> Option<usize> {
    match types.get(id) {
        Some(TypeEntry::Record { fields, .. }) => {
            fields.iter().position(|(field, _)| field == name)
        }
        _ => None,
    }
}

/// A slot stays native only when every reaching definition preserves its representation.
/// Unknown definitions are inferred from copies, then any slot depending on boxed inputs is removed.
fn plan(
    function: &Function,
    live: &[bool],
    parameters: &[u32],
    all_parameters: &[Vec<u32>],
    results: &[u32],
    types: &TypeTable,
    globals: &BTreeMap<usize, u32>,
) -> Vec<u32> {
    let addressed: std::collections::HashSet<_> = function
        .blocks
        .iter()
        .zip(live)
        .filter(|(_, live)| **live)
        .flat_map(|(block, _)| &block.instructions)
        .filter_map(|instruction| match instruction {
            Instr::Op {
                op: ADDRESS,
                args: [Arg::Frame(slot), ..],
                ..
            } => Some(*slot),
            _ => None,
        })
        .collect();
    let eligible = |slot: Slot| !addressed.contains(&slot);
    let instructions: Vec<_> = function
        .blocks
        .iter()
        .zip(live)
        .filter(|(_, live)| **live)
        .flat_map(|(block, _)| &block.instructions)
        .filter(|instruction| instruction.target().is_some_and(eligible))
        .collect();
    let mut kinds = vec![None; function.slots];
    // Global slots are initialized in main, so their representation is seeded
    // from the kinds main settled on.
    for block in &function.blocks {
        for instruction in &block.instructions {
            for arg in instruction.operands() {
                if let Arg::Slot(slot) = arg
                    && slot.global
                    && let Some(&kind) = globals.get(&slot.index)
                {
                    kinds[slot.index] = Some(kind);
                }
            }
        }
    }
    for (slot, &kind) in function.args.iter().zip(parameters) {
        kinds[slot.index] = Some(kind);
    }
    let kind = |arg, table: &[Option<u32>]| match arg {
        Arg::Slot(slot) if eligible(slot) => table[slot.index],
        _ => Some(0),
    };
    loop {
        let mut changed = false;
        for instruction in &instructions {
            let ty = match instruction {
                Instr::Op {
                    op, ty, args, text, ..
                } => Some(
                    native_inputs(*op, *ty, *args, text).map_or(0, |_| result_kind(*op, *ty)),
                ),
                Instr::Call { fun, .. } => Some(results[*fun]),
                Instr::Set(_, src) => kind(*src, &kinds),
            };
            let Some(ty) = ty else { continue };
            let state = &mut kinds[instruction.target().unwrap().index];
            let merged = Some(state.map_or(ty, |old| if old == ty { ty } else { 0 }));
            changed |= *state != merged;
            *state = merged;
        }
        if !changed {
            break;
        }
    }
    loop {
        let mut changed = false;
        for instruction in &instructions {
            let target = instruction.target().unwrap().index;
            let Some(ty @ 1..) = kinds[target] else {
                continue;
            };
            let valid = match instruction {
                // Place operations are generated by the compiler for values it
                // already proved native, so their targets are never downgraded.
                Instr::Op { op, .. } if is_place(*op) => true,
                Instr::Op { op, args, text, .. } => native_inputs(*op, ty, *args, text)
                    .is_some_and(|len| {
                        args[..len]
                            .iter()
                            .all(|&arg| matches!(kind(arg, &kinds), Some(1..)))
                    }),
                Instr::Set(_, arg) => kind(*arg, &kinds) == Some(ty),
                Instr::Call { fun, args, .. } => {
                    ty == results[*fun]
                        && args.iter().enumerate().all(|(i, arg)| {
                            kind(*arg, &kinds)
                                == Some(all_parameters[*fun].get(i).copied().unwrap_or(0))
                        })
                }
            };
            if !valid {
                kinds[target] = Some(0);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // Arrays live in memory, so a slot may stay native only when every use is an
    // array operation; any other use needs a handle and boxes the slot.
    loop {
        let mut changed = false;
        for (block, live_block) in function.blocks.iter().zip(live) {
            if !*live_block {
                continue;
            }
            for instruction in &block.instructions {
                let checked: &[Arg] = match instruction {
                    Instr::Op { op, .. } if array_use(*op) => &[],
                    Instr::Set(..) => &[],
                    _ => instruction.operands(),
                };
                for arg in checked {
                    let Arg::Slot(slot) = *arg else { continue };
                    if !eligible(slot) {
                        continue;
                    }
                    let kind = kinds[slot.index].unwrap_or(0);
                    if kind != 0 && array_kind(types, kind).is_some() {
                        kinds[slot.index] = Some(0);
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }

    // A value that flows into a boxed slot must be boxed as well, so boxing
    // propagates backwards through the definition chain.
    loop {
        let mut changed = false;
        for (block, live_block) in function.blocks.iter().zip(live) {
            if !*live_block {
                continue;
            }
            for instruction in &block.instructions {
                let mut boxed = Vec::new();
                if let Instr::Call { fun, args, .. } = instruction {
                    for (arg, kind) in args.iter().zip(&all_parameters[*fun]) {
                        if *kind == 0 {
                            boxed.push(*arg);
                        }
                    }
                }
                if instruction
                    .target()
                    .is_none_or(|target| kinds[target.index].unwrap_or(0) == 0)
                {
                    boxed.extend_from_slice(instruction.operands());
                }
                for arg in boxed {
                    if let Arg::Slot(slot) = arg
                        && eligible(slot)
                        && is_memory(types, kinds[slot.index].unwrap_or(0))
                    {
                        kinds[slot.index] = Some(0);
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    // Address values always use the pointer representation.
    for block in &function.blocks {
        for instruction in &block.instructions {
            if let Instr::Op { target, op, .. } = instruction
                && is_place(*op)
                && *op != PLACE_STORE
            {
                kinds[target.index] = Some(NATIVE_POINTER);
            }
        }
    }
    kinds.into_iter().map(|ty| ty.unwrap_or(0)).collect()
}

fn is_place(op: u32) -> bool {
    matches!(op, PLACE_INDEX | PLACE_FIELD | PLACE_LOAD | PLACE_STORE)
}

fn array_use(op: u32) -> bool {
    matches!(
        op,
        EMPTY
            | SET_FIXED
            | COPY
            | INDEX_FIXED
            | LEN
            | PLACE_INDEX
            | PLACE_FIELD
            | PLACE_LOAD
            | PLACE_STORE
    )
}

pub(super) fn plan_program(
    functions: &[Function],
    live: &[Vec<bool>],
    types: &TypeTable,
) -> (Vec<Vec<u32>>, Vec<u32>) {
    let by_value = |ty: u32| native_scalar(ty) || is_record(types, ty);
    let mut parameters: Vec<Vec<u32>> = functions
        .iter()
        .map(|f| f.arg_types.iter().map(|&ty| if by_value(ty) { ty } else { 0 }).collect())
        .collect();
    let mut globals: BTreeMap<usize, u32> = BTreeMap::new();
    let mut results: Vec<u32> = functions
        .iter()
        .map(|f| if by_value(f.result_type) { f.result_type } else { 0 })
        .collect();
    loop {
        let plans: Vec<_> = functions
            .iter()
            .zip(live)
            .zip(&parameters)
            .map(|((fun, live), kinds)| {
                plan(fun, live, kinds, &parameters, &results, types, &globals)
            })
            .collect();
        let known = globals.len();
        for (index, &kind) in plans[0].iter().enumerate() {
            if kind != 0 {
                globals.entry(index).or_insert(kind);
            }
        }
        // Newly discovered global representations must be fed back into the
        // other functions before their plans can be trusted.
        let mut changed = globals.len() != known;
        for (function, blocks) in functions.iter().zip(live) {
            if results[function.id] == 0 || function.foreign.is_some() {
                continue;
            }
            let native = results[function.id];
            let supplied = function
                .blocks
                .iter()
                .zip(blocks)
                .filter(|(_, live)| **live)
                .all(|(block, _)| match block.end {
                    // A literal return keeps the native result: the emitter
                    // writes the constant in the result's integer type.
                    End::Return(Arg::Const(_))
                        if fixed_integer(native) || matches!(native, BOOL | CHAR) =>
                    {
                        true
                    }
                    End::Return(Arg::Slot(slot)) if !slot.global => {
                        plans[function.id][slot.index] == native
                    }
                    End::Return(_) => false,
                    _ => true,
                });
            if !supplied {
                results[function.id] = 0;
                changed = true;
            }
        }
        for (caller, live) in functions.iter().zip(live) {
            for (block, &live) in caller.blocks.iter().zip(live) {
                if !live {
                    continue;
                }
                for instruction in &block.instructions {
                    let Instr::Call { fun, args, .. } = instruction else {
                        continue;
                    };
                    for (i, (&arg, slot)) in args.iter().zip(&functions[*fun].args).enumerate() {
                        let needed = plans[*fun][slot.index];
                        if needed == 0 {
                            continue;
                        }
                        let available = match arg {
                            Arg::Slot(slot) if !slot.global || caller.id == 0 => {
                                plans[caller.id][slot.index]
                            }
                            _ => 0,
                        };
                        if available != needed {
                            parameters[*fun][i] = 0;
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            return (plans, results);
        }
    }
}

/// A native slot only needs stack storage if its value crosses a basic block.
pub(super) fn local_temps(
    function: &Function,
    live: &[bool],
    kinds: &[u32],
    types: &TypeTable,
) -> Vec<bool> {
    let mut definition = vec![None; function.slots];
    let mut stack = vec![false; function.slots];
    for slot in &function.args {
        stack[slot.index] = true;
    }
    let local = |slot: Slot| !slot.global || function.id == 0;
    for (block_id, (block, &live)) in function.blocks.iter().zip(live).enumerate() {
        if !live {
            continue;
        }
        for instruction in &block.instructions {
            for arg in instruction.operands() {
                if let Arg::Slot(slot) = *arg
                    && local(slot)
                {
                    stack[slot.index] |= definition[slot.index] != Some(block_id);
                }
            }
            if let Some(slot) = instruction.target().filter(|&slot| local(slot)) {
                let home = definition[slot.index].get_or_insert(block_id);
                stack[slot.index] |= *home != block_id;
            }
        }
        if let End::Branch(Arg::Slot(slot), ..) | End::Return(Arg::Slot(slot)) = block.end
            && local(slot)
        {
            stack[slot.index] |= definition[slot.index] != Some(block_id);
        }
    }
    kinds
        .iter()
        .zip(stack)
        .map(|(&kind, on_stack)| {
            kind != 0 && !on_stack && array_kind(types, kind).is_none()
        })
        .collect()
}

impl Writer {
    pub(super) fn native_kind(&self, arg: Arg) -> u32 {
        match arg {
            Arg::Slot(slot) if slot.global => {
                self.native_globals.get(&slot.index).copied().unwrap_or(0)
            }
            Arg::Slot(slot) => self.native_slots.get(slot.index).copied().unwrap_or(0),
            _ => 0,
        }
    }

    fn pointer_operand(&self, value: &str) -> String {
        if value.starts_with("ptr ") {
            value.to_string()
        } else {
            format!("ptr {value}")
        }
    }

    pub(super) fn native_name(&self, slot: Slot) -> String {
        if slot.global {
            format!("@.g{}", slot.index)
        } else {
            format!("%n{}", slot.index)
        }
    }

    pub(super) fn load_native(&mut self, arg: Arg) -> String {
        let Arg::Slot(slot) = arg else { unreachable!() };
        // A memory-backed value is its storage address; access goes through GEP.
        if is_memory(&self.types, self.native_kind(arg)) {
            let name = self.native_name(slot);
            return format!("ptr {name}");
        }
        if !slot.global
            && let Some(value) = self.native_values.get(&slot)
        {
            return value.clone();
        }
        let ty = self.type_of(self.native_kind(arg));
        let name = self.native_name(slot);
        self.result(format_args!("load {ty}, ptr {name}"))
    }

    fn native_index(&mut self, arg: Arg) -> String {
        match arg {
            Arg::Const(index) => index.to_string(),
            Arg::Slot(_) => {
                let kind = self.native_kind(arg);
                let raw = self.load_native(arg);
                if kind == 0 {
                    raw
                } else {
                    self.int_cast(&raw, kind, 64)
                }
            }
            Arg::Frame(_) => self.load(arg),
        }
    }

    /// Array updates write into the target slot's storage: a copy fills the
    /// whole array, while an indexed store replaces one element in place.
    fn native_array_store(&mut self, op: u32, target: Slot, args: [Arg; 3], kind: u32) {
        let (element, _) = array_kind(&self.types, kind).expect("array kind");
        let size = self.types.layout(kind).map_or(0, |(_, size)| size);
        let destination = format!("ptr {}", self.native_name(target));
        match op {
            EMPTY => {
                let ty = self.type_of(kind);
                let name = self.native_name(target);
                self.instruction(format_args!("store {ty} zeroinitializer, ptr {name}"));
            }
            COPY => {
                let raw = self.load_native(args[0]);
                let source = self.pointer_operand(&raw);
                self.used_memcpy = true;
                self.instruction(format_args!(
                    "call void @llvm.memcpy.p0.p0.i64({destination}, {source}, i64 {size}, i1 false)"
                ));
            }
            SET_FIXED => {
                let index = self.native_index(args[1]);
                let array_ty = self.type_of(kind);
                let element_ty = self.type_of(element);
                let address = self.result(format_args!(
                    "getelementptr {array_ty}, {destination}, i64 0, i64 {index}"
                ));
                let value = self.load_native(args[2]);
                self.instruction(format_args!("store {element_ty} {value}, ptr {address}"));
            }
            _ => unreachable!("unsupported native array opcode {op}"),
        }
    }

    /// Builds a runtime object for a native aggregate that escapes into a
    /// boxed context (printing, dynamic arrays, runtime operations).
    fn box_aggregate(&mut self, ty: TypeId, value: &str) -> String {
        if let Some(TypeEntry::Array { element, length }) = self.types.get(ty).cloned() {
            self.used_native_box = true;
            let zero = self.result(format_args!("call i64 @ax_box_native(i64 0, i32 {element})"));
            self.runtime_call_symbols.insert("ax_array_empty");
            let mut array = self.result(format_args!(
                "call i64 @ax_array_empty(i64 {length}, i64 {zero}, i64 1, ptr null, i64 0)"
            ));
            let array_ty = self.type_of(ty);
            let loaded = if value.starts_with("ptr ") {
                self.result(format_args!("load {array_ty}, {value}"))
            } else {
                value.to_string()
            };
            for index in 0..length {
                let item = self.result(format_args!("extractvalue {array_ty} {loaded}, {index}"));
                let item = if native_real(element) {
                    self.result(format_args!("bitcast double {item} to i64"))
                } else if width(element) < 64 {
                    self.result(format_args!("zext i{} {item} to i64", width(element)))
                } else {
                    item
                };
                let boxed = self.result(format_args!(
                    "call i64 @ax_box_native(i64 {item}, i32 {element})"
                ));
                // The runtime takes the index as a boxed fixed-width integer.
                let position = self.result(format_args!(
                    "call i64 @ax_box_native(i64 {index}, i32 {I32})"
                ));
                self.runtime_call_symbols.insert("ax_array_set_fixed");
                array = self.result(format_args!(
                    "call i64 @ax_array_set_fixed(i64 {array}, i64 {position}, i64 {boxed}, ptr null, i64 0)"
                ));
            }
            return array;
        }
        let Some(TypeEntry::Record { name, fields }) = self.types.get(ty).cloned() else {
            return "0".into();
        };
        let text = self.string(&name);
        self.runtime_call_symbols.insert("ax_object");
        let mut object =
            self.result(format_args!("call i64 @ax_object(i64 0, i64 0, i64 0, {text})"));
        let record = self.type_of(ty);
        for (index, (field, field_ty)) in fields.iter().enumerate() {
            let extracted = self.result(format_args!("extractvalue {record} {value}, {index}"));
            let boxed = if is_aggregate(*field_ty) {
                self.box_aggregate(*field_ty, &extracted)
            } else {
                let bits = if native_real(*field_ty) {
                    self.result(format_args!("bitcast double {extracted} to i64"))
                } else if width(*field_ty) < 64 {
                    self.result(format_args!("zext i{} {extracted} to i64", width(*field_ty)))
                } else {
                    extracted
                };
                self.used_native_box = true;
                self.result(format_args!(
                    "call i64 @ax_box_native(i64 {bits}, i32 {})",
                    field_ty
                ))
            };
            let text = self.string(field);
            self.runtime_call_symbols.insert("ax_field_set");
            object = self.result(format_args!(
                "call i64 @ax_field_set(i64 {object}, i64 {boxed}, i64 0, {text})"
            ));
        }
        object
    }

    pub(super) fn store_native(&mut self, slot: Slot, value: &str) {
        let kind = self.native_kind(slot.into());
        if is_memory(&self.types, kind) {
            let size = self.types.layout(kind).map_or(0, |(_, size)| size);
            self.used_memcpy = true;
            self.instruction(format_args!(
                "call void @llvm.memcpy.p0.p0.i64(ptr {}, {value}, i64 {size}, i1 false)",
                self.native_name(slot)
            ));
            return;
        }
        if slot.global || !self.native_temps[slot.index] {
            let ty = self.type_of(kind);
            let name = self.native_name(slot);
            self.instruction(format_args!("store {ty} {value}, ptr {name}"));
        }
        self.native_values.insert(slot, value.into());
    }

    pub(super) fn native_op(
        &mut self,
        op: u32,
        target: Slot,
        args: [Arg; 3],
        ty: u32,
        text: &str,
        catch: Option<BlockId>,
    ) -> Option<String> {
        if op == PLACE_STORE {
            self.native_op_value(op, target, args, ty, text, catch);
            return None;
        }
        let kind = self.native_kind(target.into());
        if array_kind(&self.types, kind).is_some() {
            match op {
                EMPTY | SET_FIXED | COPY => {
                    self.native_array_store(op, target, args, kind);
                    return None;
                }
                _ => {}
            }
        }
        if is_memory(&self.types, kind) {
            match op {
                OBJECT => {
                    let ty = self.type_of(kind);
                    let name = self.native_name(target);
                    self.instruction(format_args!("store {ty} zeroinitializer, ptr {name}"));
                    return None;
                }
                FIELD_SET => {
                    let base = args[0];
                    let base_kind = self.native_kind(base);
                    if let Some(index) = field_index(&self.types, base_kind, text) {
                        let base_ty = self.type_of(base_kind);
                        let field_ty = self.type_of(ty);
                        let base_addr = self.load_native(base);
                        let value = self.load_native(args[1]);
                        let address = self.result(format_args!(
                            "getelementptr {base_ty}, {base_addr}, i32 0, i32 {index}"
                        ));
                        self.instruction(format_args!("store {field_ty} {value}, ptr {address}"));
                    }
                    return None;
                }
                _ => {}
            }
        }
        Some(self.native_op_value(op, target, args, ty, text, catch))
    }

    pub(super) fn box_native(&mut self, arg: Arg) -> String {
        let ty = self.native_kind(arg);
        let value = self.load_native(arg);
        self.box_native_value(ty, &value)
    }

    pub(super) fn box_native_value(&mut self, ty: u32, value: &str) -> String {
        if is_aggregate(ty) {
            return self.box_aggregate(ty, value);
        }
        if native_fixed(ty) && width(ty) == 128 {
            let low = self.result(format_args!("trunc i128 {value} to i64"));
            let high = self.result(format_args!("lshr i128 {value}, 64"));
            let high = self.result(format_args!("trunc i128 {high} to i64"));
            self.used_wide_box = true;
            return self.result(format_args!(
                "call i64 @ax_box_wide(i64 {low}, i64 {high}, i32 {ty})"
            ));
        }
        let bits;
        let value = if native_real(ty) {
            bits = self.result(format_args!("bitcast double {value} to i64"));
            &bits
        } else if width(ty) < 64 {
            bits = self.result(format_args!("zext i{} {value} to i64", width(ty)));
            &bits
        } else {
            value
        };
        self.used_native_box = true;
        self.result(format_args!(
            "call i64 @ax_box_native(i64 {value}, i32 {ty})"
        ))
    }

    fn int_cast(&mut self, value: &str, from: u32, bits: u32) -> String {
        let size = width(from);
        if size == bits {
            return value.into();
        }
        let op = if size > bits {
            "trunc"
        } else if (I8..=I128).contains(&from) {
            "sext"
        } else {
            "zext"
        };
        self.result(format_args!("{op} i{size} {value} to i{bits}"))
    }

    fn round_single(&mut self, value: &str) -> String {
        let narrow = self.result(format_args!("fptrunc double {value} to float"));
        self.result(format_args!("fpext float {narrow} to double"))
    }

    // The existing runtime entry creates the precise Axtra exception on rare invalid operands.
    fn guard_native(
        &mut self,
        condition: &str,
        op: u32,
        args: [Arg; 3],
        text: &str,
        catch: BlockId,
    ) {
        let n = self.continuation;
        self.continuation += 1;
        self.instruction(format_args!(
            "br i1 {condition}, label %native_fault{n}, label %native_ok{n}"
        ));
        self.line(format_args!("native_fault{n}:"));
        let [a, b, c] = args.map(|arg| self.load(arg));
        let text = self.string(text);
        let symbol = runtime_symbol(op);
        self.runtime_call_symbols.insert(symbol);
        let _ = self.result(format_args!(
            "call i64 @{symbol}(i64 {a}, i64 {b}, i64 {c}, {text})"
        ));
        self.instruction(format_args!("br label %b{catch}"));
        self.line(format_args!("native_ok{n}:"));
    }

    fn checked_integer_op(
        &mut self, op: u32, ty: u32, lhs: &str, rhs: &str, catch: BlockId,
    ) -> String {
        let name = match (op, ty <= I128) {
            (FIXED_ADD, true) => "sadd",
            (FIXED_ADD, false) => "uadd",
            (FIXED_SUB | FIXED_NEG, true) => "ssub",
            (FIXED_SUB | FIXED_NEG, false) => "usub",
            (FIXED_MUL, true) => "smul",
            (FIXED_MUL, false) => "umul",
            _ => unreachable!(),
        };
        let bits = width(ty);
        self.checked_intrinsics.insert((name, bits));
        let pair = self.result(format_args!(
            "call {{ i{bits}, i1 }} @llvm.{name}.with.overflow.i{bits}(i{bits} {lhs}, i{bits} {rhs})"
        ));
        let overflow = self.result(format_args!("extractvalue {{ i{bits}, i1 }} {pair}, 1"));
        self.guard_native(&overflow, INTEGER_OVERFLOW_FAULT, [0.into(); 3], "", catch);
        self.result(format_args!("extractvalue {{ i{bits}, i1 }} {pair}, 0"))
    }

    fn native_op_value(
        &mut self,
        op: u32,
        target: Slot,
        args: [Arg; 3],
        declared: u32,
        text: &str,
        catch: Option<BlockId>,
    ) -> String {
        let ty = self.native_kind(target.into());
        if let Some((symbol, arity)) = native_math(op) {
            let a = self.load_native(args[0]);
            self.math_symbols.insert(symbol, arity);
            return if arity == 1 {
                self.result(format_args!("call double @{symbol}(double {a})"))
            } else {
                let b = self.load_native(args[1]);
                self.result(format_args!("call double @{symbol}(double {a}, double {b})"))
            };
        }
        match op {
            PLACE_INDEX => {
                let base = args[0];
                let base_kind = self.native_kind(base);
                let index = self.native_index(args[1]);
                if array_kind(&self.types, base_kind).is_some() {
                    let base_addr = self.load_native(base);
                    let array_ty = self.type_of(base_kind);
                    return self.result(format_args!(
                        "getelementptr {array_ty}, {base_addr}, i64 0, i64 {index}"
                    ));
                }
                let raw = self.load_native(base);
                let base_value = self.pointer_operand(&raw);
                let element_ty = self.type_of(declared);
                return self.result(format_args!(
                    "getelementptr {element_ty}, {base_value}, i64 {index}"
                ));
            }
            PLACE_FIELD => {
                let raw = self.load_native(args[0]);
                let base_value = self.pointer_operand(&raw);
                let (record, field) = text.split_once('`').expect("encoded place field");
                let record: u32 = record.parse().expect("record id");
                let index = field_index(&self.types, record, field).expect("known field");
                let record_ty = self.type_of(record);
                return self.result(format_args!(
                    "getelementptr {record_ty}, {base_value}, i32 0, i32 {index}"
                ));
            }
            PLACE_LOAD => {
                let raw = self.load_native(args[0]);
                let place = self.pointer_operand(&raw);
                let value_ty = self.type_of(declared);
                return self.result(format_args!("load {value_ty}, {place}"));
            }
            PLACE_STORE => {
                let raw = self.load_native(args[0]);
                let place = self.pointer_operand(&raw);
                let value = self.load_native(args[1]);
                let value_ty = self.type_of(declared);
                self.instruction(format_args!("store {value_ty} {value}, {place}"));
                return String::new();
            }
            _ => {}
        }
        if let Some((element, length)) = array_kind(&self.types, self.native_kind(args[0])) {
            match op {
                LEN => return format!("{length}"),
                INDEX_FIXED => {
                    let base = self.load_native(args[0]);
                    let index = self.native_index(args[1]);
                    let array_ty = self.type_of(self.native_kind(args[0]));
                    let address = self.result(format_args!(
                        "getelementptr {array_ty}, {base}, i64 0, i64 {index}"
                    ));
                    let element_ty = self.type_of(element);
                    return self.result(format_args!("load {element_ty}, ptr {address}"));
                }
                _ => {}
            }
        }
        if is_aggregate(ty) {
            match op {
                // A record starts as an undefined aggregate; every field is
                // inserted by a following FIELD_SET.
                OBJECT => return "undef".into(),
                FIELD_SET => {
                    let parent = self.native_kind(args[0]);
                    let Some(index) = field_index(&self.types, parent, text) else {
                        return "undef".into();
                    };
                    let field = self.native_kind(args[1]);
                    let record = self.type_of(parent);
                    let field_ty = self.type_of(field);
                    let base = self.load_native(args[0]);
                    let value = self.load_native(args[1]);
                    return self.result(format_args!(
                        "insertvalue {record} {base}, {field_ty} {value}, {index}"
                    ));
                }
                // Aggregate values already follow value semantics.
                COPY => return self.load_native(args[0]),
                _ => {}
            }
        } else if op == FIELD {
            let parent = self.native_kind(args[0]);
            if is_aggregate(parent)
                && let Some(index) = field_index(&self.types, parent, text)
            {
                let record = self.type_of(parent);
                let base = self.load_native(args[0]);
                return self.result(format_args!("extractvalue {record} {base}, {index}"));
            }
        }
        match op {
            FIXED_LITERAL => {
                let negative = text.starts_with('-');
                let (digits, base) = literal::radix(text.strip_prefix('-').unwrap_or(text))
                    .expect("validated fixed literal");
                let value = digits.chars().fold(0_u128, |value, digit| {
                    value
                        .wrapping_mul(u128::from(base))
                        .wrapping_add(u128::from(digit.to_digit(base).unwrap()))
                });
                let value = if negative { value.wrapping_neg() } else { value };
                return (value & (u128::MAX >> (128 - width(ty)))).to_string();
            }
            BOOL_LITERAL => return literal::boolean_text(text).unwrap_or(false).to_string(),
            REAL_LITERAL => {
                let Arg::Const(bits) = args[1] else {
                    unreachable!()
                };
                return format!("0x{bits:016X}");
            }
            _ => {}
        }
        let left_ty = self.native_kind(args[0]);
        let a = self.load_native(args[0]);
        let llvm = self.type_of(ty);
        let wrapping = matches!(args[2], Arg::Const(mode) if mode & WRAP != 0);
        match op {
            FIXED_NEG if !wrapping => return self.checked_integer_op(
                op, ty, "0", &a, catch.expect("negation fault target"),
            ),
            FIXED_NEG => return self.result(format_args!("sub {llvm} 0, {a}")),
            FIXED_NOT => return self.result(format_args!("xor {llvm} {a}, -1")),
            REAL_NEG => return self.result(format_args!("fneg double {a}")),
            CAST_REAL if ty == R32 => return self.round_single(&a),
            CAST_REAL => return a,
            CAST_FIXED => return self.int_cast(&a, left_ty, width(ty)),
            CAST_FIXED_REAL => {
                let cast = if (I8..=I128).contains(&left_ty) { "sitofp" } else { "uitofp" };
                let value = self.result(format_args!("{cast} i{} {a} to double", width(left_ty)));
                return if ty == R32 { self.round_single(&value) } else { value };
            }
            LOGIC if text == "not" => return self.result(format_args!("xor i1 {a}, true")),
            _ => {}
        }
        let right_ty = self.native_kind(args[1]);
        let b = self.load_native(args[1]);
        if !wrapping && matches!(op, FIXED_ADD | FIXED_SUB | FIXED_MUL) {
            return self.checked_integer_op(
                op, ty, &a, &b, catch.expect("integer overflow target"),
            );
        }
        if op == FIXED_POW {
            if (I8..=I128).contains(&right_ty) {
                let negative = self.result(format_args!("icmp slt {llvm} {b}, 0"));
                self.guard_native(&negative, op, args, text, catch.expect("power fault target"));
            }
            let bits = width(ty);
            self.integer_power_widths.insert(bits);
            return self.result(format_args!("call {llvm} @ax_ipow_i{bits}({llvm} {a}, {llvm} {b})"));
        }
        if op == REAL_POW {
            self.math_symbols.insert("llvm.pow.f64", 2);
            let value = self.result(format_args!("call double @llvm.pow.f64(double {a}, double {b})"));
            return if ty == R32 { self.round_single(&value) } else { value };
        }
        if op == COMPARE_FIXED {
            // Constants are untyped, so they never drive the operand width.
            let constant_a = matches!(args[0], Arg::Const(_));
            let constant_b = matches!(args[1], Arg::Const(_));
            let signed_b = if constant_b { left_ty <= I128 } else { right_ty <= I128 };
            let signed_a = if constant_a { signed_b } else { left_ty <= I128 };
            let left_w = if constant_a { 64 } else { width(left_ty) };
            let right_w = if constant_b { 64 } else { width(right_ty) };
            let size = left_w.max(right_w) + u32::from(signed_a != signed_b);
            let signed = signed_a || signed_b;
            let predicate = match text {
                "==" => "eq",
                "!=" => "ne",
                "<" => {
                    if signed {
                        "slt"
                    } else {
                        "ult"
                    }
                }
                "<=" => {
                    if signed {
                        "sle"
                    } else {
                        "ule"
                    }
                }
                ">" => {
                    if signed {
                        "sgt"
                    } else {
                        "ugt"
                    }
                }
                ">=" => {
                    if signed {
                        "sge"
                    } else {
                        "uge"
                    }
                }
                _ => unreachable!(),
            };
            let a = if constant_a { a } else { self.int_cast(&a, left_ty, size) };
            let b = if constant_b { b } else { self.int_cast(&b, right_ty, size) };
            return self.result(format_args!("icmp {predicate} i{size} {a}, {b}"));
        }
        if op == COMPARE_REAL {
            let predicate = match text {
                "==" => "oeq",
                "!=" => "une",
                "<" => "olt",
                "<=" => "ole",
                ">" => "ogt",
                ">=" => "oge",
                _ => unreachable!(),
            };
            return self.result(format_args!("fcmp {predicate} double {a}, {b}"));
        }
        let mut b = b;
        if matches!(op, FIXED_DIV | FIXED_REM) {
            let zero = self.result(format_args!("icmp eq {llvm} {b}, 0"));
            self.guard_native(&zero, op, args, text, catch.expect("division fault target"));
            if ty <= I128 {
                let min = i128::MIN >> (128 - width(ty));
                let low = self.result(format_args!("icmp eq {llvm} {a}, {min}"));
                let minus_one = self.result(format_args!("icmp eq {llvm} {b}, -1"));
                let wraps = self.result(format_args!("and i1 {low}, {minus_one}"));
                if op == FIXED_DIV && !wrapping {
                    self.guard_native(&wraps, INTEGER_OVERFLOW_FAULT, [0.into(); 3], "", catch.expect("division fault target"));
                } else {
                    b = self.result(format_args!("select i1 {wraps}, {llvm} 1, {llvm} {b}"));
                }
            }
        } else if matches!(op, FIXED_SHL | FIXED_SHR) {
            let count_width = width(right_ty).max(64);
            let count_type = if count_width == 128 { U128 } else { U64 };
            let count = self.int_cast(&b, right_ty, count_width);
            let outside = self.result(format_args!("icmp ugt i{count_width} {count}, 16000000"));
            self.guard_native(&outside, op, args, text, catch.expect("shift fault target"));
            let width = width(ty);
            let over = self.result(format_args!("icmp uge i{count_width} {count}, {width}"));
            let clamped = self.result(format_args!(
                "select i1 {over}, i{count_width} {}, i{count_width} {count}",
                width - 1
            ));
            let clamped = self.int_cast(&clamped, count_type, width);
            let signed = op == FIXED_SHR && ty <= I128;
            let insn = if signed {
                "ashr"
            } else if op == FIXED_SHR {
                "lshr"
            } else {
                "shl"
            };
            let value = self.result(format_args!("{insn} {llvm} {a}, {clamped}"));
            if op == FIXED_SHL && !wrapping {
                let reverse = if ty <= I128 { "ashr" } else { "lshr" };
                let restored = self.result(format_args!("{reverse} {llvm} {value}, {clamped}"));
                let bits_lost = self.result(format_args!("icmp ne {llvm} {restored}, {a}"));
                let nonzero = self.result(format_args!("icmp ne {llvm} {a}, 0"));
                let over_width = self.result(format_args!("and i1 {over}, {nonzero}"));
                let overflow = self.result(format_args!("or i1 {bits_lost}, {over_width}"));
                self.guard_native(&overflow, INTEGER_OVERFLOW_FAULT, [0.into(); 3], "", catch.expect("shift fault target"));
            }
            return if signed {
                value
            } else {
                self.result(format_args!("select i1 {over}, {llvm} 0, {llvm} {value}"))
            };
        }
        let opcode = match op {
            FIXED_ADD => "add",
            FIXED_SUB => "sub",
            FIXED_MUL => "mul",
            FIXED_DIV if ty <= I128 => "sdiv",
            FIXED_DIV => "udiv",
            FIXED_REM if ty <= I128 => "srem",
            FIXED_REM => "urem",
            FIXED_AND => "and",
            FIXED_OR => "or",
            FIXED_XOR => "xor",
            REAL_ADD => "fadd",
            REAL_SUB => "fsub",
            REAL_MUL => "fmul",
            REAL_DIV => "fdiv",
            REAL_REM => "frem",
            LOGIC if matches!(text, "and" | "or" | "xor") => text,
            _ => unreachable!("unsupported native opcode {op}"),
        };
        let value = self.result(format_args!("{opcode} {llvm} {a}, {b}"));
        if ty == R32 {
            self.round_single(&value)
        } else {
            value
        }
    }
}
