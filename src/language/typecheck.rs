use super::ast::*;
use std::collections::HashMap;

pub(super) fn type_of(
    e: &Expr,
    env: &HashMap<String, Ty>,
    functions: &[Function],
) -> Result<Ty, String> {
    match e {
        Expr::Num(_) => Ok(Ty::U32),
        Expr::Bool(_) => Ok(Ty::Bool),
        Expr::Not(e) => {
            if type_of(e, env, functions)? == Ty::Bool {
                Ok(Ty::Bool)
            } else {
                Err("! requires a boolean operand".into())
            }
        }
        Expr::Var(v) => match env.get(v) {
            Some(Ty::U32) => Ok(Ty::U32),
            Some(Ty::Bool) => Ok(Ty::Bool),
            Some(_) => Err(format!("array {v} must be indexed")),
            None => Err(format!("unknown variable {v}")),
        },
        Expr::Index(v, idx) | Expr::FinalIndex(v, idx) => {
            if !matches!(env.get(v), Some(Ty::Array(_))) {
                return Err(format!("{v} is not an array"));
            }
            if type_of(idx, env, functions)? != Ty::U32 {
                return Err("index must be u32".into());
            }
            Ok(Ty::U32)
        }
        Expr::Bin(op, a, b) => {
            let ta = type_of(a, env, functions)?;
            let tb = type_of(b, env, functions)?;
            match op.as_str() {
                "+" | "-" | "*" | "/" | "%" if ta == Ty::U32 && tb == Ty::U32 => Ok(Ty::U32),
                "<" | "<=" | ">" | ">=" if ta == Ty::U32 && tb == Ty::U32 => Ok(Ty::Bool),
                "==" | "!=" if ta == tb && ta != Ty::Array(0) => Ok(Ty::Bool),
                "&&" | "||" if ta == Ty::Bool && tb == Ty::Bool => Ok(Ty::Bool),
                _ => Err(format!("invalid operands for {op}")),
            }
        }
        Expr::If(c, a, b) => {
            let ct = type_of(c, env, functions)?;
            let at = type_of(a, env, functions)?;
            let bt = type_of(b, env, functions)?;
            if ct != Ty::Bool || at != bt {
                Err("if requires a boolean condition and branches of the same type".into())
            } else {
                Ok(at)
            }
        }
        Expr::Call(name, args) => {
            let f = functions
                .iter()
                .find(|f| f.name == *name)
                .ok_or_else(|| format!("unknown or forward/recursive function {name}"))?;
            if args.len() != f.params.len() {
                return Err(format!("incorrect argument count for {name}"));
            }
            for arg in args {
                if type_of(arg, env, functions)? != Ty::U32 {
                    return Err(format!("arguments to {name} must be u32"));
                }
            }
            Ok(Ty::U32)
        }
    }
}
