//! Executable generation and execution through the current Rust backend.
use crate::language::{self, Program};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

pub struct BuildOptions<'a> {
    pub target: &'a str,
    pub entry: &'a str,
    pub export_symbol: Option<&'a str>,
    pub link_libs: &'a [String],
    pub link_search: &'a [String],
}

struct WorkDir(PathBuf);

impl WorkDir {
    fn create(parent: &Path) -> Result<Self, String> {
        for _ in 0..100 {
            let number = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".zorix-build-{}-{number}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("cannot create build workspace: {e}")),
            }
        }
        Err("cannot allocate a unique build workspace".into())
    }

    fn executable(&self) -> PathBuf {
        self.0.join(if cfg!(windows) {
            "program.exe"
        } else {
            "program"
        })
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        // Only remove names created by this compiler, never recursively delete a directory.
        for name in [
            "generated.rs",
            "program",
            "program.exe",
            "program.pdb",
            "run",
            "run.exe",
        ] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn resolved(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        return fs::canonicalize(path)
            .map_err(|e| format!("cannot resolve {}: {e}", path.display()));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path.file_name().ok_or("output must name a file")?;
    Ok(fs::canonicalize(parent)
        .map_err(|e| format!("cannot resolve output directory: {e}"))?
        .join(name))
}

pub fn build(
    program: &Program,
    verified: bool,
    source: &Path,
    baseline: &Path,
    output: &Path,
    options: &BuildOptions<'_>,
) -> Result<(), String> {
    if fs::symlink_metadata(output).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err("output must not be a symbolic link".into());
    }
    let destination = resolved(output)?;
    if output.is_dir() {
        return Err("output must be a file, not a directory".into());
    }
    if destination == resolved(source)? || resolved(baseline).is_ok_and(|path| destination == path)
    {
        return Err("output must not overwrite the source or contract baseline".into());
    }
    let parent = destination
        .parent()
        .ok_or("output has no parent directory")?;
    let work = WorkDir::create(parent)?;
    let generated_path = work.0.join("generated.rs");
    let generated = if options.target == "x86_64-unknown-none" {
        language::emit_bare(program, verified, options.entry, options.export_symbol)?
    } else {
        language::emit_rust(program, verified)?
    };
    fs::write(&generated_path, generated)
        .map_err(|e| format!("cannot write generated Rust: {e}"))?;
    let executable = work.executable();
    let rustc = std::env::var_os("ZORIX_RUSTC").unwrap_or_else(|| "rustc".into());
    let mut command = Command::new(rustc);
    command.args(["--crate-name", "zorix_generated", "--edition", "2021"]);
    if options.target == "x86_64-unknown-none" {
        command.args([
            "--target",
            options.target,
            "--crate-type",
            "lib",
            "--emit=obj",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "-C",
            "relocation-model=pic",
            "-C",
            "no-redzone=yes",
        ]);
    }
    for path in options.link_search {
        command.arg("-L").arg(format!("native={path}"));
    }
    for lib in options.link_libs {
        command.arg("-l").arg(lib);
    }
    let result = command
        .arg(&generated_path)
        .arg("-o")
        .arg(&executable)
        .output()
        .map_err(|e| format!("cannot run rustc: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "rustc failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    fs::rename(&executable, &destination).map_err(|e| format!("cannot publish executable: {e}"))?;
    Ok(())
}

pub fn run(
    program: &Program,
    verified: bool,
    source: &Path,
    baseline: &Path,
    args: &[String],
    link_libs: &[String],
    link_search: &[String],
) -> Result<Output, String> {
    let work = WorkDir::create(&std::env::temp_dir())?;
    let executable = work.0.join(if cfg!(windows) { "run.exe" } else { "run" });
    build(
        program,
        verified,
        source,
        baseline,
        &executable,
        &BuildOptions {
            target: "host",
            entry: "function",
            export_symbol: None,
            link_libs,
            link_search,
        },
    )?;
    Command::new(&executable)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run executable: {e}"))
}
