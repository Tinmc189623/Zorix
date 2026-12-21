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
        println!("usage: zorix <ast|baseline|check|build|run> <source.zx> [--baseline path] [--output path] [--target host|x86_64-unknown-none] [--entry function|interrupt-callback] [--export-symbol name] [--verifier z3|native] [--experimental] [--allow-privileged] [--link-search path] [--link-lib library] [-- program arguments]");
        return Ok(());
    }
    if args.len() < 3 {
        return Err("usage: zorix <ast|baseline|check|build|run> <source.zx> [--baseline path] [--output path] [--verifier z3|native] [--experimental] [-- program arguments]".into());
    }
    let action = args[1].as_str();
    let options = cli::parse(action, &args[3..])?;
    let source = fs::read_to_string(&args[2]).map_err(|e| format!("cannot read source: {e}"))?;
    let program = parse(&source)?;
    let target = options.target.as_deref().unwrap_or("host");
    let entry = options.entry.as_deref().unwrap_or("function");
    if target != "host" && (!options.link_libs.is_empty() || !options.link_search.is_empty()) {
        return Err(
            "bare object linking is performed by the consumer; link options are not supported"
                .into(),
        );
    }
    if options.allow_privileged && (!options.experimental || program.intrinsics.is_empty()) {
        return Err(
            "--allow-privileged requires --experimental and privileged intrinsic declarations"
                .into(),
        );
    }
    if ["build", "run"].contains(&action)
        && !program.intrinsics.is_empty()
        && (!options.experimental || !options.allow_privileged)
    {
        return Err("privileged intrinsics require --experimental and --allow-privileged".into());
    }
    if (!options.link_libs.is_empty() || !options.link_search.is_empty())
        && (!options.experimental || program.externs.is_empty())
    {
        return Err("link options require external declarations and --experimental".into());
    }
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
                    &compiler::BuildOptions {
                        target,
                        entry,
                        export_symbol: options.export_symbol.as_deref(),
                        link_libs: &options.link_libs,
                        link_search: &options.link_search,
                    },
                )?;
            } else if action == "run" {
                let output = compiler::run(
                    &program,
                    verified,
                    Path::new(&args[2]),
                    Path::new(&baseline),
                    &options.program_args,
                    &options.link_libs,
                    &options.link_search,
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
                if verified {
                    "result applies to source-level contract only"
                } else {
                    "execution is unverified"
                },
                None,
                json!({"verification":detail, "execution":execution, "contract_digest":digest, "source_sha256":source_digest, "semantics":"zorix.subset.v9", "target":target, "artifact":if action == "build" && target != "host" {"relocatable_object"} else if action == "build" {"executable"} else {"none"}, "artifact_entry":if action == "build" && target != "host" { options.export_symbol.as_deref().unwrap_or(if entry == "interrupt-callback" {"zorix_interrupt_dispatch"} else {"zorix_entry"}) } else {"none"}, "artifact_status_symbol":if action == "build" && target != "host" { options.export_symbol.as_deref().map(|symbol| format!("ZORIX_VERIFICATION_STATUS_{symbol}")).unwrap_or_else(|| "ZORIX_VERIFICATION_STATUS".into()) } else {"none".into()}, "ownership_checked":true, "ownership_model":"affine-array-heap-raw-v5", "foreign_functions":if program.externs.is_empty() {"none"} else {"unverified"}, "privileged_intrinsics":if program.intrinsics.is_empty() {"none"} else {"unverified"}, "thread_execution":if program.statements.iter().any(|s| matches!(s, language::Statement::Spawn { .. })) {"unverified"} else {"none"}, "trusted":["parser, type checker and ownership checker", if backend == "native" {"native evaluator"} else {"verification condition generator and SMT solver"}, "Rust compiler and platform"], "machine_code_verified":false}),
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
