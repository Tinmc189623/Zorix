use crate::language::{Expr, Program, Statement, Ty};
use serde::Serialize;
use std::{
    collections::HashMap,
    io::Write,
    process::{Command, Stdio},
};
mod native;

#[derive(Serialize)]
pub struct Outcome {
    pub verified: bool,
    pub backend: String,
    pub obligations: Vec<Obligation>,
}
#[derive(Serialize)]
pub struct Obligation {
    name: String,
    status: String,
    counterexample: Option<String>,
}
struct Encoded {
    value: String,
    safe: String,
}

fn enc(e: &Expr, arrays: &HashMap<String, (String, usize)>) -> Result<Encoded, String> {
    let safe = |value: String| {
        Ok(Encoded {
            value,
            safe: "true".into(),
        })
    };
    match e {
        Expr::Num(n) => safe(n.to_string()),
        Expr::Bool(b) => safe(b.to_string()),
        Expr::Not(inner) => {
            let inner = enc(inner, arrays)?;
            Ok(Encoded {
                value: format!("(not {})", inner.value),
                safe: inner.safe,
            })
        }
        Expr::Var(v) => safe(if v == "result" {
            "v_result".into()
        } else {
            format!("v_s_{v}")
        }),
        Expr::Index(v, i) => {
            let idx = enc(i, arrays)?;
            let (origin, n) = arrays.get(v).ok_or("unknown array")?;
            let n = *n;
            let mut val = format!("v_a_{}_{}_{}", origin.len(), origin, n - 1);
            for k in (0..n - 1).rev() {
                val = format!(
                    "(ite (= {} {}) v_a_{}_{}_{} {})",
                    idx.value,
                    k,
                    origin.len(),
                    origin,
                    k,
                    val
                );
            }
            Ok(Encoded {
                value: val,
                safe: format!(
                    "(and {} (<= 0 {}) (< {} {}))",
                    idx.safe, idx.value, idx.value, n
                ),
            })
        }
        Expr::Bin(op, a, b) => {
            let a = enc(a, arrays)?;
            let b = enc(b, arrays)?;
            let value = match op.as_str() {
                "==" => format!("(= {} {})", a.value, b.value),
                "!=" => format!("(not (= {} {}))", a.value, b.value),
                "&&" => format!("(and {} {})", a.value, b.value),
                "||" => format!("(or {} {})", a.value, b.value),
                "/" => format!("(div {} {})", a.value, b.value),
                "%" => format!("(mod {} {})", a.value, b.value),
                _ => format!("({} {} {})", op, a.value, b.value),
            };
            let condition = match op.as_str() {
                "+" | "*" => format!("(<= {} 4294967295)", value),
                "-" => format!("(<= 0 {})", value),
                "/" | "%" => format!("(not (= {} 0))", b.value),
                _ => "true".into(),
            };
            let b_safe = match op.as_str() {
                "&&" => format!("(=> {} {})", a.value, b.safe),
                "||" => format!("(=> (not {}) {})", a.value, b.safe),
                _ => b.safe,
            };
            Ok(Encoded {
                value,
                safe: format!("(and {} {} {})", a.safe, b_safe, condition),
            })
        }
        Expr::If(c, a, b) => {
            let c = enc(c, arrays)?;
            let a = enc(a, arrays)?;
            let b = enc(b, arrays)?;
            Ok(Encoded {
                value: format!("(ite {} {} {})", c.value, a.value, b.value),
                safe: format!("(and {} (ite {} {} {}))", c.safe, c.value, a.safe, b.safe),
            })
        }
    }
}
trait Solver {
    fn query(&self, base: &str, assertion: &str, model: bool) -> Result<String, String>;
}

struct Z3Solver;

impl Solver for Z3Solver {
    fn query(&self, base: &str, assertion: &str, model: bool) -> Result<String, String> {
        let solver = std::env::var("ZORIX_Z3").unwrap_or_else(|_| "z3".into());
        let mut child = Command::new(solver)
            .args(["-in", "-smt2", "-T:5"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start Z3: {e}"))?;
        let script = format!(
            "{base}\n(assert {assertion})\n(check-sat)\n{}\n",
            if model { "(get-model)" } else { "" }
        );
        child
            .stdin
            .take()
            .ok_or("solver stdin unavailable")?
            .write_all(script.as_bytes())
            .map_err(|e| format!("solver input: {e}"))?;
        let result = child
            .wait_with_output()
            .map_err(|e| format!("solver execution: {e}"))?;
        let stdout = String::from_utf8(result.stdout).map_err(|e| e.to_string())?;
        if !result.status.success() {
            return Err(format!(
                "solver failed: {} {}",
                String::from_utf8_lossy(&result.stderr),
                stdout
            ));
        }
        Ok(stdout)
    }
}
pub fn check(p: &Program, backend: &str) -> Result<Outcome, String> {
    match backend {
        "z3" => check_with(p, &Z3Solver),
        "native" => native::check(p),
        _ => Err(format!("unknown verifier: {backend}")),
    }
}

fn check_with(p: &Program, solver: &dyn Solver) -> Result<Outcome, String> {
    let mut arrays = HashMap::new();
    let mut base = String::from("(set-logic ALL)\n(set-option :produce-models true)\n");
    for param in &p.params {
        let names = match param.ty {
            Ty::U32 => vec![format!("v_s_{}", param.name)],
            Ty::Array(n) => {
                arrays.insert(param.name.clone(), (param.name.clone(), n));
                (0..n)
                    .map(|i| format!("v_a_{}_{}_{}", param.name.len(), param.name, i))
                    .collect()
            }
            Ty::Bool => return Err("unsupported parameter type".into()),
        };
        for name in names {
            base.push_str(&format!(
                "(declare-const {name} Int)\n(assert (and (<= 0 {name}) (<= {name} 4294967295)))\n"
            ));
        }
    }
    let pre = enc(&p.pre, &arrays)?;
    let ownership = crate::ownership::analyze(&p.params, &p.statements)?;
    let mut local_values: Vec<(String, Encoded, &'static str)> = Vec::new();
    for statement in &p.statements {
        if let Statement::Let { name, value, .. } | Statement::Assign { name, value } = statement {
            let encoded = enc(value, &ownership.let_arrays[local_values.len()])?;
            let kind = if matches!(statement, Statement::Let { .. }) {
                "local_safety"
            } else {
                "assignment_safety"
            };
            local_values.push((name.clone(), encoded, kind));
        }
    }
    let scope = |expr: &str, count: usize| {
        local_values[..count]
            .iter()
            .rev()
            .fold(expr.to_string(), |inner, (name, value, _)| {
                format!("(let ((v_s_{name} {})) {inner})", value.value)
            })
    };
    let body = enc(&p.body, &ownership.live_arrays)?;
    let post = enc(&p.post, &arrays)?;
    let bind = |s: &str| format!("(let ((v_result {})) {})", body.value, s);
    let mut obligations = vec![
        (
            "precondition_safety".to_string(),
            format!("(not {})", pre.safe),
            "unsat",
        ),
        (
            "precondition_satisfiable".to_string(),
            format!("(and {} {})", pre.safe, pre.value),
            "sat",
        ),
    ];
    for (index, (name, value, kind)) in local_values.iter().enumerate() {
        obligations.push((
            format!("{kind}:{name}"),
            format!(
                "(and {} {} {})",
                pre.safe,
                pre.value,
                scope(&format!("(not {})", value.safe), index)
            ),
            "unsat",
        ));
    }
    obligations.extend([
        (
            "body_safety".to_string(),
            format!(
                "(and {} {} {})",
                pre.safe,
                pre.value,
                scope(&format!("(not {})", body.safe), local_values.len())
            ),
            "unsat",
        ),
        (
            "postcondition_safety".to_string(),
            format!(
                "(and {} {} {} (not {}))",
                pre.safe,
                pre.value,
                scope(&body.safe, local_values.len()),
                scope(&bind(&post.safe), local_values.len())
            ),
            "unsat",
        ),
        (
            "postcondition".to_string(),
            format!(
                "(and {} {} {} {} (not {}))",
                pre.safe,
                pre.value,
                scope(&body.safe, local_values.len()),
                scope(&bind(&post.safe), local_values.len()),
                scope(&bind(&post.value), local_values.len())
            ),
            "unsat",
        ),
    ]);
    let mut results = Vec::new();
    for (name, assertion, expected) in obligations {
        let output = solver.query(&base, &assertion, false)?;
        let first = output.lines().next().unwrap_or("").trim();
        if first != "sat" && first != "unsat" {
            return Err(format!("solver returned unknown for {name}: {output}"));
        }
        let passed = first == expected;
        let model = if !passed && first == "sat" {
            solver.query(&base, &assertion, true).ok()
        } else {
            None
        };
        results.push(Obligation {
            name,
            status: if passed {
                "proved".into()
            } else if first == "sat" {
                "counterexample".into()
            } else {
                "unsatisfiable_precondition".into()
            },
            counterexample: model,
        });
        if !passed {
            return Ok(Outcome {
                verified: false,
                backend: "z3".into(),
                obligations: results,
            });
        }
    }
    Ok(Outcome {
        verified: true,
        backend: "z3".into(),
        obligations: results,
    })
}
