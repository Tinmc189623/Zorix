use crate::language::{Expr, Function, Program, Statement, Ty};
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

fn enc(
    e: &Expr,
    arrays: &HashMap<String, (String, usize)>,
    functions: &[Function],
) -> Result<Encoded, String> {
    enc_inner(e, arrays, functions, &mut 0)
}
fn enc_inner(
    e: &Expr,
    arrays: &HashMap<String, (String, usize)>,
    functions: &[Function],
    counter: &mut usize,
) -> Result<Encoded, String> {
    *counter += 1;
    if *counter > 4000 {
        return Err("verification expression limit exceeded".into());
    }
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
            let inner = enc_inner(inner, arrays, functions, counter)?;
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
            let idx = enc_inner(i, arrays, functions, counter)?;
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
            let a = enc_inner(a, arrays, functions, counter)?;
            let b = enc_inner(b, arrays, functions, counter)?;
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
            let c = enc_inner(c, arrays, functions, counter)?;
            let a = enc_inner(a, arrays, functions, counter)?;
            let b = enc_inner(b, arrays, functions, counter)?;
            Ok(Encoded {
                value: format!("(ite {} {} {})", c.value, a.value, b.value),
                safe: format!("(and {} (ite {} {} {}))", c.safe, c.value, a.safe, b.safe),
            })
        }
        Expr::Call(name, args) => {
            let f = functions
                .iter()
                .find(|f| f.name == *name)
                .ok_or("unknown function in verifier")?;
            let id = *counter;
            let args = args
                .iter()
                .map(|arg| enc_inner(arg, arrays, functions, counter))
                .collect::<Result<Vec<_>, _>>()?;
            let pre = enc_inner(&f.pre, &HashMap::new(), functions, counter)?;
            let body = enc_inner(&f.body, &HashMap::new(), functions, counter)?;
            let post = enc_inner(&f.post, &HashMap::new(), functions, counter)?;
            let capture = args
                .iter()
                .enumerate()
                .map(|(i, arg)| format!("(__call_{id}_{i} {})", arg.value))
                .collect::<Vec<_>>()
                .join(" ");
            let bind = f
                .params
                .iter()
                .enumerate()
                .map(|(i, param)| format!("(v_s_{} __call_{id}_{i})", param.name))
                .collect::<Vec<_>>()
                .join(" ");
            let scope = |s: &str| {
                if args.is_empty() {
                    s.to_string()
                } else {
                    format!("(let ({capture}) (let ({bind}) {s}))")
                }
            };
            let arg_safety = args
                .iter()
                .map(|arg| arg.safe.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let post_scope = |s: &str| scope(&format!("(let ((v_result {})) {s})", body.value));
            let result = Encoded {
                value: scope(&body.value),
                safe: format!(
                    "(and true {arg_safety} {} {} {} {} {})",
                    scope(&pre.safe),
                    scope(&pre.value),
                    scope(&body.safe),
                    post_scope(&post.safe),
                    post_scope(&post.value)
                ),
            };
            if result.safe.len() + result.value.len() > 200_000 {
                return Err("verification expression size limit exceeded".into());
            }
            Ok(result)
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
    let mut reachable = std::collections::HashSet::new();
    collect_calls(&p.pre, &mut reachable);
    collect_calls(&p.post, &mut reachable);
    collect_calls(&p.body, &mut reachable);
    for stmt in &p.statements {
        if let Statement::Let { value, .. } | Statement::Assign { value, .. } = stmt {
            collect_calls(value, &mut reachable);
        }
    }
    for f in p.functions.iter().rev() {
        if reachable.contains(&f.name) {
            collect_calls(&f.pre, &mut reachable);
            collect_calls(&f.post, &mut reachable);
            collect_calls(&f.body, &mut reachable);
        }
    }
    let mut obligations = Vec::new();
    for (i, f) in p.functions.iter().enumerate() {
        if !reachable.contains(&f.name) {
            continue;
        }
        let helper = Program {
            functions: p.functions[..i].to_vec(),
            params: f.params.clone(),
            pre: f.pre.clone(),
            post: f.post.clone(),
            statements: vec![],
            body: f.body.clone(),
        };
        let outcome = check_single(&helper, solver)?;
        for mut obligation in outcome.obligations {
            obligation.name = format!("function:{}:{}", f.name, obligation.name);
            obligations.push(obligation);
        }
        if !outcome.verified {
            return Ok(Outcome {
                verified: false,
                backend: "z3".into(),
                obligations,
            });
        }
    }
    let outcome = check_single(p, solver)?;
    obligations.extend(outcome.obligations);
    Ok(Outcome {
        verified: outcome.verified,
        backend: "z3".into(),
        obligations,
    })
}

fn collect_calls(e: &Expr, calls: &mut std::collections::HashSet<String>) {
    match e {
        Expr::Call(name, args) => {
            calls.insert(name.clone());
            for arg in args {
                collect_calls(arg, calls);
            }
        }
        Expr::Index(_, index) | Expr::Not(index) => collect_calls(index, calls),
        Expr::Bin(_, a, b) => {
            collect_calls(a, calls);
            collect_calls(b, calls);
        }
        Expr::If(c, a, b) => {
            collect_calls(c, calls);
            collect_calls(a, calls);
            collect_calls(b, calls);
        }
        Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => {}
    }
}

fn check_single(p: &Program, solver: &dyn Solver) -> Result<Outcome, String> {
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
    let pre = enc(&p.pre, &arrays, &p.functions)?;
    let ownership = crate::ownership::analyze(&p.params, &p.statements)?;
    let mut local_values: Vec<(String, Encoded, &'static str)> = Vec::new();
    for statement in &p.statements {
        if let Statement::Let { name, value, .. } | Statement::Assign { name, value } = statement {
            let encoded = enc(
                value,
                &ownership.let_arrays[local_values.len()],
                &p.functions,
            )?;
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
    let body = enc(&p.body, &ownership.live_arrays, &p.functions)?;
    let post = enc(&p.post, &arrays, &p.functions)?;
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
