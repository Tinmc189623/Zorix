use crate::language::{Expr, Function, Program, Statement, Ty, MAX_DYNAMIC_LENGTH};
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
    current: bool,
) -> Result<Encoded, String> {
    enc_inner(e, arrays, functions, current, &mut 0)
}
fn enc_inner(
    e: &Expr,
    arrays: &HashMap<String, (String, usize)>,
    functions: &[Function],
    current: bool,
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
            let inner = enc_inner(inner, arrays, functions, current, counter)?;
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
        Expr::Index(v, i) | Expr::FinalIndex(v, i) => {
            let idx = enc_inner(i, arrays, functions, current, counter)?;
            let (origin, n) = arrays.get(v).ok_or("unknown array")?;
            let bound = if *n == 0 {
                format!("v_len_{origin}")
            } else {
                n.to_string()
            };
            let n = if *n == 0 { MAX_DYNAMIC_LENGTH } else { *n };
            let prefix = if current || matches!(e, Expr::FinalIndex(..)) {
                "v_c"
            } else {
                "v_a"
            };
            let mut val = format!("{prefix}_{}_{}_{}", origin.len(), origin, n - 1);
            for k in (0..n - 1).rev() {
                val = format!(
                    "(ite (= {} {}) {prefix}_{}_{}_{} {})",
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
                    idx.safe, idx.value, idx.value, bound
                ),
            })
        }
        Expr::Bin(op, a, b) => {
            let a = enc_inner(a, arrays, functions, current, counter)?;
            let b = enc_inner(b, arrays, functions, current, counter)?;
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
            let c = enc_inner(c, arrays, functions, current, counter)?;
            let a = enc_inner(a, arrays, functions, current, counter)?;
            let b = enc_inner(b, arrays, functions, current, counter)?;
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
                .map(|arg| enc_inner(arg, arrays, functions, current, counter))
                .collect::<Result<Vec<_>, _>>()?;
            let pre = enc_inner(&f.pre, &HashMap::new(), functions, current, counter)?;
            let body = enc_inner(&f.body, &HashMap::new(), functions, current, counter)?;
            let post = enc_inner(&f.post, &HashMap::new(), functions, current, counter)?;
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
    if !p.intrinsics.is_empty() {
        return Err(
            "privileged hardware operations are not verified; use explicit experimental mode"
                .into(),
        );
    }
    if !p.externs.is_empty() {
        return Err("external functions are not verified; use explicit experimental mode".into());
    }
    if p.statements
        .iter()
        .any(|s| matches!(s, Statement::Spawn { .. } | Statement::Join { .. }))
    {
        return Err("thread execution is not verified; use explicit experimental mode".into());
    }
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
        } else if let Statement::Store { index, value, .. } = stmt {
            collect_calls(index, &mut reachable);
            collect_calls(value, &mut reachable);
        } else if let Statement::Alloc { length, .. } = stmt {
            collect_calls(length, &mut reachable);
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
            externs: vec![],
            intrinsics: vec![],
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
        Expr::Index(_, index) | Expr::FinalIndex(_, index) | Expr::Not(index) => {
            collect_calls(index, calls)
        }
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
    let pre = enc(&p.pre, &arrays, &p.functions, false)?;
    let ownership = crate::ownership::analyze(&p.params, &p.statements)?;
    enum Step {
        Alloc {
            name: String,
            length: Encoded,
        },
        Scalar {
            name: String,
            value: Encoded,
            kind: &'static str,
        },
        Store {
            name: String,
            origin: String,
            len: usize,
            index: Encoded,
            value: Encoded,
        },
    }
    let mut steps: Vec<Step> = Vec::new();
    for statement in &p.statements {
        if let Statement::Alloc { name, length } = statement {
            steps.push(Step::Alloc {
                name: name.clone(),
                length: enc(
                    length,
                    &ownership.let_arrays[steps.len()],
                    &p.functions,
                    true,
                )?,
            });
        } else if let Statement::Let { name, value, .. } | Statement::Assign { name, value } =
            statement
        {
            let encoded = enc(
                value,
                &ownership.let_arrays[steps.len()],
                &p.functions,
                true,
            )?;
            let kind = if matches!(statement, Statement::Let { .. }) {
                "local_safety"
            } else {
                "assignment_safety"
            };
            steps.push(Step::Scalar {
                name: name.clone(),
                value: encoded,
                kind,
            });
        } else if let Statement::Store { name, index, value } = statement {
            let aliases = &ownership.let_arrays[steps.len()];
            let (origin, len) = aliases.get(name).ok_or("unknown array in store")?;
            steps.push(Step::Store {
                name: name.clone(),
                origin: origin.clone(),
                len: *len,
                index: enc(index, aliases, &p.functions, true)?,
                value: enc(value, aliases, &p.functions, true)?,
            });
        }
    }
    let scope = |expr: &str, count: usize| {
        let inner = steps[..count]
            .iter()
            .enumerate()
            .rev()
            .fold(expr.to_string(), |inner, (n, step)| match step {
                Step::Alloc { name, length } => {
                    let cells = (0..MAX_DYNAMIC_LENGTH).map(|i| format!("(v_c_{}_{}_{} 0)", name.len(), name, i)).collect::<Vec<_>>().join(" ");
                    format!("(let ((v_len_{name} {}) {cells}) {inner})", length.value)
                }
                Step::Scalar { name, value, .. } => format!("(let ((v_s_{name} {})) {inner})", value.value),
                Step::Store { origin, len, index, value, .. } => {
                    let updates = (0..if *len == 0 { MAX_DYNAMIC_LENGTH } else { *len }).map(|i| {
                        let symbol = format!("v_c_{}_{}_{}", origin.len(), origin, i);
                        format!("({symbol} (ite (= __store_idx_{n} {i}) __store_value_{n} {symbol}))")
                    }).collect::<Vec<_>>().join(" ");
                    format!("(let ((__store_idx_{n} {}) (__store_value_{n} {})) (let ({updates}) {inner}))", index.value, value.value)
                }
            });
        let initial = p
            .params
            .iter()
            .filter_map(|param| match param.ty {
                Ty::Array(len) => Some(
                    (0..len)
                        .map(|i| {
                            format!(
                                "(v_c_{}_{}_{} v_a_{}_{}_{})",
                                param.name.len(),
                                param.name,
                                i,
                                param.name.len(),
                                param.name,
                                i
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        if initial.is_empty() {
            inner
        } else {
            format!("(let ({initial}) {inner})")
        }
    };
    let body = enc(&p.body, &ownership.live_arrays, &p.functions, true)?;
    let post = enc(&p.post, &arrays, &p.functions, false)?;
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
    for (index, step) in steps.iter().enumerate() {
        let (name, safety) = match step {
            Step::Alloc { name, length } => (
                format!("allocation_safety:{name}"),
                format!(
                    "(and {} (<= 0 {}) (<= {} {}))",
                    length.safe, length.value, length.value, MAX_DYNAMIC_LENGTH
                ),
            ),
            Step::Scalar { name, value, kind } => (format!("{kind}:{name}"), value.safe.clone()),
            Step::Store {
                name,
                origin,
                len,
                index,
                value,
                ..
            } => (
                format!("store_safety:{name}"),
                format!(
                    "(and {} {} (<= 0 {}) (< {} {}))",
                    index.safe,
                    value.safe,
                    index.value,
                    index.value,
                    if *len == 0 {
                        format!("v_len_{origin}")
                    } else {
                        len.to_string()
                    }
                ),
            ),
        };
        obligations.push((
            name,
            format!(
                "(and {} {} {})",
                pre.safe,
                pre.value,
                scope(&format!("(not {safety})"), index)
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
                scope(&format!("(not {})", body.safe), steps.len())
            ),
            "unsat",
        ),
        (
            "postcondition_safety".to_string(),
            format!(
                "(and {} {} {} (not {}))",
                pre.safe,
                pre.value,
                scope(&body.safe, steps.len()),
                scope(&bind(&post.safe), steps.len())
            ),
            "unsat",
        ),
        (
            "postcondition".to_string(),
            format!(
                "(and {} {} {} {} (not {}))",
                pre.safe,
                pre.value,
                scope(&body.safe, steps.len()),
                scope(&bind(&post.safe), steps.len()),
                scope(&bind(&post.value), steps.len())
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
