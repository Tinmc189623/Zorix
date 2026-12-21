//! Command-line options; arguments after `--` belong to the program.
#[derive(Default)]
pub struct Options {
    pub baseline: Option<String>,
    pub output: Option<String>,
    pub target: Option<String>,
    pub entry: Option<String>,
    pub export_symbol: Option<String>,
    pub verifier: Option<String>,
    pub experimental: bool,
    pub allow_privileged: bool,
    pub program_args: Vec<String>,
    pub link_libs: Vec<String>,
    pub link_search: Vec<String>,
}

pub fn parse(action: &str, args: &[String]) -> Result<Options, String> {
    if !["ast", "baseline", "check", "build", "run"].contains(&action) {
        return Err(format!("unknown command: {action}"));
    }
    let mut options = Options::default();
    let mut i = 0;
    while i < args.len() {
        let name = args[i].as_str();
        if name == "--" {
            if action != "run" {
                return Err("program arguments are only supported by run".into());
            }
            options.program_args = args[i + 1..].to_vec();
            break;
        }
        if name == "--experimental" {
            if !["check", "build", "run"].contains(&action) || options.experimental {
                return Err("invalid or duplicate --experimental".into());
            }
            options.experimental = true;
            i += 1;
            continue;
        }
        if name == "--allow-privileged" {
            if !["build", "run"].contains(&action) || options.allow_privileged {
                return Err("invalid or duplicate --allow-privileged".into());
            }
            options.allow_privileged = true;
            i += 1;
            continue;
        }
        if name == "--link-lib" || name == "--link-search" {
            if !["build", "run"].contains(&action) {
                return Err(format!("{name} is only supported by build and run"));
            }
            let value = args
                .get(i + 1)
                .filter(|v| !v.starts_with("--") && !v.is_empty())
                .ok_or_else(|| format!("missing {name} value"))?;
            if name == "--link-lib" {
                let lib = value
                    .strip_prefix("static=")
                    .or_else(|| value.strip_prefix("dylib="))
                    .unwrap_or(value);
                if lib.is_empty()
                    || !lib
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    return Err("invalid library name".into());
                }
                options.link_libs.push(value.clone());
                if options.link_libs.len() > 32 {
                    return Err("at most 32 link libraries are supported".into());
                }
            } else {
                options.link_search.push(value.clone());
                if options.link_search.len() > 32 {
                    return Err("at most 32 link search paths are supported".into());
                }
            }
            i += 2;
            continue;
        }
        let target = match name {
            "--baseline" => &mut options.baseline,
            "--output" if action == "build" => &mut options.output,
            "--target" if action == "build" => &mut options.target,
            "--entry" if action == "build" => &mut options.entry,
            "--export-symbol" if action == "build" => &mut options.export_symbol,
            "--verifier" if ["check", "build", "run"].contains(&action) => &mut options.verifier,
            _ => return Err(format!("unknown or unsupported option: {name}")),
        };
        if target.is_some() {
            return Err(format!("duplicate option: {name}"));
        }
        let value = args
            .get(i + 1)
            .filter(|value| !value.starts_with("--") && !value.is_empty())
            .ok_or_else(|| format!("missing {name} value"))?;
        *target = Some(value.clone());
        i += 2;
    }
    if action == "build" && options.output.is_none() {
        return Err("build requires --output".into());
    }
    if let Some(target) = options.target.as_deref() {
        if !["host", "x86_64-unknown-none"].contains(&target) {
            return Err(format!("unsupported target: {target}"));
        }
    }
    if let Some(entry) = options.entry.as_deref() {
        if !["function", "interrupt-callback"].contains(&entry) {
            return Err(format!("unsupported entry: {entry}"));
        }
        if options.target.as_deref() != Some("x86_64-unknown-none") {
            return Err("--entry requires target x86_64-unknown-none".into());
        }
    }
    if let Some(symbol) = options.export_symbol.as_deref() {
        if options.target.as_deref() != Some("x86_64-unknown-none") {
            return Err("--export-symbol requires target x86_64-unknown-none".into());
        }
        if !crate::language::valid_export_symbol(symbol) {
            return Err("invalid bare export symbol".into());
        }
    }
    if let Some(backend) = options.verifier.as_deref() {
        if !["z3", "native"].contains(&backend) {
            return Err(format!("unknown or missing verifier: {backend}"));
        }
    }
    Ok(options)
}
