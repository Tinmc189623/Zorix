//! Command-line options; arguments after `--` belong to the program.
#[derive(Default)]
pub struct Options {
    pub baseline: Option<String>,
    pub output: Option<String>,
    pub verifier: Option<String>,
    pub experimental: bool,
    pub program_args: Vec<String>,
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
        let target = match name {
            "--baseline" => &mut options.baseline,
            "--output" if action == "build" => &mut options.output,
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
    if let Some(backend) = options.verifier.as_deref() {
        if !["z3", "native"].contains(&backend) {
            return Err(format!("unknown or missing verifier: {backend}"));
        }
    }
    Ok(options)
}
