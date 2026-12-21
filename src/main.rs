mod language;
mod ownership;
mod verify;

use language::{parse, Program};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::Path,
    process::{Command, ExitCode},
};

fn fingerprint(p: &Program) -> Result<String, String> {
    let bytes = if p.functions.is_empty() {
        serde_json::to_vec(&(&p.params, &p.pre, &p.post))
    } else {
        let contracts: Vec<_> = p
            .functions
            .iter()
            .map(|f| (&f.name, &f.params, &f.pre, &f.post))
            .collect();
        serde_json::to_vec(&("zorix.contracts.v2", &p.params, &p.pre, &p.post, contracts))
    }
    .map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn report(status: &str, message: &str, p: Option<&Program>, extra: serde_json::Value) {
    println!(
        "{}",
        json!({"schema":"zorix.diagnostic.v1", "status":status, "message":message,
        "program":p, "details":extra})
    );
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        return Err("usage: zorix <ast|baseline|check|build> <source.zx> [--baseline path] [--output path] [--verifier z3|native] [--experimental]".into());
    }
    let action = args[1].as_str();
    let source = fs::read_to_string(&args[2]).map_err(|e| format!("cannot read source: {e}"))?;
    let program = parse(&source)?;
    let digest = fingerprint(&program)?;
    let source_digest = format!("{:x}", Sha256::digest(source.as_bytes()));
    let option = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let baseline = option("--baseline").unwrap_or_else(|| format!("{}.baseline.json", args[2]));
    match action {
        "ast" => {
            report(
                "ok",
                "parsed and type checked",
                Some(&program),
                json!({"contract_digest":digest}),
            );
            Ok(())
        }
        "baseline" => {
            if Path::new(&baseline).exists() {
                return Err("baseline already exists; choose a new path to explicitly accept a changed contract".into());
            }
            let data = json!({"schema":"zorix.baseline.v1", "contract_sha256":digest});
            let mut options = fs::OpenOptions::new();
            use std::io::Write;
            let mut file = options
                .write(true)
                .create_new(true)
                .open(&baseline)
                .map_err(|e| format!("cannot create baseline: {e}"))?;
            file.write_all(data.to_string().as_bytes())
                .map_err(|e| e.to_string())?;
            report(
                "accepted",
                "contract baseline created",
                None,
                json!({"baseline":baseline, "contract_digest":digest}),
            );
            Ok(())
        }
        "check" | "build" => {
            let experimental = args.iter().any(|a| a == "--experimental");
            if args.iter().any(|a| a == "--verifier") && option("--verifier").is_none() {
                return Err("missing --verifier value".into());
            }
            let backend = option("--verifier").unwrap_or_else(|| "z3".into());
            if !["z3", "native"].contains(&backend.as_str()) {
                return Err(format!("unknown or missing verifier: {backend}"));
            }
            let verification = (|| -> Result<verify::Outcome, String> {
                let data = fs::read_to_string(&baseline)
                    .map_err(|e| format!("baseline unavailable: {e}"))?;
                let v: serde_json::Value =
                    serde_json::from_str(&data).map_err(|e| format!("invalid baseline: {e}"))?;
                if v["schema"] != "zorix.baseline.v1" || v["contract_sha256"] != digest {
                    return Err("contract differs from accepted baseline".into());
                }
                verify::check(&program, &backend)
            })();
            let (verified, detail) = match verification {
                Ok(result) => (result.verified, json!(result)),
                Err(e) => (false, json!({"reason":e})),
            };
            if !verified && !experimental {
                report(
                    "unverified",
                    "verification did not succeed; build refused",
                    None,
                    detail,
                );
                return Err(String::new());
            }
            if action == "build" {
                let output = option("--output").ok_or("build requires --output")?;
                let generated = language::emit_rust(&program, verified)?;
                let tmp = format!("{output}.zorix-generated.rs");
                fs::write(&tmp, generated)
                    .map_err(|e| format!("cannot write generated Rust: {e}"))?;
                let status = Command::new("rustc")
                    .args([
                        "--crate-name",
                        "zorix_generated",
                        "--edition",
                        "2021",
                        &tmp,
                        "-o",
                        &output,
                    ])
                    .status()
                    .map_err(|e| format!("cannot run rustc: {e}"))?;
                if !status.success() {
                    return Err("rustc failed".into());
                }
            }
            report(
                if verified {
                    "verified"
                } else {
                    "experimental_unverified"
                },
                "result applies to source-level contract only",
                None,
                json!({"verification":detail, "contract_digest":digest, "source_sha256":source_digest, "semantics":"zorix.subset.v3", "ownership_checked":true, "ownership_model":"affine-array-exclusive-v2", "trusted":["parser, type checker and ownership checker", if backend == "native" {"native evaluator"} else {"verification condition generator and SMT solver"}, "Rust compiler and platform"], "machine_code_verified":false}),
            );
            Ok(())
        }
        _ => Err(format!("unknown command: {action}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if !e.is_empty() {
                let code = if e.starts_with("ownership:") {
                    "ZRX-OWNERSHIP"
                } else {
                    "ZRX-ERROR"
                };
                report("error", &e, None, json!({"code":code}));
            }
            ExitCode::FAILURE
        }
    }
}
