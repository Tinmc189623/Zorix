use serde::Serialize;

pub const MAX_DYNAMIC_LENGTH: usize = 32;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub enum Ty {
    U32,
    Bool,
    Array(usize),
}
#[derive(Clone, Debug, Serialize)]
pub struct Param {
    pub name: String,
    pub ty: Ty,
}
#[derive(Clone, Debug, Serialize)]
pub enum Expr {
    Num(u32),
    Bool(bool),
    Var(String),
    Index(String, Box<Expr>),
    FinalIndex(String, Box<Expr>),
    Not(Box<Expr>),
    Bin(String, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}
#[derive(Clone, Debug, Serialize)]
pub struct Function {
    pub name: String,
    pub params: Vec<Param>,
    pub pre: Expr,
    pub post: Expr,
    pub body: Expr,
}
#[derive(Clone, Debug, Serialize)]
pub struct ExternalFunction {
    pub name: String,
    pub params: Vec<Param>,
}
#[derive(Clone, Debug, Serialize)]
pub enum Statement {
    Spawn {
        name: String,
        call: Expr,
    },
    Join {
        name: String,
        thread: String,
        mutable: bool,
    },
    Alloc {
        name: String,
        length: Expr,
    },
    Free {
        name: String,
    },
    Heap {
        from: String,
        to: String,
    },
    Raw {
        from: String,
        to: String,
    },
    Move {
        from: String,
        to: String,
    },
    Borrow {
        from: String,
        to: String,
    },
    BorrowMut {
        from: String,
        to: String,
    },
    End {
        name: String,
    },
    Let {
        name: String,
        ty: Ty,
        value: Expr,
        mutable: bool,
    },
    Assign {
        name: String,
        value: Expr,
    },
    Store {
        name: String,
        index: Expr,
        value: Expr,
    },
}
#[derive(Clone, Debug, Serialize)]
pub struct Program {
    pub externs: Vec<ExternalFunction>,
    pub intrinsics: Vec<ExternalFunction>,
    pub functions: Vec<Function>,
    pub params: Vec<Param>,
    pub pre: Expr,
    pub post: Expr,
    pub statements: Vec<Statement>,
    pub body: Expr,
}
