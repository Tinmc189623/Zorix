mod ast;
mod codegen;
mod lexer;
mod parser;
mod typecheck;

pub use ast::{Expr, Function, Param, Program, Statement, Ty};
pub use codegen::emit_rust;
pub use parser::parse;
