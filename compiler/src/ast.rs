use crate::types::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
}

impl Span {
    pub fn new(line: usize, col: usize, end_line: usize, end_col: usize) -> Self {
        Self {
            line,
            col,
            end_line,
            end_col,
        }
    }

    pub fn join(a: Span, b: Span) -> Span {
        Span {
            line: a.line,
            col: a.col,
            end_line: b.end_line,
            end_col: b.end_col,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Item {
    Import(ImportItem),
    Fn(FnItem),
    Struct(StructItem),
    Enum(EnumItem),
    Test(TestItem),
}

#[derive(Debug, Clone)]
pub struct ImportItem {
    pub path: String,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Type,
    pub mut_: bool,
    pub line: usize,
    pub col: usize,
    pub start_col: usize,
}

#[derive(Debug, Clone)]
pub struct FnItem {
    pub name: String,
    pub params: Vec<Param>,
    pub ret: Type,
    pub throws: bool,
    pub body: Vec<Stmt>,
    pub span: Span,
    pub file: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StructItem {
    pub name: String,
    pub fields: Vec<(String, Type)>,
    pub span: Span,
    pub file: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EnumItem {
    pub name: String,
    pub variants: Vec<(String, Vec<Type>)>,
    pub span: Span,
    pub file: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TestItem {
    pub name: String,
    pub body: Vec<Stmt>,
    pub span: Span,
    pub file: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Let {
        name: String,
        mut_: bool,
        ann: Option<Type>,
        expr: Expr,
        name_line: usize,
        name_col: usize,
    },
    Assign {
        target: Expr,
        expr: Expr,
    },
    ExprStmt(Expr),
    If {
        cond: Expr,
        then: Vec<Stmt>,
        els: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    For {
        var: String,
        var_line: usize,
        var_col: usize,
        iter: Expr,
        body: Vec<Stmt>,
    },
    Return(Option<Expr>),
    Throw(Expr),
    Break,
    Continue,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum MatchPat {
    Wild {
        line: usize,
        col: usize,
    },
    Variant {
        enum_name: String,
        variant: String,
        binds: Vec<(String, usize, usize)>,
        line: usize,
        col: usize,
    },
}

#[derive(Debug, Clone)]
pub enum MatchBody {
    Expr(Expr),
    Block(Vec<Stmt>),
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Float(String),
    Str(String),
    Bool(bool),
    Ident(String),
    ListLit(Vec<Expr>),
    Ctor {
        ty: Type,
        init: Option<Box<Expr>>,
    },
    StructLit {
        name: String,
        fields: Vec<(String, Expr, usize, usize)>,
    },
    Match {
        subject: Box<Expr>,
        arms: Vec<(MatchPat, MatchBody)>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    Method {
        recv: Box<Expr>,
        name: String,
        name_span: Span,
        args: Vec<Expr>,
    },
    Field {
        base: Box<Expr>,
        name: String,
        name_span: Span,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    Bin {
        op: String,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Un {
        op: String,
        expr: Box<Expr>,
    },
    Try {
        expr: Box<Expr>,
        kw_span: Span,
    },
    Catch {
        expr: Box<Expr>,
        errname: String,
        err_line: usize,
        err_col: usize,
        fallback: Box<Expr>,
    },
    Spawn {
        body: Vec<Stmt>,
    },
}
