mod array;
mod cli;
mod c_types;
mod expr;
mod gui;
mod pointer;
pub(crate) mod modules;
mod random;
mod symbolic;
mod stmt;
mod stdlib;
mod system;
mod text;

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use crate::abi::*;
use crate::ast::{self, Binding, Expr, Stmt, TypeName};
use crate::ir::{self, Arg, BlockId, End, Instr, Slot};
use crate::syntax::{Error, Pos, Result};
pub(crate) use system::Platform;

fn bind_arguments<'a>(
    function: &str,
    params: &[&str],
    args: &'a [Expr],
) -> Result<Vec<(usize, &'a Expr)>> {
    let mut used = vec![false; params.len()];
    let mut positional = 0;
    args.iter().map(|arg| {
        let (index, value) = match &arg.kind {
            ast::ExprKind::NamedArgument(name, value) => {
                let index = params.iter().position(|p| *p == name).ok_or_else(|| {
                    Error::new(arg.pos, format!("{function} has no parameter named {name}"))
                })?;
                (index, value.as_ref())
            }
            _ => {
                let index = positional;
                positional += 1;
                if index >= params.len() {
                    return Err(Error::new(arg.pos, format!("{function} expects at most {} arguments", params.len())));
                }
                (index, arg)
            }
        };
        if std::mem::replace(&mut used[index], true) {
            return Err(Error::new(arg.pos, format!("parameter {} was supplied more than once", params[index])));
        }
        Ok((index, value))
    }).collect()
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
enum Ty {
    Scalar(u32),
    Array(Box<Ty>, Option<usize>),
    Record(String, Vec<Ty>, Option<BTreeMap<String, Ty>>),
    Enum(String),
    CliArgs(String),
    Rng,
    Weights,
    Pattern,
    Multi(Vec<Ty>),
    Pointer(Box<Ty>),
    System(system::Kind),
    Void,
}

const STR_T: Ty = Ty::Scalar(STR);
const BOOL_T: Ty = Ty::Scalar(BOOL);
const INT_T: Ty = Ty::Scalar(I32);
const NULL_T: Ty = Ty::Scalar(NULL);
const ANY_T: Ty = Ty::Scalar(ANY);

impl Ty {
    fn code(&self) -> u32 {
        if let Self::Scalar(code) = self {
            *code
        } else {
            ANY
        }
    }
    fn numeric(&self) -> bool {
        numeric(self.code())
    }
    fn integer(&self) -> bool {
        self.code() == INTEGER || integer_width(self.code()).is_some()
    }
    fn high(&self) -> bool {
        matches!(self.code(), INTEGER..=DECIMAL)
    }

    fn with_dimensions(self, dimensions: &[Option<usize>]) -> Self {
        dimensions.iter().rev().fold(self, |element, &size| {
            Self::Array(Box::new(element), size)
        })
    }

    fn nominal(&self) -> Self {
        match self {
            Self::Record(n, args, _) => {
                Self::Record(n.clone(), args.iter().map(Ty::nominal).collect(), None)
            }
            Self::Array(t, n) => Self::Array(Box::new(t.nominal()), *n),
            Self::Multi(items) => Self::Multi(items.iter().map(Ty::nominal).collect()),
            _ => self.clone(),
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Scalar(n) => match parameter_width(*n) {
                Some((kind, width)) => {
                    let name = match kind {
                        WidthKind::Signed => "int",
                        WidthKind::Unsigned => "uint",
                        WidthKind::Decimal => "dec",
                    };
                    format!("{name}({width})")
                }
                None => scalar_name(*n).into(),
            },
            Self::Array(..) => {
                let mut element = self;
                let mut dimensions = String::new();
                while let Self::Array(inner, size) = element {
                    dimensions.push('[');
                    if let Some(size) = size {
                        dimensions.push_str(&size.to_string());
                    }
                    dimensions.push(']');
                    element = inner;
                }
                format!("{}{dimensions}", element.describe())
            }
            Self::Record(name, _, _) if name.is_empty() => "anonymous struct".into(),
            Self::Record(name, args, _) if !args.is_empty() => {
                format!(
                    "{name}[{}]",
                    args.iter().map(Ty::describe).collect::<Vec<_>>().join(", ")
                )
            }
            Self::Record(name, _, _) | Self::Enum(name) => name.clone(),
            Self::Void => "procedure".into(),
            Self::CliArgs(name) => format!("parsed {name}"),
            Self::Rng => "Rng".into(),
            Self::Weights => "WeightedSampler".into(),
            Self::Pattern => "Pattern".into(),
            Self::Multi(items) => format!("({})", items.iter().map(Ty::describe).collect::<Vec<_>>().join(", ")),
            Self::Pointer(inner) => format!("{}*", inner.describe()),
            Self::System(kind) => kind.name().into(),
        }
    }
}

pub(crate) fn scalar_name(code: u32) -> &'static str {
    const NAMES: &[&str] = &[
        "", "str", "bool", "char", "i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32", "u64",
        "u128", "r32", "r64", "r128", "Integer", "Fraction", "Decimal", "null", "any",
        "", "d8", "d16", "d32", "d64", "d128", "Expr", "Component", "Condition", "MathSet", "Distribution",
    ];
    NAMES[code as usize]
}

fn scalar(name: &str) -> Option<Ty> {
    if let Some((kind, width)) = name.strip_suffix(')').and_then(|name| name.split_once('(')) {
        let kind = match kind {
            "int" => WidthKind::Signed,
            "uint" => WidthKind::Unsigned,
            "dec" => WidthKind::Decimal,
            _ => return None,
        };
        return width_type(kind, width.parse().ok()?).map(Ty::Scalar);
    }
    let code = match name {
        "Rng" => return Some(Ty::Rng),
        "Pattern" => return Some(Ty::Pattern),
        "WeightedSampler" => return Some(Ty::Weights),
        "int" => I32,
        "uint" => U8 + 2,
        "real" => R64,
        "Expr" => MATH_EXPR,
        "Component" => GUI_CONTROL,
        "Condition" => MATH_CONDITION,
        "MathSet" => MATH_SET,
        "Distribution" => MATH_DISTRIBUTION,
        _ => (1..=NULL).chain(D8..=D128).find(|code| scalar_name(*code) == name)?,
    };
    Some(Ty::Scalar(code))
}

fn fits_width_literal(digits: &str, radix: u32, negative: bool, width: usize, signed: bool) -> bool {
    use num_bigint::BigUint;
    BigUint::parse_bytes(digits.as_bytes(), radix).is_some_and(|n| {
        if !negative {
            n.bits() <= (width - usize::from(signed)) as u64
        } else if n.bits() == 0 {
            true
        } else {
            signed && (n.bits() < width as u64
                || n.bits() == width as u64 && n <= (BigUint::from(1u8) << (width - 1)))
        }
    })
}

#[derive(Clone)]
struct Value {
    arg: Arg,
    ty: Ty,
    expression_form: ExpressionForm,
    /// The value was just allocated here and no binding refers to it, so it can
    /// be stored without a defensive copy.
    fresh: bool,
}

impl Value {
    fn new(arg: impl Into<Arg>, ty: Ty) -> Self {
        Self {
            arg: arg.into(),
            ty,
            expression_form: ExpressionForm::General,
            fresh: false,
        }
    }
    fn fresh(arg: impl Into<Arg>, ty: Ty) -> Self {
        Self {
            arg: arg.into(),
            ty,
            expression_form: ExpressionForm::General,
            fresh: true,
        }
    }
    fn null() -> Self {
        Self::new(0, NULL_T)
    }
    fn void() -> Self {
        Self::new(0, Ty::Void)
    }

    fn polynomial(mut self) -> Self {
        self.expression_form = ExpressionForm::Polynomial;
        self
    }

    fn evaluated(mut self) -> Self {
        self.expression_form = ExpressionForm::Evaluated;
        self
    }

    fn is_polynomial(&self) -> bool {
        self.expression_form == ExpressionForm::Polynomial
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ExpressionForm {
    General,
    Polynomial,
    Evaluated,
}

#[derive(Clone)]
struct Variable {
    slot: Slot,
    ty: Ty,
    expression_form: ExpressionForm,
    declared: Rc<OnceCell<Ty>>,
    binding: Binding,
    consumed: Option<Consumption>,
    borrowed_array: bool,
    maybe_uninit: bool,
    deferred_init: bool,
    warning: usize,
}

#[derive(Clone, Copy)]
enum Consumption {
    Moved(Pos),
    Freed(Pos),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NameSource {
    Value,
    Import,
    Function,
    Macro,
}

#[derive(Clone, Default)]
struct Scope {
    module: Vec<String>,
    vars: HashMap<String, Variable>,
    hidden: HashMap<Slot, Variable>,
    funcs: HashMap<String, usize>,
    imports: HashMap<String, Vec<String>>,
    names: HashMap<String, NameSource>,
    macros: HashMap<String, usize>,
    macro_args: HashMap<String, (Expr, Rc<Scope>)>,
    default_args: HashMap<String, Value>,
    parameters: BTreeSet<String>,
    concrete: BTreeMap<String, Ty>,
    precision: u64,
    unsafe_allowed: bool,
}

#[derive(Clone)]
struct Record {
    fields: Vec<ast::Field>,
    generics: Vec<String>,
    scope: Scope,
}

#[derive(Clone)]
struct Enumeration {
    element: Ty,
    variants: Vec<(String, Expr)>,
}

#[derive(Clone)]
struct Definition {
    syntax: ast::Function,
    scope: Scope,
    owner: Option<TypeName>,
    global: bool,
}

#[derive(Clone)]
struct Macro {
    args: Vec<String>,
    body: Vec<Stmt>,
    scope: Scope,
}

#[derive(Clone)]
struct Job {
    id: usize,
    definition: usize,
    bindings: BTreeMap<String, Ty>,
    args: Vec<Ty>,
    result: Ty,
    precision: u64,
    origin: Pos,
}

struct Warning {
    error: Error,
    used: bool,
}

#[derive(Default)]
struct Compiler {
    records: BTreeMap<String, Record>,
    cli_configs: BTreeMap<String, cli::Configuration>,
    enums: BTreeMap<String, Enumeration>,
    functions: Vec<Definition>,
    macro_defs: Vec<Macro>,
    methods: HashMap<(String, String), usize>,
    jobs: Vec<Job>,
    instances: HashMap<(usize, Vec<Ty>, u64), usize>,
    lowered: BTreeMap<usize, (Ty, ir::Function)>,
    active: BTreeSet<usize>,
    active_defaults: BTreeSet<(usize, usize)>,
    global_access: HashMap<Slot, String>,
    global_consumptions: Vec<(Slot, Consumption)>,
    thread_entries: Vec<(usize, Pos)>,
    warnings: Vec<Warning>,
    globals: Scope,
    modules: modules::Modules,
    pointer_bits: u32,
    target: system::Target,
    native_imports_supported: bool,
    c_signatures: BTreeMap<String, (Vec<Ty>, Ty, Pos)>,
    record_modules: bool,
    project_features: Option<BTreeSet<String>>,
    dependency_features: BTreeMap<String, BTreeSet<String>>,
    depth: usize,
    types: Rc<RefCell<ir::TypeTable>>,
}

#[derive(Clone)]
struct LoopTarget {
    label: Option<String>,
    exit: BlockId,
    step: BlockId,
    breaks: Vec<Scope>,
    continues: Vec<Scope>,
}

#[derive(Clone)]
struct LabelTarget {
    pos: Pos,
    block: BlockId,
    // The incoming states are consumed when lowering reaches this target.
    incoming: Option<Vec<Scope>>,
}

struct LabelScope {
    targets: HashMap<String, LabelTarget>,
    declared: HashMap<String, Pos>,
}

/// Maps a language type to the IR type table. Scalars keep their ABI code,
/// aggregates are interned so the backend can give them a native layout, and
/// anything still boxed maps to [`ir::TYPE_BOXED`].
fn type_id(types: &Rc<RefCell<ir::TypeTable>>, ty: &Ty) -> ir::TypeId {
    fn intern(types: &Rc<RefCell<ir::TypeTable>>, ty: &Ty, depth: u32) -> ir::TypeId {
        if depth > 8 {
            return ir::TYPE_BOXED;
        }
        match ty {
            Ty::Scalar(code) if matches!(*code, MATH_EXPR..=MATH_DISTRIBUTION) || bounded_decimal(*code) || parameter_width(*code).is_some() => ir::TYPE_BOXED,
            Ty::Scalar(code) => *code,
            Ty::Array(element, Some(length)) => {
                let element = intern(types, element, depth + 1);
                if element == ir::TYPE_BOXED {
                    return ir::TYPE_BOXED;
                }
                types.borrow_mut().intern(ir::TypeEntry::Array {
                    element,
                    length: *length as u64,
                })
            }
            Ty::Record(name, args, _) if args.is_empty() => types
                .borrow()
                .record_id(name)
                .unwrap_or(ir::TYPE_BOXED),
            Ty::Record(..) => ir::TYPE_BOXED,
            _ => ir::TYPE_BOXED,
        }
    }
    intern(types, ty, 0)
}

struct Lower {
    function: ir::Function,
    current: BlockId,
    fault: BlockId,
    loops: Vec<LoopTarget>,
    labels: Vec<LabelScope>,
    result: Ty,
    return_shapes: Vec<Ty>,
    entry: bool,
    echo: bool,
    probe: bool,
    wrapping: bool,
    gui: gui::Pending,
    types: Rc<RefCell<ir::TypeTable>>,
}

impl Lower {
    fn new(id: usize, result: Ty, types: Rc<RefCell<ir::TypeTable>>) -> Self {
        let mut function = ir::Function::new(id);
        function.result_type = type_id(&types, &result);
        Self {
            function,
            current: 0,
            fault: 1,
            loops: vec![],
            labels: vec![],
            result,
            return_shapes: vec![],
            types,
            entry: id == 0,
            echo: false,
            probe: false,
            wrapping: false,
            gui: gui::Pending::default(),
        }
    }

    fn instruction(&mut self, instruction: Instr) {
        self.function.blocks[self.current]
            .instructions
            .push(instruction);
    }

    fn ending(&mut self, end: End) {
        self.function.blocks[self.current].end = end;
    }

    fn jump(&mut self, to: BlockId) {
        self.ending(End::Jump(to));
    }
    fn fork(&mut self, arg: Arg, yes: BlockId, no: BlockId) {
        self.ending(End::Branch(arg, yes, no));
    }
    fn block(&mut self) -> BlockId {
        self.function.block()
    }
    fn start(&mut self, block: BlockId) {
        self.current = block;
    }
    fn fresh(&mut self) {
        self.current = self.block();
    }
    fn temp(&mut self) -> Slot {
        self.function.slot(false)
    }

    fn value_at(
        &mut self,
        target: Slot,
        op: u32,
        args: [Arg; 3],
        text: impl Into<String>,
        ty: Ty,
    ) -> Value {
        let text = text.into();
        let catch = if op == CATCH || ir::pure_operation(op, &args, &text) {
            None
        } else {
            Some(self.fault)
        };
        self.instruction(Instr::Op {
            target,
            op,
            ty: type_id(&self.types, &ty),
            args,
            text,
            catch,
        });
        Value::new(target, ty)
    }

    fn set(&mut self, slot: Slot, arg: Arg) {
        self.instruction(Instr::Set(slot, arg));
    }

    fn value(&mut self, op: u32, args: [Arg; 3], text: impl Into<String>, ty: Ty) -> Value {
        let target = self.temp();
        let text = text.into();
        let catch = if op == CATCH || ir::pure_operation(op, &args, &text) {
            None
        } else {
            Some(self.fault)
        };
        self.instruction(Instr::Op {
            target,
            op,
            ty: type_id(&self.types, &ty),
            args,
            text,
            catch,
        });
        Value::new(target, ty)
    }

    fn call(&mut self, fun: usize, args: Vec<Arg>, ty: Ty) -> Value {
        let target = self.temp();
        self.instruction(Instr::Call {
            target,
            fun,
            args,
            catch: self.fault,
        });
        Value::new(target, ty)
    }
}

pub fn compile(
    stmts: &[Stmt],
    pointer_bits: u32,
) -> Result<(Vec<ir::Function>, ir::TypeTable, Vec<Error>)> {
    compile_entries_for([(stmts, false)], pointer_bits, env!("AXC_HOST"), false)
}

pub fn compile_for(
    stmts: &[Stmt],
    pointer_bits: u32,
    target: &str,
) -> Result<(Vec<ir::Function>, ir::TypeTable, Vec<Error>)> {
    compile_entries_for([(stmts, false)], pointer_bits, target, crate::driver::supports_native_libraries(target))
}

/// Lower successive submissions in one file scope. Only the last entry is
/// executable in the returned program. Earlier entries reconstruct the scope.
pub fn compile_entries<'a>(
    entries: impl IntoIterator<Item = (&'a [Stmt], bool)>,
    pointer_bits: u32,
) -> Result<(Vec<ir::Function>, ir::TypeTable, Vec<Error>)> {
    compile_entries_for(entries, pointer_bits, env!("AXC_HOST"), false)
}

fn compile_entries_for<'a>(
    entries: impl IntoIterator<Item = (&'a [Stmt], bool)>,
    pointer_bits: u32,
    target: &str,
    native_imports_supported: bool,
) -> Result<(Vec<ir::Function>, ir::TypeTable, Vec<Error>)> {
    let mut c = Compiler {
        pointer_bits,
        target: system::Target::new(target),
        native_imports_supported,
        ..Compiler::default()
    };
    let mut env = Scope::default();
    let mut entry = ir::Function::new(0);
    for (stmts, interactive) in entries {
        let mut main = Lower::new(0, Ty::Void, c.types.clone());
        main.function.globals = entry.globals;
        main.function.slots = entry.globals;
        main.echo = interactive;
        c.lower_block(&mut main, &mut env, stmts, true)?;
        c.finish_gui(&mut main, &env)?;
        c.globals = env.clone();
        if !interactive && !stmts.iter().any(|s| executable(&s.kind))
            && let Some(&id) = env.funcs.get("main")
        {
            let def = c.functions[id].clone();
            if def.syntax.params.iter().all(|p| p.default.is_some()) {
                c.user_call(&mut main, &mut env, id, None, &[], def.syntax.pos)?;
            }
        }
        main.ending(End::Return(0.into()));
        entry = main.function;
    }
    finish(c, entry)
}

fn finish(mut c: Compiler, entry: ir::Function) -> Result<(Vec<ir::Function>, ir::TypeTable, Vec<Error>)> {
    let mut ir = vec![entry];
    // Resolve real calls before checking unused definitions with their lexical
    // defaults. A callee may obtain its precision from an indirect call.
    let mut cursor = 0;
    c.materialize_jobs(&mut cursor)?;
    for id in 0..c.functions.len() {
        let def = &c.functions[id];
        if def.syntax.params.iter().any(|p| {
            p.ty.as_ref()
                .is_some_and(|t| contains_parameter(t, &def.scope.parameters))
        }) || def
            .syntax
            .result
            .as_ref()
            .is_some_and(|t| contains_parameter(t, &def.scope.parameters))
        {
            continue;
        }
        let have_instance = c.jobs.iter().any(|j| j.definition == id);
        if have_instance {
            continue;
        }
        if let Some(owner) = &def.owner {
            let record = &c.records[&owner.name];
            if !record.generics.is_empty() || record.fields.iter().any(|f| f.opt) {
                continue;
            }
        }
        let scope = def.scope.clone();
        let pos = def.syntax.pos;
        let args = def
            .syntax
            .params
            .iter()
            .map(|p| {
                c.resolve_type(
                    p.ty.as_ref().or(def.owner.as_ref()).unwrap(),
                    &scope,
                    p.pos,
                    false,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        c.instantiate(id, args, pos)?;
    }

    c.materialize_jobs(&mut cursor)?;
    for (slot, consumption) in &c.global_consumptions {
        if let Some(name) = c.global_access.get(slot) {
            let (action, pos) = match *consumption {
                Consumption::Moved(pos) => ("move", pos),
                Consumption::Freed(pos) => ("free", pos),
            };
            return Err(Error::new(
                pos,
                format!("cannot {action} {name} because a function accesses it"),
            ));
        }
    }
    ir.extend(c.lowered.into_values().map(|(_, function)| function));
    for (worker, pos) in c.thread_entries {
        if ir::thread_uses_globals(&ir, worker) {
            return Err(Error::new(pos, "a thread entry or its callees access file-scope variables")
                .help("pass a u64 value or a resource handle to the worker"));
        }
    }
    let types = c.types.borrow().clone();
    Ok((
        ir,
        types,
        c.warnings
            .into_iter()
            .filter_map(|w| (!w.used).then_some(w.error))
            .collect(),
    ))
}

fn executable(kind: &ast::StmtKind) -> bool {
    !matches!(
        kind,
        ast::StmtKind::Function(_)
            | ast::StmtKind::Structure(..)
            | ast::StmtKind::Impl(..)
            | ast::StmtKind::Enum(..)
            | ast::StmtKind::Macro(..)
            | ast::StmtKind::Use(..)
            | ast::StmtKind::Cli(..)
            | ast::StmtKind::TParam(_)
            | ast::StmtKind::Precision(..)
    )
}

fn contains_parameter(t: &TypeName, params: &BTreeSet<String>) -> bool {
    params.contains(&t.name) || t.args.iter().any(|a| contains_parameter(a, params))
}

fn type_name(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

fn builtin(name: &str) -> bool {
    matches!(
        name,
        "print" | "println" | "input" | "len" | "free" | "wrap" | "size_of" | "align_of" | "offset_of"
    )
}

impl Compiler {
    fn warning(&mut self, error: Error, used: bool) -> usize {
        let id = self.warnings.len();
        self.warnings.push(Warning { error, used });
        id
    }

    fn binding_warning(&mut self, pos: Pos, name: &str, kind: &str, exempt: bool) -> usize {
        self.warning(
            Error::new(pos, format!("unused {kind} {name}"))
                .help(format!("if this is intentional, rename it to _{name}")),
            exempt || name.starts_with('_'),
        )
    }

    fn binding_name(&self, name: &str, env: &Scope, pos: Pos) -> Result<()> {
        if name == "self"
            || name == "std"
            || type_name(name)
            || name.chars().any(char::is_uppercase)
            || builtin(name)
        {
            return Err(Error::new(
                pos,
                format!("{name} is not a valid snake_case binding"),
            ));
        }
        if let Some(variable) = env.vars.get(name).filter(|v| v.binding == Binding::Fin) {
            return Err(
                Error::new(pos, format!("cannot shadow fin {name}")).related(
                    self.warnings[variable.warning].error.pos,
                    "original fin declaration",
                ),
            );
        }
        Ok(())
    }

    fn resolve_type(&self, spec: &TypeName, scope: &Scope, pos: Pos, infer: bool) -> Result<Ty> {
        if spec.name.is_empty() {
            return Ok(Ty::Multi(spec.args.iter().map(|ty| self.resolve_type(ty, scope, pos, infer)).collect::<Result<_>>()?));
        }
        if !spec.dimensions.is_empty() {
            let mut elem = spec.clone();
            elem.dimensions.clear();
            let element = self.resolve_type(&elem, scope, pos, infer)?;
            return Ok(element.with_dimensions(&spec.dimensions));
        }
        if spec.pointers > 0 {
            let mut base = spec.clone();
            base.pointers = 0;
            let mut ty = self.resolve_type(&base, scope, pos, infer)?;
            for _ in 0..spec.pointers {
                ty = Ty::Pointer(Box::new(ty));
            }
            return Ok(ty);
        }
        let address_type = match spec.name.as_str() {
            "usize" => Some(self.address_type(false)),
            "isize" => Some(self.address_type(true)),
            _ => None,
        };
        if let Some(ty) = address_type
            .or(self.c_scalar(&spec.name, pos)?)
            .or_else(|| scalar(&spec.name))
            .or_else(|| scope.concrete.get(&spec.name).cloned())
            .or(self.system_type(scope, &spec.name, pos)?)
        {
            if !spec.args.is_empty() {
                return Err(Error::new(pos, "this type takes no type arguments"));
            }
            return Ok(ty);
        }
        let key = self.type_key(scope, &spec.name);
        if self.enums.contains_key(&key) && spec.args.is_empty() {
            return Ok(Ty::Enum(key));
        }
        if let Some(record) = self.records.get(&key) {
            let args = spec
                .args
                .iter()
                .map(|arg| self.resolve_type(arg, scope, pos, infer))
                .collect::<Result<Vec<_>>>()?;
            if args.len() != record.generics.len() && !(infer && args.is_empty()) {
                return Err(Error::new(
                    pos,
                    format!(
                        "{} expects {} type arguments",
                        spec.name,
                        record.generics.len()
                    ),
                ));
            }
            return Ok(Ty::Record(key, args, None));
        }
        if scope.parameters.contains(&spec.name) {
            return Err(Error::new(
                pos,
                format!("type parameter {} has no concrete type", spec.name),
            ));
        }
        Err(Error::new(pos, format!("unknown type {}", spec.name)))
    }

    /// Whether a value of this type has a native (unboxed) representation.
    fn native_value(&self, ty: &Ty) -> bool {
        type_id(&self.types, ty) != ir::TYPE_BOXED
    }

    /// Interns the canonical layout of a struct declaration so the backend can
    /// represent its values natively. Generic structs and structs with `opt`
    /// fields stay boxed.
    fn register_layout(&self, name: &str, pos: Pos) {
        let Some(record) = self.records.get(name) else {
            return;
        };
        if !record.generics.is_empty() {
            return;
        }
        let Ok(fields) = self.fields(name, &[], pos) else {
            return;
        };
        if fields.is_empty() || fields.iter().any(|(_, _, optional)| *optional) {
            return;
        }
        let mut entries = Vec::with_capacity(fields.len());
        for (field, ty, _) in fields {
            let id = type_id(&self.types, &ty);
            if id == ir::TYPE_BOXED {
                return;
            }
            entries.push((field, id));
        }
        let id = self.types.borrow_mut().intern(ir::TypeEntry::Record {
            name: name.to_string(),
            fields: entries,
        });
        self.types.borrow_mut().set_record_id(name.to_string(), id);
    }

    fn fields(&self, name: &str, args: &[Ty], pos: Pos) -> Result<Vec<(String, Ty, bool)>> {
        let spec = &self.records[name];
        if args.len() != spec.generics.len() {
            return Err(Error::new(
                pos,
                format!("cannot infer type arguments for {name}"),
            ));
        }
        let concrete = spec
            .generics
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect();
        let field_scope = Scope {
            concrete,
            ..spec.scope.clone()
        };
        spec.fields
            .iter()
            .map(|f| {
                let ty = self.resolve_type(&f.ty, &field_scope, f.pos, false)?;
                Ok((f.name.clone(), ty.with_dimensions(&f.dimensions), f.opt))
            })
            .collect()
    }

    fn field(&self, ty: &Ty, name: &str, pos: Pos, write: bool) -> Result<Ty> {
        let Ty::Record(record, args, present) = ty else {
            return Err(Error::new(pos, format!("{} has no fields", ty.describe())));
        };
        if let Some(t) = present.as_ref().and_then(|fields| fields.get(name)) {
            return Ok(t.clone());
        }
        if !record.is_empty() {
            for (field, ty, opt) in self.fields(record, args, pos)? {
                if field == name {
                    if opt && !write {
                        let declaration = self.records[record]
                            .fields
                            .iter()
                            .find(|field| field.name == name)
                            .unwrap();
                        return Err(Error::new(
                            pos,
                            format!("optional field {name} is not known to be present"),
                        )
                        .related(declaration.pos, "optional field declared here")
                        .help(format!("initialize {name} on every path before reading it")));
                    }
                    return Ok(ty);
                }
            }
        }
        Err(Error::new(pos, format!("unknown field {name}")))
    }

    fn bind_generic(
        &self,
        spec: &TypeName,
        actual: &Ty,
        scope: &Scope,
        bindings: &mut BTreeMap<String, Ty>,
        pos: Pos,
    ) -> Result<()> {
        if !spec.dimensions.is_empty() {
            let mut element = actual;
            for &size in &spec.dimensions {
                match element {
                    Ty::Array(inner, actual_size) if size.is_none() || size == *actual_size => {
                        element = inner;
                    }
                    _ => {
                        return Err(Error::new(
                            pos,
                            format!("{} does not match an array parameter", actual.describe()),
                        ));
                    }
                }
            }
            let mut spec = spec.clone();
            spec.dimensions.clear();
            return self.bind_generic(&spec, element, scope, bindings, pos);
        }
        if spec.pointers > 0 && contains_parameter(spec, &scope.parameters) {
            let mut base = spec.clone();
            base.pointers = 0;
            let mut pointee = actual;
            for _ in 0..spec.pointers {
                let Ty::Pointer(inner) = pointee else {
                    return Err(Error::new(pos, "expected a pointer argument"));
                };
                pointee = inner;
            }
            return self.bind_generic(&base, pointee, scope, bindings, pos);
        }
        if scope.parameters.contains(&spec.name) {
            if let Some(previous) = bindings.get(&spec.name) {
                if previous.nominal() != actual.nominal() {
                    return Err(Error::new(
                        pos,
                        format!(
                            "{} cannot be both {} and {}",
                            spec.name,
                            previous.describe(),
                            actual.describe()
                        ),
                    ));
                }
            } else if *actual != NULL_T {
                bindings.insert(spec.name.clone(), actual.clone());
            }
        } else if let Ty::Record(name, args, _) = actual
            && *name == self.type_key(scope, &spec.name)
        {
            for (spec, actual) in spec.args.iter().zip(args) {
                self.bind_generic(spec, actual, scope, bindings, pos)?;
            }
        }
        Ok(())
    }

    fn instantiate(&mut self, id: usize, args: Vec<Ty>, pos: Pos) -> Result<Job> {
        let precision = self.functions[id].scope.precision;
        self.instantiate_with_precision(id, args, precision, pos)
    }

    fn instantiate_with_precision(&mut self, id: usize, args: Vec<Ty>, precision: u64, pos: Pos) -> Result<Job> {
        let key = (id, args.clone(), precision);
        if let Some(index) = self.instances.get(&key) {
            return Ok(self.jobs[*index].clone());
        }
        let def = &self.functions[id];
        if def.syntax.params.len() != args.len() {
            return Err(Error::new(
                pos,
                format!(
                    "{} expects {} arguments",
                    def.syntax.name,
                    def.syntax.params.len()
                ),
            ));
        }
        let mut scope = def.scope.clone();
        for (p, actual) in def.syntax.params.iter().zip(&args) {
            if let Some(spec) = &p.ty {
                self.bind_generic(
                    spec,
                    actual,
                    &def.scope,
                    &mut scope.concrete,
                    pos,
                )?;
            } else if let Ty::Record(name, parameters, _) = actual {
                for (param, arg) in self.records[name].generics.iter().zip(parameters) {
                    scope.concrete.insert(param.clone(), arg.clone());
                }
            }
        }
        let result = self.function_result(def.syntax.result.as_ref(), &scope, pos)?;
        let job = Job {
            id: self.jobs.len() + 1,
            definition: id,
            bindings: scope.concrete,
            args: args.clone(),
            result,
            precision,
            origin: pos,
        };
        self.instances.insert(key, self.jobs.len());
        self.jobs.push(job.clone());
        Ok(job)
    }

    fn context(&self, ty: &Ty, env: &Scope) -> u64 {
        operation(ty.code(), env.precision)
    }

    fn literal(&self, l: &mut Lower, env: &Scope, ty: Ty, value: &str, pos: Pos) -> Result<Value> {
        let ctx = self.context(&ty, env);
        if parameter_width(ty.code()).is_some()
            && let Some((width, signed)) = integer_width(ty.code())
            && !l.wrapping
        {
            let negative = value.starts_with('-');
            let fits = crate::literal::radix(value.strip_prefix('-').unwrap_or(value))
                .is_ok_and(|(digits, base)| fits_width_literal(digits, base, negative, width, signed));
            if !fits {
                return Err(Error::new(pos, format!("integer literal {value} overflows {}", ty.describe()))
                    .help("choose a wider type or use wrap(...) for intentional wrapping"));
            }
        }
        if fixed_integer(ty.code()) && !l.wrapping {
            let negative = value.starts_with('-');
            let code = ty.code();
            let signed = code <= I128;
            let width = 8 << if signed { code - I8 } else { code - U8 };
            let limit = if signed {
                (1_u128 << (width - 1)) - u128::from(!negative)
            } else if negative {
                0
            } else {
                u128::MAX >> (128 - width)
            };
            let fits = crate::literal::radix(value.strip_prefix('-').unwrap_or(value))
                .ok()
                .and_then(|(digits, base)| u128::from_str_radix(digits, base).ok())
                .is_some_and(|magnitude| magnitude <= limit);
            if !fits {
                return Err(Error::new(pos, format!("integer literal {value} overflows {}", ty.describe()))
                    .help("choose a wider type or use wrap(...) for intentional wrapping"));
            }
        }
        let real = match ty.code() {
            R32 => value.parse::<f32>().ok().map(f64::from),
            R64 => value.parse::<f64>().ok(),
            _ => None,
        };
        if let Some(real) = real {
            return Ok(l.value(
                REAL_LITERAL,
                [ctx.into(), real.to_bits().into(), 0.into()],
                "",
                ty,
            ));
        }
        let op = match ty.code() {
            STR => TEXT_LITERAL,
            BOOL => BOOL_LITERAL,
            CHAR => CHAR_LITERAL,
            INTEGER => INTEGER_LITERAL,
            code if fixed_integer(code) => FIXED_LITERAL,
            code if bounded_decimal(code) => BOUNDED_DECIMAL_LITERAL,
            _ => LITERAL,
        };
        Ok(l.value(op, [ctx.into(), 0.into(), 0.into()], value, ty))
    }

    fn default_value(&mut self, l: &mut Lower, env: &Scope, ty: &Ty, pos: Pos) -> Result<Value> {
        self.zero_value(l, env, ty, pos, &mut BTreeSet::new())
    }

    fn zero_value(
        &mut self,
        l: &mut Lower,
        env: &Scope,
        ty: &Ty,
        pos: Pos,
        active: &mut BTreeSet<String>,
    ) -> Result<Value> {
        match ty {
            Ty::Scalar(STR) => self.literal(l, env, ty.clone(), "", pos),
            Ty::Scalar(BOOL) => self.literal(l, env, ty.clone(), "false", pos),
            Ty::Scalar(CHAR) => self.literal(l, env, ty.clone(), "\0", pos),
            Ty::Scalar(code) if numeric(*code) => self.literal(l, env, ty.clone(), "0", pos),
            Ty::System(kind) => {
                let repr = kind.representation(self);
                let zero = self.zero_value(l, env, &repr, pos, active)?;
                Ok(Value::new(zero.arg, ty.clone()))
            }
            Ty::Array(elem, size) => {
                let zero = self.zero_value(l, env, elem, pos, active)?;
                let array = Ty::Array(Box::new(zero.ty), *size);
                let value = l.value(
                    EMPTY,
                    [
                        size.map_or(u64::MAX, |n| n as u64).into(),
                        zero.arg,
                        1.into(),
                    ],
                    "",
                    array.clone(),
                );
                Ok(Value::fresh(value.arg, array))
            }
            Ty::Record(name, args, known) => {
                if !active.insert(name.clone()) {
                    return Ok(Value::new(0, ty.clone()));
                }
                let mut object = l.value(OBJECT, [0.into(); 3], name, Ty::Void);
                let mut fields = known.clone().unwrap_or_default();
                if !name.is_empty() {
                    for (field, ty, optional) in self.fields(name, args, pos)? {
                        if !optional {
                            fields.entry(field).or_insert(ty);
                        }
                    }
                }
                for (field, ty) in &mut fields {
                    let zero = self.zero_value(l, env, ty, pos, active)?;
                    *ty = zero.ty;
                    object = l.value(FIELD_SET, [object.arg, zero.arg, 0.into()], field, Ty::Void);
                }
                active.remove(name);
                object.ty = Ty::Record(name.clone(), args.clone(), Some(fields));
                Ok(object)
            }
            _ => Ok(Value::new(0, ty.clone())),
        }
    }

    fn materialize(&mut self, job: &Job) -> Result<Ty> {
        if let Some((ty, _)) = self.lowered.get(&job.id) {
            return Ok(ty.clone());
        }
        if self.active.len() > 128 {
            return Err(Error::new(
                job.origin,
                "function specialization exceeds the recursion limit",
            ));
        }
        if !self.active.insert(job.id) {
            return Ok(job.result.clone());
        }
        let def = self.functions[job.definition].clone();
        let lowered = self.lower_function(job, &def);
        self.active.remove(&job.id);
        let (ty, function) = lowered.map_err(|err| {
            if !job.bindings.is_empty() {
                err.related(
                    job.origin,
                    format!("while instantiating {}", def.syntax.name),
                )
            } else {
                err
            }
        })?;
        self.lowered.insert(job.id, (ty.clone(), function));
        Ok(ty)
    }

    fn materialize_jobs(&mut self, cursor: &mut usize) -> Result<()> {
        while let Some(job) = self.jobs.get(*cursor).cloned() {
            if *cursor > 4096 {
                return Err(Error::new(job.origin, "too many function specializations"));
            }
            self.materialize(&job)?;
            *cursor += 1;
        }
        Ok(())
    }

    fn lower_function(&mut self, job: &Job, def: &Definition) -> Result<(Ty, ir::Function)> {
        let mut l = Lower::new(job.id, job.result.clone(), self.types.clone());
        if self.record_modules {
            l.function.module = def.scope.module.clone();
        }
        if let Some(import) = &def.syntax.foreign {
            l.function.foreign = Some(import.clone());
            for ty in &job.args {
                let slot = l.temp();
                l.function.args.push(slot);
                l.function.arg_types.push(type_id(&self.types, ty));
            }
            l.ending(End::Return(0.into()));
            return Ok((job.result.clone(), l.function));
        }
        let mut env = def.scope.clone();
        env.precision = job.precision;
        env.unsafe_allowed = false;
        env.vars.retain(|_, v| v.slot.global);
        for variable in env.vars.values_mut() {
            if variable.binding == Binding::Var {
                variable.ty = variable.ty.nominal();
            }
        }
        if def.global && env.module.is_empty() {
            env.funcs.extend(self.globals.funcs.clone());
        }
        env.concrete = job.bindings.clone();
        if def.syntax.params.iter().any(|p| p.default.is_some()) {
            let mut defaults = self.default_scope(def);
            defaults.precision = job.precision;
            defaults.concrete = job.bindings.clone();
            let mut check = Lower::new(job.id, Ty::Void, self.types.clone());
            check.probe = true;
            for (index, (p, ty)) in def.syntax.params.iter().zip(&job.args).enumerate() {
                if let Some(default) = &p.default {
                    let value = self.parameter_default(&mut check, &mut defaults, job.definition, index, default, Some(ty))?;
                    self.convert(&mut check, &defaults, value, ty, default.pos, false)?;
                }
                defaults.names.insert(p.name.clone(), NameSource::Value);
                defaults.default_args.insert(p.name.clone(), Value::new(0, ty.clone()));
            }
        }
        for (p, ty) in def.syntax.params.iter().zip(&job.args) {
            if p.name != "self" {
                self.binding_name(&p.name, &env, p.pos)?;
            }
            let slot = l.temp();
            l.function.args.push(slot);
            l.function.arg_types.push(type_id(&self.types, &ty));
            let warning = self.binding_warning(p.pos, &p.name, "parameter", p.name == "self");
            env.names.insert(p.name.clone(), NameSource::Value);
            env.vars.insert(
                p.name.clone(),
                Variable {
                    slot,
                    declared: Rc::new(OnceCell::from(ty.nominal())),
                    ty: ty.clone(),
                    expression_form: ExpressionForm::General,
                    binding: p.binding,
                    consumed: None,
                    borrowed_array: !p.moved && matches!(ty, Ty::Array(..)),
                    maybe_uninit: false,
                    deferred_init: false,
                    warning,
                },
            );
        }
        self.lower_block(&mut l, &mut env, &def.syntax.body, false)?;
        if l.result != Ty::Void && l.function.reaches(l.current) {
            return Err(Error::new(
                def.syntax.pos,
                format!(
                    "function {} can finish without returning a value",
                    def.syntax.name
                ),
            ));
        }
        if l.result == Ty::Void {
            l.ending(End::Return(0.into()));
        }
        let ty = l
            .return_shapes
            .into_iter()
            .reduce(|a, b| merge_type(&a, &b))
            .unwrap_or(l.result);
        Ok((ty, l.function))
    }
}

fn merge_type(a: &Ty, b: &Ty) -> Ty {
    match (a, b) {
        (Ty::Record(n, args, Some(a)), Ty::Record(_, _, Some(b))) => {
            let fields = a
                .iter()
                .filter_map(|(k, x)| b.get(k).map(|y| (k.clone(), merge_type(x, y))))
                .collect();
            Ty::Record(n.clone(), args.clone(), Some(fields))
        }
        (Ty::Array(a, n), Ty::Array(b, _)) => Ty::Array(Box::new(merge_type(a, b)), *n),
        (Ty::Multi(a), Ty::Multi(b)) => Ty::Multi(a.iter().zip(b).map(|(a, b)| merge_type(a, b)).collect()),
        _ if a == b => a.clone(),
        _ => a.nominal(),
    }
}

fn merge_scope(original: &mut Scope, branches: &[Scope]) {
    for (name, variable) in &mut original.vars {
        let mut states = branches.iter().map(|scope| {
            if let Some(v) = scope
                .vars
                .get(name)
                .filter(|v| v.slot == variable.slot)
                .or_else(|| scope.hidden.get(&variable.slot))
            {
                (&v.ty, v.consumed, v.maybe_uninit)
            } else {
                (&variable.ty, variable.consumed, true)
            }
        });
        if let Some((ty, consumed, uninit)) = states.next() {
            let mut merged = ty.clone();
            let mut any_consumption = consumed;
            let mut maybe_uninit = uninit;
            for (ty, consumed, uninit) in states {
                merged = merge_type(&merged, ty);
                any_consumption = any_consumption.or(consumed);
                maybe_uninit |= uninit;
            }
            variable.ty = merged;
            variable.consumed = any_consumption;
            variable.maybe_uninit = maybe_uninit;
        }
    }
}

fn consumed_error(name: &str, use_at: Pos, consumption: Consumption) -> Error {
    let (action, at, note) = match consumption {
        Consumption::Moved(at) => ("moved", at, "ownership moved here"),
        Consumption::Freed(at) => ("freed", at, "array freed here"),
    };
    Error::new(use_at, format!("{name} was {action}"))
        .related(at, note)
        .help("copy the value if the original binding is needed later")
}
