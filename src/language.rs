mod ast;
mod codegen;
mod lexer;
mod parser;
mod typecheck;

pub use ast::{Expr, Function, Param, Program, Statement, Ty, MAX_DYNAMIC_LENGTH};
pub use codegen::emit_rust;
pub use parser::parse;
