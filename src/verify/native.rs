//! Deterministic evaluator for parameter-free programs only.
use super::{Obligation, Outcome};
use crate::language::{Expr, Program, Statement};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
enum Value {
    U32(u32),
    Bool(bool),
}

fn eval(expr: &Expr, env: &HashMap<String, Value>) -> Result<Value, String> {
    use Value::{Bool, U32};
    match expr {
        Expr::Num(n) => Ok(U32(*n)),
        Expr::Bool(b) => Ok(Bool(*b)),
        Expr::Var(name) => env
            .get(name)
            .copied()
            .ok_or_else(|| format!("unknown variable {name}")),
        Expr::Index(_, _) | Expr::FinalIndex(_, _) => {
            Err("native verifier does not support arrays".into())
        }
        Expr::Call(_, _) => Err("native verifier does not support function calls".into()),
        Expr::Not(inner) => match eval(inner, env)? {
            Bool(x) => Ok(Bool(!x)),
            _ => Err("expected bool".into()),
        },
        Expr::If(cond, yes, no) => match eval(cond, env)? {
            Bool(true) => eval(yes, env),
            Bool(false) => eval(no, env),
            _ => Err("expected bool".into()),
        },
        Expr::Bin(op, a, b) => {
            let a = eval(a, env)?;
            if op == "&&" && a == Bool(false) {
                return Ok(Bool(false));
            }
            if op == "||" && a == Bool(true) {
                return Ok(Bool(true));
            }
            let b = eval(b, env)?;
            match (op.as_str(), a, b) {
                ("+", U32(x), U32(y)) => x.checked_add(y).map(U32).ok_or("u32 overflow".into()),
                ("-", U32(x), U32(y)) => x.checked_sub(y).map(U32).ok_or("u32 underflow".into()),
                ("*", U32(x), U32(y)) => x.checked_mul(y).map(U32).ok_or("u32 overflow".into()),
                ("/", U32(x), U32(y)) => x.checked_div(y).map(U32).ok_or("division by zero".into()),
                ("%", U32(x), U32(y)) => {
                    x.checked_rem(y).map(U32).ok_or("remainder by zero".into())
                }
                ("<", U32(x), U32(y)) => Ok(Bool(x < y)),
                ("<=", U32(x), U32(y)) => Ok(Bool(x <= y)),
                (">", U32(x), U32(y)) => Ok(Bool(x > y)),
                (">=", U32(x), U32(y)) => Ok(Bool(x >= y)),
                ("==", x, y) => Ok(Bool(x == y)),
                ("!=", x, y) => Ok(Bool(x != y)),
                ("&&", Bool(x), Bool(y)) => Ok(Bool(x && y)),
                ("||", Bool(x), Bool(y)) => Ok(Bool(x || y)),
                _ => Err(format!("unsupported native operation {op}")),
            }
        }
    }
}

fn obligation(name: &str, status: &str, detail: Option<String>) -> Obligation {
    Obligation {
        name: name.into(),
        status: status.into(),
        counterexample: detail,
    }
}

pub(super) fn check(program: &Program) -> Result<Outcome, String> {
    if !program.functions.is_empty() {
        return Err("native verifier does not support user-defined functions".into());
    }
    if !program.params.is_empty() {
        return Err("native verifier supports only programs without parameters".into());
    }
    let mut env = HashMap::new();
    let mut obligations = Vec::new();
    macro_rules! evaluate {
        ($name:expr, $expr:expr) => {
            match eval($expr, &env) {
                Ok(value) => {
                    obligations.push(obligation($name, "proved", None));
                    value
                }
                Err(error) => {
                    obligations.push(obligation($name, "counterexample", Some(error)));
                    return Ok(Outcome {
                        verified: false,
                        backend: "native".into(),
                        obligations,
                    });
                }
            }
        };
    }
    let pre = evaluate!("precondition_safety", &program.pre);
    match pre {
        Value::Bool(true) => {
            obligations.push(obligation("precondition_satisfiable", "proved", None))
        }
        Value::Bool(false) => {
            obligations.push(obligation(
                "precondition_satisfiable",
                "unsatisfiable_precondition",
                None,
            ));
            return Ok(Outcome {
                verified: false,
                backend: "native".into(),
                obligations,
            });
        }
        _ => return Err("precondition is not boolean".into()),
    }
    for statement in &program.statements {
        match statement {
            Statement::Let { name, value, .. } => {
                let value = evaluate!(&format!("local_safety:{name}"), value);
                env.insert(name.clone(), value);
            }
            Statement::Assign { name, value } => {
                let value = evaluate!(&format!("assignment_safety:{name}"), value);
                env.insert(name.clone(), value);
            }
            _ => return Err("native verifier does not support ownership statements".into()),
        }
    }
    let result = evaluate!("body_safety", &program.body);
    env.insert("result".into(), result);
    let post = evaluate!("postcondition_safety", &program.post);
    match post {
        Value::Bool(true) => obligations.push(obligation("postcondition", "proved", None)),
        Value::Bool(false) => {
            obligations.push(obligation(
                "postcondition",
                "counterexample",
                Some("postcondition is false".into()),
            ));
            return Ok(Outcome {
                verified: false,
                backend: "native".into(),
                obligations,
            });
        }
        _ => return Err("postcondition is not boolean".into()),
    }
    Ok(Outcome {
        verified: true,
        backend: "native".into(),
        obligations,
    })
}
