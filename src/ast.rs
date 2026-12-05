use crate::syntax::{Pos, TextLiteral};

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct TypeName {
    pub name: String,
    pub args: Vec<TypeName>,
    pub pointers: usize,
    pub dimensions: Vec<Option<usize>>,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub pos: Pos,
    pub kind: ExprKind,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Number(String),
    Text(TextLiteral),
    Char(char),
    Bool(bool),
    Null,
    Name(String),
    Group(Box<Expr>),
    LayoutType(TypeName, Option<Box<Expr>>),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Cast(Box<Expr>, TypeName),
    Call(Box<Expr>, Vec<Expr>),
    Field(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Slice(Box<Expr>, Box<Expr>, Box<Expr>),
    Array(Vec<Expr>),
    Multi(Vec<Expr>),
    Comprehension(Comprehension),
    Range(Box<Iter>),
    NamedArgument(String, Box<Expr>),
    EncodedPattern(Box<Expr>, String, Option<Box<Expr>>),
    Object(Vec<(String, Expr)>),
}

#[derive(Clone, Debug)]
pub struct Comprehension {
    pub name: String,
    pub iter: Box<Iter>,
    pub filter: Option<Box<Expr>>,
    pub value: Box<Expr>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Binding {
    Var,
    Val,
    Fin,
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub binding: Binding,
    pub moved: bool,
    pub ty: Option<TypeName>,
    pub targets: Vec<(String, Vec<Option<usize>>)>,
    pub value: Option<Expr>,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub pos: Pos,
    pub binding: Binding,
    pub moved: bool,
    pub ty: Option<TypeName>,
    pub name: String,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub pos: Pos,
    pub opt: bool,
    pub ty: TypeName,
    pub name: String,
    pub dimensions: Vec<Option<usize>>,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub pos: Pos,
    pub name: String,
    pub result: Option<TypeName>,
    pub params: Vec<Param>,
    pub body: Vec<Stmt>,
    pub foreign: Option<ForeignImport>,
}

#[derive(Clone, Debug)]
pub struct ForeignImport {
    pub source: ForeignSource,
    pub symbol: String,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub enum ForeignSource {
    Library(String),
    C(String),
}

#[derive(Clone, Debug)]
pub enum Iter {
    /// Array iteration, with an optional element type (`for int x in [...]`).
    Array(Expr, Option<TypeName>),
    Range {
        /// `for u64 i in [0, 10)` pins the counter type explicitly.
        ty: Option<TypeName>,
        left: Expr,
        right: RangeEnd,
        step: Option<Expr>,
        left_open: bool,
        right_open: bool,
    },
    Custom {
        counter: String,
        init: Box<Stmt>,
        cond: Expr,
        next: Box<Stmt>,
    },
}

#[derive(Clone, Debug)]
pub enum RangeEnd {
    Finite(Expr),
    Omitted,
    Infinity,
}

impl RangeEnd {
    pub fn expr(&self) -> Option<&Expr> {
        match self {
            RangeEnd::Finite(e) => Some(e),
            RangeEnd::Omitted | RangeEnd::Infinity => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub pos: Pos,
    pub kind: StmtKind,
}

#[derive(Clone, Debug)]
pub struct ExceptionHandler {
    pub ty: TypeName,
    pub name: Option<String>,
    pub body: Vec<Stmt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliKind {
    Argument,
    Option,
    Flag,
}

#[derive(Clone, Debug)]
pub struct CliField {
    pub pos: Pos,
    pub kind: CliKind,
    pub name: String,
    pub ty: Option<TypeName>,
    pub short: Option<char>,
    pub required: bool,
    pub default: Option<Expr>,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Decl(Decl),
    MultiDecl(Binding, Vec<String>, Expr),
    Cli(String, Vec<CliField>),
    Expr(Expr),
    Assign(Expr, String, Option<Expr>),
    If(Vec<(Expr, Vec<Stmt>)>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    For(String, Box<Iter>, Vec<Stmt>),
    ThreePartFor {
        init: Box<Stmt>,
        cond: Expr,
        next: Box<Stmt>,
        body: Vec<Stmt>,
    },
    Loop(Vec<Stmt>),
    Switch(Expr, Vec<(Vec<Expr>, Vec<Stmt>)>),
    Break(Option<String>),
    Skip(Option<String>),
    Goto(String),
    Label(String),
    JumpBlock(String, Vec<Stmt>),
    Try(Vec<Stmt>, Vec<ExceptionHandler>),
    Unsafe(Vec<Stmt>),
    Return(Option<Expr>),
    Function(Function),
    Structure(String, Vec<Field>),
    Impl(TypeName, Vec<Function>),
    Precision(u32, u32),
    TParam(String),
    Enum(String, Option<TypeName>, Vec<Expr>),
    Use(Vec<(Vec<String>, Option<String>)>),
    Macro(String, Vec<String>, Vec<Stmt>),
    Gui(GuiComponent),
    GuiCreate(GuiComponent, Option<Expr>, Option<Expr>),
}

#[derive(Clone, Debug)]
pub struct GuiComponent {
    pub pos: Pos,
    pub kind: String,
    /// Empty for an anonymous component, preserving the library encoding.
    pub name: String,
    pub members: Vec<GuiMember>,
}

#[derive(Clone, Debug)]
pub enum GuiMember {
    Child(GuiComponent),
    Property { name: String, values: Vec<Expr>, binding: bool },
    Event { name: String, parameters: Vec<String>, body: Vec<Stmt> },
    Build(Stmt),
}
