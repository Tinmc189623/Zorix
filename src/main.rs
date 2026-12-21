mod cli;
mod compiler;
mod contract;
mod diagnostics;
mod language;
mod ownership;
mod verify;

use diagnostics::report;
use language::parse;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, process::ExitCode};

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() == 2 && args[1] == "--version" {
        println!("zorix {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.len() == 2 && ["--help", "-h"].contains(&args[1].as_str()) {
        println!("usage: zorix <ast|baseline|check|build|run> <source.zx> [--baseline path] [--output path] [--verifier z3|native] [--experimental] [-- program arguments]");
        return Ok(());
    }
    if args.len() < 3 {
        return Err("usage: zorix <ast|baseline|check|build|run> <source.zx> [--baseline path] [--output path] [--verifier z3|native] [--experimental] [-- program arguments]".into());
    }
    let action = args[1].as_str();
    let options = cli::parse(action, &args[3..])?;
    let source = fs::read_to_string(&args[2]).map_err(|e| format!("cannot read source: {e}"))?;
    let program = parse(&source)?;
    let digest = contract::fingerprint(&program)?;
    let source_digest = format!("{:x}", Sha256::digest(source.as_bytes()));
    let baseline = options
        .baseline
        .unwrap_or_else(|| format!("{}.baseline.json", args[2]));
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
            contract::accept(Path::new(&baseline), &digest)?;
            report(
                "accepted",
                "contract baseline created",
                None,
                json!({"baseline":baseline, "contract_digest":digest}),
            );
            Ok(())
        }
        "check" | "build" | "run" => {
            let experimental = options.experimental;
            let backend = options.verifier.as_deref().unwrap_or("z3");
            let verification = (|| -> Result<verify::Outcome, String> {
                contract::check(Path::new(&baseline), &digest)?;
                verify::check(&program, backend)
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
            let mut execution = None;
            if action == "build" {
                let output = options.output.as_deref().ok_or("build requires --output")?;
                compiler::build(
                    &program,
                    verified,
                    Path::new(&args[2]),
                    Path::new(&baseline),
                    Path::new(output),
                )?;
            } else if action == "run" {
                let output = compiler::run(
                    &program,
                    verified,
                    Path::new(&args[2]),
                    Path::new(&baseline),
                    &options.program_args,
                )?;
                let success = output.status.success();
                execution = Some(
                    json!({"exit_code":output.status.code(), "stdout":String::from_utf8_lossy(&output.stdout), "stderr":String::from_utf8_lossy(&output.stderr)}),
                );
                if !success {
                    report(
                        "execution_failed",
                        "program exited unsuccessfully",
                        None,
                        json!({"verification":detail, "execution":execution}),
                    );
                    return Err(String::new());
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
                json!({"verification":detail, "execution":execution, "contract_digest":digest, "source_sha256":source_digest, "semantics":"zorix.subset.v4", "ownership_checked":true, "ownership_model":"affine-array-exclusive-v3", "trusted":["parser, type checker and ownership checker", if backend == "native" {"native evaluator"} else {"verification condition generator and SMT solver"}, "Rust compiler and platform"], "machine_code_verified":false}),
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
