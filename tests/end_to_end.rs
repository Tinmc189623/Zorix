use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Case {
    dir: PathBuf,
    exe: PathBuf,
}
impl Case {
    fn new(source: &str) -> Self {
        let dir = env::temp_dir().join(format!(
            "zorix-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("main.zx"), source).unwrap();
        Self {
            dir,
            exe: PathBuf::from(env!("CARGO_BIN_EXE_zorix")),
        }
    }
    fn run(&self, args: &[&str]) -> (bool, String) {
        let output = Command::new(&self.exe)
            .current_dir(&self.dir)
            .args(args)
            .output()
            .unwrap();
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).to_string(),
        )
    }
    fn accept(&self) {
        let (ok, out) = self.run(&["baseline", "main.zx"]);
        assert!(ok, "{out}");
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn solver_available() -> bool {
    let solver = env::var("ZORIX_Z3").unwrap_or_else(|_| "z3".into());
    Command::new(solver)
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}
const GOOD: &str = "fn main(i: u32, a: [u32; 3]) -> u32 requires { i < 3 } ensures { result == a[i] } { return a[i]; }";

#[test]
fn bare_target_emits_verified_x86_64_relocatable_object() {
    let c = Case::new("fn inc(x: u32) -> u32 requires { x < 100 } ensures { result == x + 1 } { return x + 1; } fn main(x: u32) -> u32 requires { x < 100 } ensures { result == x + 1 } { let y: u32 = inc(x); return y; }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--target",
        "x86_64-unknown-none",
        "--output",
        "program.o",
    ]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["status"], "verified");
    assert_eq!(report["details"]["artifact"], "relocatable_object");
    assert_eq!(report["details"]["target"], "x86_64-unknown-none");
    let bytes = fs::read(c.dir.join("program.o")).unwrap();
    assert_eq!(&bytes[..6], b"\x7fELF\x02\x01");
    assert_eq!(&bytes[16..20], &[1, 0, 62, 0]);
    assert!(bytes
        .windows(b"zorix_entry".len())
        .any(|w| w == b"zorix_entry"));
    assert!(bytes
        .windows(b"ZORIX_VERIFICATION_STATUS".len())
        .any(|w| w == b"ZORIX_VERIFICATION_STATUS"));
}

#[test]
fn bare_custom_export_names_are_validated_and_reported() {
    let c =
        Case::new("fn main(x: u32) -> u32 requires { true } ensures { result == x } { return x; }");
    c.accept();
    for invalid in [
        "9name",
        "bad-name",
        "__internal",
        "ZORIX_VERIFICATION_STATUS",
    ] {
        let (ok, out) = c.run(&[
            "build",
            "main.zx",
            "--target",
            "x86_64-unknown-none",
            "--export-symbol",
            invalid,
            "--output",
            "bad.o",
        ]);
        assert!(!ok && out.contains("invalid bare export symbol"), "{out}");
    }
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--export-symbol",
        "valid",
        "--output",
        "bad.o",
    ]);
    assert!(!ok && out.contains("requires target"), "{out}");
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--target",
        "x86_64-unknown-none",
        "--export-symbol",
        "fn",
        "--output",
        "keyword.o",
    ]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["details"]["artifact_entry"], "fn");
    assert_eq!(
        report["details"]["artifact_status_symbol"],
        "ZORIX_VERIFICATION_STATUS_fn"
    );
}

#[test]
fn bare_custom_export_rejects_foreign_symbol_collision() {
    let c = Case::new("extern fn device_read(x: u32) -> u32; fn main(x: u32) -> u32 requires { true } ensures { true } { return device_read(x); }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--target",
        "x86_64-unknown-none",
        "--export-symbol",
        "device_read",
        "--output",
        "bad.o",
    ]);
    assert!(
        !ok && out.contains("external symbol conflicts with a bare target export"),
        "{out}"
    );
    assert!(!c.dir.join("bad.o").exists());
}

#[cfg(all(unix, target_arch = "x86_64"))]
#[test]
fn separately_named_bare_objects_link_and_keep_independent_status() {
    let c =
        Case::new("fn main(v: u32) -> u32 requires { true } ensures { result == v } { return v; }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--target",
        "x86_64-unknown-none",
        "--entry",
        "interrupt-callback",
        "--output",
        "irq.o",
    ]);
    assert!(ok, "{out}");
    fs::write(c.dir.join("mmio.zx"), "intrinsic fn mmio_read32(lo: u32, hi: u32) -> u32; fn main(lo: u32, hi: u32) -> u32 requires { true } ensures { true } { return mmio_read32(lo, hi); }").unwrap();
    assert!(c.run(&["baseline", "mmio.zx"]).0);
    let (ok, out) = c.run(&[
        "build",
        "mmio.zx",
        "--experimental",
        "--allow-privileged",
        "--target",
        "x86_64-unknown-none",
        "--export-symbol",
        "zorix_mmio_probe",
        "--output",
        "mmio.o",
    ]);
    assert!(ok && out.contains("experimental_unverified"), "{out}");
    fs::write(c.dir.join("caller.c"), "#include <stdint.h>\nextern uint32_t zorix_interrupt_dispatch(uint32_t);\nextern uint32_t zorix_mmio_probe(uint32_t,uint32_t);\nextern const uint8_t ZORIX_VERIFICATION_STATUS;\nextern const uint8_t ZORIX_VERIFICATION_STATUS_zorix_mmio_probe;\nint main(void) { uint32_t x=123; uintptr_t p=(uintptr_t)&x; return zorix_interrupt_dispatch(3)==3 && zorix_mmio_probe((uint32_t)p,(uint32_t)(p>>32))==123 && ZORIX_VERIFICATION_STATUS==1 && ZORIX_VERIFICATION_STATUS_zorix_mmio_probe==0 ? 0 : 1; }\n").unwrap();
    let link = Command::new("cc")
        .current_dir(&c.dir)
        .args(["caller.c", "irq.o", "mmio.o", "-o", "caller"])
        .output()
        .unwrap();
    assert!(
        link.status.success(),
        "{}",
        String::from_utf8_lossy(&link.stderr)
    );
    assert!(Command::new(c.dir.join("caller"))
        .status()
        .unwrap()
        .success());
}

#[test]
fn bare_target_rejects_unsupported_programs_and_preserves_output() {
    let c = Case::new(
        "fn main(a: [u32; 2]) -> u32 requires { true } ensures { true } { return a[0]; }",
    );
    c.accept();
    fs::write(c.dir.join("program.o"), b"preserve").unwrap();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--target",
        "x86_64-unknown-none",
        "--output",
        "program.o",
    ]);
    assert!(
        !ok && out.contains("bare target supports only u32 parameters"),
        "{out}"
    );
    assert_eq!(fs::read(c.dir.join("program.o")).unwrap(), b"preserve");
    assert!(
        !c.run(&["run", "main.zx", "--target", "x86_64-unknown-none"])
            .0
    );
    assert!(
        !c.run(&["build", "main.zx", "--target", "unknown", "--output", "other.o"])
            .0
    );
}

#[cfg(target_arch = "x86_64")]
#[test]
fn bare_target_compiles_privileged_intrinsics_without_executing_them() {
    let c = Case::new("intrinsic fn mmio_read32(low: u32, high: u32) -> u32; intrinsic fn irq_save_disable() -> u32; fn main(low: u32, high: u32) -> u32 requires { true } ensures { true } { return if low == 0 { irq_save_disable() } else { mmio_read32(low, high) }; }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--allow-privileged",
        "--target",
        "x86_64-unknown-none",
        "--output",
        "program.o",
    ]);
    assert!(ok && out.contains("experimental_unverified"), "{out}");
    let bytes = fs::read(c.dir.join("program.o")).unwrap();
    assert_eq!(&bytes[..4], b"\x7fELF");
}

#[test]
fn bare_interrupt_callback_has_explicit_entry_and_signature() {
    let c = Case::new("fn main(vector: u32) -> u32 requires { true } ensures { result == vector } { return vector; }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--target",
        "x86_64-unknown-none",
        "--entry",
        "interrupt-callback",
        "--output",
        "handler.o",
    ]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        report["details"]["artifact_entry"],
        "zorix_interrupt_dispatch"
    );
    let bytes = fs::read(c.dir.join("handler.o")).unwrap();
    assert!(bytes
        .windows(b"zorix_interrupt_dispatch".len())
        .any(|w| w == b"zorix_interrupt_dispatch"));
    assert!(
        !c.run(&[
            "build",
            "main.zx",
            "--entry",
            "interrupt-callback",
            "--output",
            "invalid.o"
        ])
        .0
    );
    let bad = Case::new("fn main() -> u32 requires { true } ensures { result == 0 } { return 0; }");
    bad.accept();
    let (ok, out) = bad.run(&[
        "build",
        "main.zx",
        "--verifier",
        "native",
        "--target",
        "x86_64-unknown-none",
        "--entry",
        "interrupt-callback",
        "--output",
        "bad.o",
    ]);
    assert!(
        !ok && out.contains("requires exactly one u32 vector parameter"),
        "{out}"
    );
}

#[cfg(all(unix, target_arch = "x86_64"))]
#[test]
fn bare_interrupt_callback_is_callable_by_a_host_stub() {
    let c = Case::new("fn main(vector: u32) -> u32 requires { true } ensures { result == vector } { return vector; }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--target",
        "x86_64-unknown-none",
        "--entry",
        "interrupt-callback",
        "--output",
        "handler.o",
    ]);
    assert!(ok, "{out}");
    fs::write(c.dir.join("caller.c"), "#include <stdint.h>\nextern uint32_t zorix_interrupt_dispatch(uint32_t);\nint main(void) { return zorix_interrupt_dispatch(44) == 44 ? 0 : 1; }\n").unwrap();
    let link = Command::new("cc")
        .current_dir(&c.dir)
        .args(["caller.c", "handler.o", "-o", "caller"])
        .output()
        .unwrap();
    assert!(
        link.status.success(),
        "{}",
        String::from_utf8_lossy(&link.stderr)
    );
    assert!(Command::new(c.dir.join("caller"))
        .status()
        .unwrap()
        .success());
}

#[cfg(all(unix, target_arch = "x86_64"))]
#[test]
fn bare_object_links_and_runs_against_a_native_c_caller() {
    let c = Case::new(
        "fn main(x: u32) -> u32 requires { x < 100 } ensures { result == x + 1 } { return x + 1; }",
    );
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--target",
        "x86_64-unknown-none",
        "--output",
        "program.o",
    ]);
    assert!(ok, "{out}");
    fs::write(c.dir.join("caller.c"), "#include <stdint.h>\nextern uint32_t zorix_entry(uint32_t);\nextern const uint8_t ZORIX_VERIFICATION_STATUS;\nint main(void) { return zorix_entry(5) == 6 && ZORIX_VERIFICATION_STATUS == 1 ? 0 : 1; }\n").unwrap();
    let link = Command::new("cc")
        .current_dir(&c.dir)
        .args(["caller.c", "program.o", "-o", "caller"])
        .output()
        .unwrap();
    assert!(
        link.status.success(),
        "{}",
        String::from_utf8_lossy(&link.stderr)
    );
    assert!(Command::new(c.dir.join("caller"))
        .status()
        .unwrap()
        .success());
}

#[cfg(all(unix, target_arch = "x86_64"))]
#[test]
fn bare_object_preserves_short_circuit_arithmetic_and_extern_calls() {
    let c = Case::new("extern fn add_two(x: u32) -> u32; fn main(x: u32) -> u32 requires { true } ensures { true } { return if x == 0 { 0 } else { add_two(10 / x) }; }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--target",
        "x86_64-unknown-none",
        "--output",
        "program.o",
    ]);
    assert!(ok && out.contains("experimental_unverified"), "{out}");
    fs::write(c.dir.join("caller.c"), "#include <stdint.h>\nextern uint32_t zorix_entry(uint32_t);\nextern const uint8_t ZORIX_VERIFICATION_STATUS;\nuint32_t add_two(uint32_t x) { return x + 2; }\nint main(void) { return zorix_entry(0) == 0 && zorix_entry(2) == 7 && ZORIX_VERIFICATION_STATUS == 0 ? 0 : 1; }\n").unwrap();
    let link = Command::new("cc")
        .current_dir(&c.dir)
        .args(["caller.c", "program.o", "-o", "caller"])
        .output()
        .unwrap();
    assert!(
        link.status.success(),
        "{}",
        String::from_utf8_lossy(&link.stderr)
    );
    assert!(Command::new(c.dir.join("caller"))
        .status()
        .unwrap()
        .success());
}

#[cfg(all(unix, target_arch = "x86_64"))]
#[test]
fn bare_mmio_intrinsics_operate_on_caller_owned_aligned_ram() {
    let c = Case::new("intrinsic fn mmio_read32(low: u32, high: u32) -> u32; intrinsic fn mmio_write32(low: u32, high: u32, value: u32) -> u32; fn main(low: u32, high: u32) -> u32 requires { true } ensures { true } { let ignored: u32 = mmio_write32(low, high, 123); return mmio_read32(low, high); }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--allow-privileged",
        "--target",
        "x86_64-unknown-none",
        "--output",
        "program.o",
    ]);
    assert!(ok && out.contains("experimental_unverified"), "{out}");
    fs::write(c.dir.join("caller.c"), "#include <stdint.h>\nextern uint32_t zorix_entry(uint32_t, uint32_t);\nextern const uint8_t ZORIX_VERIFICATION_STATUS;\nint main(void) { uint32_t cell = 7; uintptr_t p = (uintptr_t)&cell; return zorix_entry((uint32_t)p, (uint32_t)(p >> 32)) == 123 && cell == 123 && ZORIX_VERIFICATION_STATUS == 0 ? 0 : 1; }\n").unwrap();
    let link = Command::new("cc")
        .current_dir(&c.dir)
        .args(["caller.c", "program.o", "-o", "caller"])
        .output()
        .unwrap();
    assert!(
        link.status.success(),
        "{}",
        String::from_utf8_lossy(&link.stderr)
    );
    assert!(Command::new(c.dir.join("caller"))
        .status()
        .unwrap()
        .success());
}

#[cfg(target_arch = "x86_64")]
#[test]
fn privileged_intrinsics_are_opt_in_and_compile_without_executing_instructions() {
    let source = "intrinsic fn io_read8(port: u32) -> u32; intrinsic fn io_write8(port: u32, value: u32) -> u32; intrinsic fn irq_save_disable() -> u32; intrinsic fn irq_restore(state: u32) -> u32; fn main() -> u32 requires { true } ensures { result == 0 } { let a: u32 = if false { io_read8(1) } else { 0 }; let b: u32 = if false { io_write8(1, 2) } else { 0 }; let c: u32 = if false { irq_save_disable() } else { 0 }; return if false { irq_restore(0) } else { a + b + c }; }";
    let c = Case::new(source);
    c.accept();
    for backend in ["z3", "native"] {
        let (ok, out) = c.run(&["check", "main.zx", "--verifier", backend]);
        assert!(
            !ok && out.contains("privileged hardware operations are not verified"),
            "{out}"
        );
    }
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--output",
        "program.exe",
    ]);
    assert!(!ok && out.contains("--allow-privileged"), "{out}");
    let (ok, out) = c.run(&["run", "main.zx", "--experimental", "--allow-privileged"]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["status"], "experimental_unverified");
    assert_eq!(report["details"]["privileged_intrinsics"], "unverified");
    assert_eq!(report["details"]["execution"]["stdout"], "0\n");
    assert!(report["details"]["execution"]["stderr"]
        .as_str()
        .unwrap()
        .contains("PRIVILEGED"));
}

#[cfg(target_arch = "x86_64")]
#[test]
fn privileged_intrinsics_compile_reachable_paths_without_running_them() {
    let source = "intrinsic fn io_read8(port: u32) -> u32; intrinsic fn io_write8(port: u32, value: u32) -> u32; intrinsic fn irq_save_disable() -> u32; intrinsic fn irq_restore(state: u32) -> u32; fn main(n: u32) -> u32 requires { true } ensures { true } { let a: u32 = if n == 0 { io_read8(1) } else { 0 }; let b: u32 = if n == 1 { io_write8(1, 2) } else { 0 }; let c: u32 = if n == 2 { irq_save_disable() } else { 0 }; return if n == 3 { irq_restore(0) } else { a + b + c }; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--allow-privileged",
        "--output",
        "program.exe",
    ]);
    assert!(
        ok && out.contains("experimental_unverified") && c.dir.join("program.exe").exists(),
        "{out}"
    );
}

#[cfg(target_arch = "x86_64")]
#[test]
fn privileged_intrinsics_reject_invalid_values_before_hardware_access() {
    for (call, expected) in [
        ("io_read8(65536)", "I/O port exceeds u16"),
        ("io_write8(1, 256)", "I/O value exceeds u8"),
        ("irq_restore(2)", "interrupt state must be 0 or 1"),
        (
            "mmio_read32(0, 0)",
            "MMIO address must be nonzero and 4-byte aligned",
        ),
        (
            "mmio_write32(2, 1, 5)",
            "MMIO address must be nonzero and 4-byte aligned",
        ),
    ] {
        let declarations = "intrinsic fn io_read8(port: u32) -> u32; intrinsic fn io_write8(port: u32, value: u32) -> u32; intrinsic fn irq_restore(state: u32) -> u32; intrinsic fn mmio_read32(low: u32, high: u32) -> u32; intrinsic fn mmio_write32(low: u32, high: u32, value: u32) -> u32;";
        let c = Case::new(&format!("{declarations} fn main() -> u32 requires {{ true }} ensures {{ true }} {{ return {call}; }}"));
        c.accept();
        let (ok, out) = c.run(&["run", "main.zx", "--experimental", "--allow-privileged"]);
        assert!(
            !ok && out.contains("execution_failed") && out.contains(expected),
            "{out}"
        );
    }
}

#[test]
fn privileged_intrinsics_reject_invalid_declarations_flags_and_threads() {
    for source in [
        "intrinsic fn io_read8() -> u32; fn main() -> u32 requires { true } ensures { true } { return 0; }",
        "intrinsic fn unknown_device() -> u32; fn main() -> u32 requires { true } ensures { true } { return 0; }",
        "intrinsic fn io_read8(p: bool) -> u32; fn main() -> u32 requires { true } ensures { true } { return 0; }",
        "intrinsic fn irq_save_disable() -> u32; fn main() -> u32 requires { true } ensures { true } { let t = spawn irq_save_disable(); let x: u32 = join t; return x; }",
    ] {
        let c = Case::new(source);
        assert!(!c.run(&["ast", "main.zx"]).0, "{source}");
    }
    let c = Case::new("fn main() -> u32 requires { true } ensures { true } { return 0; }");
    let (ok, out) = c.run(&["run", "main.zx", "--experimental", "--allow-privileged"]);
    assert!(
        !ok && out.contains("requires --experimental and privileged"),
        "{out}"
    );
}

#[test]
fn privileged_intrinsic_declarations_are_locked_by_baseline() {
    let source = "intrinsic fn io_read8(p: u32) -> u32; fn main() -> u32 requires { true } ensures { true } { return 0; }";
    let c = Case::new(source);
    c.accept();
    fs::write(
        c.dir.join("main.zx"),
        source.replace("io_read8", "irq_restore"),
    )
    .unwrap();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("contract differs"), "{out}");
}

#[test]
fn ffi_links_and_executes_a_real_c_abi_library_only_in_experimental_mode() {
    let c = Case::new("extern fn zorix_ffi_add(a: u32, b: u32) -> u32; fn main() -> u32 requires { true } ensures { result == 7 } { return zorix_ffi_add(3, 4); }");
    c.accept();
    for backend in ["z3", "native"] {
        let (ok, out) = c.run(&[
            "build",
            "main.zx",
            "--verifier",
            backend,
            "--output",
            "program.exe",
        ]);
        assert!(
            !ok && out.contains("external functions are not verified"),
            "{out}"
        );
        assert!(!c.dir.join("program.exe").exists());
    }
    fs::write(
        c.dir.join("foreign.rs"),
        "#[no_mangle] pub extern \"C\" fn zorix_ffi_add(a: u32, b: u32) -> u32 { a + b }",
    )
    .unwrap();
    let library = if cfg!(windows) {
        "zorixffi.lib"
    } else {
        "libzorixffi.a"
    };
    let result = Command::new("rustc")
        .current_dir(&c.dir)
        .args([
            "--crate-name",
            "zorixffi",
            "--crate-type",
            "staticlib",
            "foreign.rs",
            "-o",
            library,
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let (ok, out) = c.run(&[
        "run",
        "main.zx",
        "--experimental",
        "--link-search",
        ".",
        "--link-lib",
        "static=zorixffi",
    ]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["status"], "experimental_unverified");
    assert_eq!(report["details"]["execution"]["stdout"], "7\n");
    assert!(report["details"]["execution"]["stderr"]
        .as_str()
        .unwrap()
        .contains("UNVERIFIED"));
}

#[test]
fn ffi_rejects_bad_declarations_arguments_and_link_options() {
    for source in [
        "extern fn f(a: bool) -> u32; fn main() -> u32 requires { true } ensures { true } { return 0; }",
        "extern fn f(a: u32, a: u32) -> u32; fn main() -> u32 requires { true } ensures { true } { return 0; }",
        "extern fn f(a: u32) -> u32; fn main() -> u32 requires { true } ensures { true } { return f(true); }",
        "extern fn f(a: u32) -> u32; fn main() -> u32 requires { true } ensures { true } { return f(); }",
        "extern fn f() -> u32; extern fn f() -> u32; fn main() -> u32 requires { true } ensures { true } { return 0; }",
    ] {
        let c = Case::new(source);
        assert!(!c.run(&["ast", "main.zx"]).0, "{source}");
    }
    let c = Case::new(
        "extern fn f() -> u32; fn main() -> u32 requires { true } ensures { true } { return f(); }",
    );
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--link-lib",
        "static=foo",
        "--output",
        "program.exe",
    ]);
    assert!(
        !ok && out.contains("require external declarations and --experimental"),
        "{out}"
    );
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--link-lib",
        "-Clink-arg=bad",
        "--output",
        "program.exe",
    ]);
    assert!(!ok && out.contains("invalid library name"), "{out}");
}

#[test]
fn ffi_baseline_locks_external_declarations() {
    let source = "extern fn f(a: u32) -> u32; fn main() -> u32 requires { true } ensures { true } { return 0; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(
        !ok && out.contains("external functions are not verified"),
        "{out}"
    );
    fs::write(
        c.dir.join("main.zx"),
        source.replace("f(a: u32)", "f(a: u32, b: u32)"),
    )
    .unwrap();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("contract differs"), "{out}");
}

#[test]
fn ffi_link_failure_preserves_existing_output() {
    let c = Case::new("extern fn zorix_missing_for_test(x: u32) -> u32; fn main() -> u32 requires { true } ensures { true } { return zorix_missing_for_test(1); }");
    c.accept();
    fs::write(c.dir.join("program.exe"), b"preserve output").unwrap();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--output",
        "program.exe",
    ]);
    assert!(!ok && out.contains("rustc failed"), "{out}");
    assert_eq!(
        fs::read(c.dir.join("program.exe")).unwrap(),
        b"preserve output"
    );
}

#[test]
fn threads_spawn_and_join_scalar_functions_in_experimental_mode() {
    let c = Case::new("fn inc(x: u32) -> u32 requires { x < 100 } ensures { result == x + 1 } { return x + 1; } fn main(a: [u32; 2]) -> u32 requires { true } ensures { result == 11 } { let first = spawn inc(a[0]); let second = spawn inc(a[1]); let x: u32 = join first; let mut y: u32 = join second; y = y + 1; return x + y; }");
    c.accept();
    for backend in ["z3", "native"] {
        let (ok, out) = c.run(&["check", "main.zx", "--verifier", backend]);
        assert!(
            !ok && out.contains("thread execution is not verified"),
            "{out}"
        );
    }
    let (ok, out) = c.run(&["run", "main.zx", "--experimental", "--", "3", "5"]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["status"], "experimental_unverified");
    assert_eq!(report["details"]["execution"]["stdout"], "11\n");
    assert!(report["details"]["execution"]["stderr"]
        .as_str()
        .unwrap()
        .contains("UNVERIFIED"));
}

#[test]
fn threads_reject_unjoined_duplicate_invalid_and_external_handles() {
    let helper = "fn inc(x: u32) -> u32 requires { true } ensures { true } { return x; }";
    for body in [
        "let t = spawn inc(1); return 0;",
        "let x: u32 = join t; return x;",
        "let t = spawn inc(1); let x: u32 = join t; let y: u32 = join t; return x;",
        "let t = spawn inc(true); let x: u32 = join t; return x;",
        "let t = spawn inc(); let x: u32 = join t; return x;",
        "let t = spawn 3; let x: u32 = join t; return x;",
        "let t = spawn inc(1); let x: bool = join t; return 0;",
    ] {
        let c = Case::new(&format!(
            "{helper} fn main() -> u32 requires {{ true }} ensures {{ true }} {{ {body} }}"
        ));
        assert!(!c.run(&["ast", "main.zx"]).0, "{body}");
    }
    let external = Case::new("extern fn f() -> u32; fn main() -> u32 requires { true } ensures { true } { let t = spawn f(); let x: u32 = join t; return x; }");
    let (ok, out) = external.run(&["ast", "main.zx"]);
    assert!(!ok && out.contains("concurrency with external"), "{out}");
}

#[test]
fn spawned_thread_failure_is_reported() {
    let c = Case::new("fn guarded(x: u32) -> u32 requires { x < 5 } ensures { true } { return x; } fn main() -> u32 requires { true } ensures { true } { let t = spawn guarded(5); let x: u32 = join t; return x; }");
    c.accept();
    let (ok, out) = c.run(&["run", "main.zx", "--experimental"]);
    assert!(
        !ok && out.contains("execution_failed") && out.contains("spawned thread panicked"),
        "{out}"
    );
}

#[test]
fn thread_arguments_obey_ownership_and_thread_limit() {
    let c = Case::new("fn id(x: u32) -> u32 requires { true } ensures { true } { return x; } fn main(a: [u32; 1]) -> u32 requires { true } ensures { true } { let b = borrow mut a; let t = spawn id(a[0]); let x: u32 = join t; end b; return x; }");
    let (ok, out) = c.run(&["ast", "main.zx"]);
    assert!(!ok && out.contains("ownership:"), "{out}");
    let mut body = String::new();
    for i in 0..33 {
        body.push_str(&format!("let t{i} = spawn id(1); "));
    }
    for i in 0..33 {
        body.push_str(&format!("let x{i}: u32 = join t{i}; "));
    }
    let c = Case::new(&format!("fn id(x: u32) -> u32 requires {{ true }} ensures {{ true }} {{ return x; }} fn main() -> u32 requires {{ true }} ensures {{ true }} {{ {body} return 0; }}"));
    let (ok, out) = c.run(&["ast", "main.zx"]);
    assert!(
        !ok && out.contains("at most 32 concurrent threads"),
        "{out}"
    );
}

#[cfg(unix)]
#[test]
fn ffi_links_a_c_static_library() {
    let c = Case::new("extern fn zorix_c_add(a: u32, b: u32) -> u32; fn twice(x: u32) -> u32 requires { true } ensures { true } { return zorix_c_add(x, x); } fn main() -> u32 requires { true } ensures { result == 14 } { return twice(7); }");
    c.accept();
    fs::write(
        c.dir.join("foreign.c"),
        "#include <stdint.h>\nuint32_t zorix_c_add(uint32_t a, uint32_t b) { return a + b; }\n",
    )
    .unwrap();
    for (tool, args) in [
        ("cc", vec!["-c", "foreign.c", "-o", "foreign.o"]),
        ("ar", vec!["crs", "libzorix_c.a", "foreign.o"]),
    ] {
        let output = Command::new(tool)
            .current_dir(&c.dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let (ok, out) = c.run(&[
        "run",
        "main.zx",
        "--experimental",
        "--link-search",
        ".",
        "--link-lib",
        "static=zorix_c",
    ]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["status"], "experimental_unverified");
    assert_eq!(report["details"]["foreign_functions"], "unverified");
    assert_eq!(report["details"]["execution"]["stdout"], "14\n");
}

#[test]
fn dynamic_allocation_pointer_write_and_free_are_verified_and_executed() {
    let c = Case::new("fn main(n: u32, i: u32) -> u32 requires { n <= 32 && i < n } ensures { result == 9 } { let h = alloc(n); let p = raw h; p[i] = 9; let x: u32 = p[i]; end p; free h; return x; }");
    c.accept();
    let (ok, out) = c.run(&["run", "main.zx", "--", "4", "3"]);
    assert!(ok, "{out}");
    let result: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(result["details"]["execution"]["stdout"], "9\n");
}

#[test]
fn dynamic_allocation_checks_length_bounds_and_zero_initialization() {
    for source in [
        "fn main(n: u32) -> u32 requires { n > 0 && n <= 32 } ensures { result == 0 } { let h = alloc(n); return h[n - 1]; }",
        "fn main() -> u32 requires { true } ensures { result == 7 } { let h = alloc(0); free h; return 7; }",
    ] {
        let c = Case::new(source);
        c.accept();
        let (ok, out) = c.run(&["check", "main.zx"]);
        assert!(ok, "{out}");
    }
    for (source, expected) in [
        ("fn main(n: u32) -> u32 requires { true } ensures { true } { let h = alloc(n); return 0; }", "allocation_safety"),
        ("fn main(n: u32, i: u32) -> u32 requires { n <= 32 } ensures { true } { let h = alloc(n); return h[i]; }", "body_safety"),
        ("fn main() -> u32 requires { true } ensures { true } { let h = alloc(0); h[0] = 1; return 0; }", "store_safety"),
    ] {
        let c = Case::new(source);
        c.accept();
        let (ok, out) = c.run(&["build", "main.zx", "--output", "program.exe"]);
        assert!(!ok && out.contains(expected), "{out}");
        assert!(!c.dir.join("program.exe").exists());
    }
}

#[test]
fn dynamic_allocations_keep_length_and_contents_independent() {
    let c = Case::new("fn main() -> u32 requires { true } ensures { result == 12 } { let mut n: u32 = 2; let first = alloc(n); n = 1; let second = alloc(n); first[1] = 7; second[0] = 5; let x: u32 = first[1] + second[0]; free first; free second; return x; }");
    c.accept();
    let (ok, out) = c.run(&["run", "main.zx"]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["details"]["execution"]["stdout"], "12\n");
}

#[test]
fn allocation_length_checks_helper_contracts() {
    let c = Case::new("fn size(x: u32) -> u32 requires { x < 32 } ensures { result == x + 1 } { return x + 1; } fn main(n: u32) -> u32 requires { n <= 32 } ensures { true } { let h = alloc(size(n)); return 0; }");
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("allocation_safety"), "{out}");
}

#[test]
fn dynamic_allocation_fails_closed_and_experimental_length_is_checked() {
    let c = Case::new("fn main(n: u32) -> u32 requires { true } ensures { true } { let h = alloc(n); free h; return 0; }");
    c.accept();
    let result = Command::new(&c.exe)
        .current_dir(&c.dir)
        .env("ZORIX_Z3", c.dir.join("missing-z3"))
        .args(["build", "main.zx", "--output", "program.exe"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("cannot start Z3"));
    assert!(!c.dir.join("program.exe").exists());
    let (ok, out) = c.run(&["run", "main.zx", "--experimental", "--", "33"]);
    assert!(
        !ok && out.contains("allocation length exceeds 32") && out.contains("UNVERIFIED"),
        "{out}"
    );

    let closed = Case::new("fn main() -> u32 requires { true } ensures { true } { let h = alloc(0); free h; return 0; }");
    closed.accept();
    let (ok, out) = closed.run(&["check", "main.zx", "--verifier", "native"]);
    assert!(!ok && out.contains("unverified"), "{out}");
}

#[test]
fn free_preserves_final_snapshot_of_original_array() {
    let c = Case::new("fn main(a: [u32; 2]) -> u32 requires { a[0] == 3 } ensures { result == 7 && final(a[0]) == 7 && a[0] == 3 } { let h = heap a; h[0] = 7; free h; return 7; }");
    c.accept();
    let (ok, out) = c.run(&["run", "main.zx", "--", "3", "4"]);
    assert!(ok, "{out}");
}

#[test]
fn free_rejects_double_free_use_after_free_and_active_loans() {
    for statements in [
        "let h = alloc(1); free h; free h; return 0;",
        "let h = alloc(1); free h; return h[0];",
        "let h = alloc(1); free h; h[0] = 1; return 0;",
        "let h = alloc(1); let p = raw h; free h; return p[0];",
        "let h = alloc(1); let p = raw h; end p; free h; return p[0];",
        "let h = alloc(1); let b = borrow h; free h; return b[0];",
        "let h = alloc(1); let p = raw h; free p; return 0;",
        "free a; return 0;",
        "let h = alloc(1); let moved = move h; free h; return 0;",
    ] {
        let c = Case::new(&format!(
            "fn main(a: [u32; 1]) -> u32 requires {{ true }} ensures {{ true }} {{ {statements} }}"
        ));
        let (ok, out) = c.run(&[
            "build",
            "main.zx",
            "--experimental",
            "--output",
            "program.exe",
        ]);
        assert!(!ok && out.contains("ownership:"), "{statements}: {out}");
        assert!(!c.dir.join("program.exe").exists());
    }
}

#[test]
fn heap_raw_pointer_is_verified_compiled_and_executed() {
    let source = "fn main(i: u32, a: [u32; 3]) -> u32 requires { i < 3 && a[i] < 4294967295 } ensures { result == a[i] + 1 && final(a[i]) == result } { let h = heap a; let p = raw h; p[i] = p[i] + 1; end p; let h2 = move h; return h2[i]; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "program.exe"]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["details"]["semantics"], "zorix.subset.v9");
    assert_eq!(
        report["details"]["ownership_model"],
        "affine-array-heap-raw-v5"
    );
    assert_eq!(report["details"]["machine_code_verified"], false);
    let output = Command::new(c.dir.join("program.exe"))
        .args(["1", "7", "8", "9"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "9");
}

#[test]
fn heap_and_pointer_invalid_ownership_is_rejected_even_in_experimental_mode() {
    for statements in [
        "let p = raw a; return p[0];",
        "let h = heap a; return a[0];",
        "let h = heap a; let p = raw h; return h[0];",
        "let h = heap a; let p = raw h; let h2 = move h; return p[0];",
        "let h = heap a; let p = raw h; end p; return p[0];",
        "let h = heap a; let r = borrow h; let p = raw h; return p[0];",
        "let h = heap a; let p = raw h; let q = raw h; return q[0];",
        "let h = heap a; let h2 = heap h; return h2[0];",
    ] {
        let c = Case::new(&format!(
            "fn main(a: [u32; 2]) -> u32 requires {{ true }} ensures {{ true }} {{ {statements} }}"
        ));
        let (ok, out) = c.run(&[
            "build",
            "main.zx",
            "--experimental",
            "--output",
            "program.exe",
        ]);
        assert!(!ok && out.contains("ownership:"), "{statements}: {out}");
        assert!(!c.dir.join("program.exe").exists());
    }
}

#[test]
fn heap_pointer_bounds_and_contract_fail_closed() {
    for (requires, ensures, expected) in [
        ("true", "true", "store_safety"),
        ("i < 2", "result == a[i]", "postcondition"),
    ] {
        let source = format!("fn main(i: u32, a: [u32; 2]) -> u32 requires {{ {requires} }} ensures {{ {ensures} }} {{ let h = heap a; let p = raw h; p[i] = 0; return p[i]; }}");
        let c = Case::new(&source);
        c.accept();
        let (ok, out) = c.run(&["build", "main.zx", "--output", "program.exe"]);
        assert!(!ok && out.contains(expected), "{out}");
        assert!(!c.dir.join("program.exe").exists());
    }
}

#[test]
fn heap_allows_sequential_loans_and_pointer_recreation() {
    let source = "fn main(a: [u32; 2]) -> u32 requires { true } ensures { result == 5 && final(a[0]) == 5 } { let h = heap a; let b = borrow mut h; b[0] = 4; end b; let h2 = move h; let p = raw h2; p[0] = p[0] + 1; end p; let q = raw h2; let value: u32 = if q[0] == 5 { q[0] } else { 0 }; end q; return value; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["run", "main.zx", "--", "1", "2"]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["details"]["execution"]["stdout"], "5\n");
}

#[test]
fn heap_pointer_rejects_unavailable_verifiers() {
    let c = Case::new("fn main(a: [u32; 2]) -> u32 requires { true } ensures { true } { let h = heap a; let p = raw h; return p[0]; }");
    c.accept();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--verifier",
        "native",
        "--output",
        "program.exe",
    ]);
    assert!(!ok && out.contains("unverified"), "{out}");
    let output = Command::new(&c.exe)
        .current_dir(&c.dir)
        .env("ZORIX_Z3", c.dir.join("missing-z3"))
        .args(["build", "main.zx", "--output", "program.exe"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("cannot start Z3"));
    assert!(!c.dir.join("program.exe").exists());
}

#[test]
fn rejects_invalid_program_and_missing_baseline() {
    let c = Case::new(GOOD);
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok);
    assert!(out.contains("baseline unavailable"));
    fs::write(
        c.dir.join("main.zx"),
        GOOD.replace("return a[i]", "return nonexistent"),
    )
    .unwrap();
    let (ok, out) = c.run(&["ast", "main.zx"]);
    assert!(!ok);
    assert!(out.contains("unknown variable"));
}
#[test]
fn baseline_is_immutable_and_detects_contract_change() {
    let c = Case::new(GOOD);
    c.accept();
    assert!(!c.run(&["baseline", "main.zx"]).0);
    fs::write(c.dir.join("main.zx"), GOOD.replace("i < 3", "i < 2")).unwrap();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok);
    assert!(out.contains("contract differs"));
}
#[test]
fn verifies_and_executes_array_program() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    let c = Case::new(GOOD);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "program.exe"]);
    assert!(ok, "{out}");
    assert!(out.contains("\"verified\""));
    let output = Command::new(c.dir.join("program.exe"))
        .args(["1", "7", "8", "9"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "8");
    let output = Command::new(c.dir.join("program.exe"))
        .args(["3", "7", "8", "9"])
        .output()
        .unwrap();
    assert!(!output.status.success());
}
#[test]
fn rejects_counterexample_overflow_and_vacuous_precondition() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    for (source, expected) in [
        (GOOD.replace("return a[i]", "return a[0]"), "counterexample"),
        (
            "fn main(x: u32) -> u32 requires { true } ensures { result >= x } { return x + 1; }"
                .into(),
            "body_safety",
        ),
        (
            "fn main(x: u32) -> u32 requires { x < 0 } ensures { true } { return x; }".into(),
            "unsatisfiable_precondition",
        ),
    ] {
        let c = Case::new(&source);
        c.accept();
        let (ok, out) = c.run(&["check", "main.zx"]);
        assert!(!ok, "{out}");
        assert!(out.contains(expected), "{out}");
    }
}
#[test]
fn proves_branch_sensitive_overflow_and_short_circuit() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    let c=Case::new("fn main(x: u32, a: [u32; 2]) -> u32 requires { x < 2 && a[x] <= 4294967295 } ensures { result >= a[x] } { return if a[x] < 4294967295 { a[x] + 1 } else { a[x] }; }");
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(ok, "{out}");
}
#[test]
fn agent_can_repair_implementation_without_changing_contract() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    let c = Case::new(&GOOD.replace("return a[i]", "return a[0]"));
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok);
    let diagnostic: serde_json::Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    assert_eq!(diagnostic["status"], "unverified");
    assert!(diagnostic["details"]["obligations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["status"] == "counterexample"));
    fs::write(c.dir.join("main.zx"), GOOD).unwrap();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(ok, "{out}");
    let diagnostic: serde_json::Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    assert_eq!(diagnostic["status"], "verified");
}

#[test]
fn ownership_move_and_shared_borrow_are_verified_and_executed() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    let source = "fn main(i: u32, a: [u32; 3]) -> u32 requires { i < 3 } ensures { result == a[i] } { let owned = move a; let view = borrow owned; return view[i]; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "owned.exe"]);
    assert!(ok, "{out}");
    let output = Command::new(c.dir.join("owned.exe"))
        .args(["2", "7", "8", "9"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "9");
}

#[test]
fn ownership_rejects_invalid_moves_and_expired_borrows() {
    let prefix =
        "fn main(i: u32, a: [u32; 3]) -> u32 requires { i < 3 } ensures { result == a[i] } { ";
    for (body, expected) in [
        (
            "let b = move a; return a[i]; }",
            "use of moved or ended binding a",
        ),
        (
            "let b = move a; let c = move a; return b[i]; }",
            "a is no longer live",
        ),
        (
            "let r = borrow a; let b = move a; return r[i]; }",
            "cannot move a while shared borrows are active",
        ),
        (
            "let r = borrow a; end r; return r[i]; }",
            "use of moved or ended binding r",
        ),
        (
            "let r = borrow a; end r; end r; return a[i]; }",
            "borrow r has ended",
        ),
        (
            "let r = borrow a; let s = borrow r; return s[i]; }",
            "r is a borrow, not an owner",
        ),
        ("end a; return a[i]; }", "a is not a borrow"),
    ] {
        let c = Case::new(&format!("{prefix}{body}"));
        let (ok, out) = c.run(&["ast", "main.zx"]);
        assert!(!ok, "accepted invalid program: {body}");
        assert!(out.contains(expected), "{out}");
        assert!(out.contains("ZRX-OWNERSHIP"), "{out}");
        let (ok, out) = c.run(&[
            "build",
            "main.zx",
            "--experimental",
            "--output",
            "invalid.exe",
        ]);
        assert!(!ok && out.contains("ZRX-OWNERSHIP"), "{out}");
    }
}

#[test]
fn ownership_requires_all_shared_borrows_to_end_before_move() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    let prefix = "fn main(i: u32, a: [u32; 3]) -> u32 requires { i < 3 } ensures { result == a[i] } { let r = borrow a; let s = borrow a; end r; ";
    let invalid = Case::new(&format!("{prefix}let b = move a; return b[i]; }}"));
    let (ok, out) = invalid.run(&["ast", "main.zx"]);
    assert!(!ok && out.contains("shared borrows are active"), "{out}");
    let valid = Case::new(&format!("{prefix}end s; let b = move a; return b[i]; }}"));
    valid.accept();
    let (ok, out) = valid.run(&["check", "main.zx"]);
    assert!(ok, "{out}");
}

#[test]
fn arithmetic_operators_respect_precedence_and_execute() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    let source = "fn main(x: u32, divisor: u32,) -> u32 requires { x <= 1_000 && !(divisor == 0) } ensures { result == ((x * 2 + 6) / divisor) % 97 } { return (x * 2 + 6) / divisor % 97; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "arithmetic.exe"]);
    assert!(ok, "{out}");
    let output = Command::new(c.dir.join("arithmetic.exe"))
        .args(["4", "2"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7");

    let c = Case::new(
        "fn main() -> u32 requires { true } ensures { result == 8 } { return 20 / 5 * 2; }",
    );
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(ok, "{out}");
}

#[test]
fn rejects_unsafe_arithmetic_and_invalid_syntax() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    for source in [
        "fn main(x: u32) -> u32 requires { true } ensures { true } { return x * 2; }",
        "fn main(x: u32) -> u32 requires { true } ensures { true } { return 9 / x; }",
        "fn main(x: u32) -> u32 requires { true } ensures { true } { return 9 % x; }",
    ] {
        let c = Case::new(source);
        c.accept();
        let (ok, out) = c.run(&["check", "main.zx"]);
        assert!(!ok && out.contains("body_safety"), "{out}");
    }
    for source in [
        "fn main() -> u32 requires { !1 } ensures { true } { return 0; }",
        "fn main() -> u32 requires { true } ensures { true } { return 1__0; }",
        "fn main() -> u32 requires { true } ensures { true } { return 4_294_967_296; }",
    ] {
        let c = Case::new(source);
        assert!(!c.run(&["ast", "main.zx"]).0, "accepted {source}");
    }
}

#[test]
fn short_circuit_protects_division_and_ownership_checks_unary_operands() {
    assert!(
        solver_available(),
        "Z3 must be installed or ZORIX_Z3 must point to it"
    );
    let c = Case::new("fn main(x: u32) -> u32 requires { x == 0 || 10 / x > 0 } ensures { true } { return if x == 0 { 0 } else { 10 / x }; }");
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "guard.exe"]);
    assert!(ok, "{out}");
    let output = Command::new(c.dir.join("guard.exe"))
        .arg("0")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "0");
    let c = Case::new("fn main(a: [u32; 1]) -> u32 requires { true } ensures { true } { let b = move a; return if !(a[0] == 0) { 1 } else { b[0] }; }");
    let (ok, out) = c.run(&["ast", "main.zx"]);
    assert!(!ok && out.contains("ZRX-OWNERSHIP"), "{out}");
}

#[test]
fn scalar_locals_follow_ownership_and_contracts() {
    assert!(solver_available(), "Z3 required");
    let source = "fn main(i: u32, a: [u32; 3]) -> u32 requires { i < 3 && a[i] < 100 } ensures { result == a[i] + 1 } { let view = borrow a; let value: u32 = view[i]; end view; let owned = move a; let ok: bool = value < 100; return if ok { value + 1 } else { owned[0] }; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "locals.exe"]);
    assert!(ok, "{out}");
    assert!(out.contains("local_safety:value"));
    let output = Command::new(c.dir.join("locals.exe"))
        .args(["1", "7", "8", "9"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "9");
}

#[test]
fn local_initializers_are_checked_even_if_unused() {
    assert!(solver_available(), "Z3 required");
    let c = Case::new("fn main(x: u32) -> u32 requires { true } ensures { result == 0 } { let unused: u32 = 10 / x; return 0; }");
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("local_safety:unused"), "{out}");
    for source in [
        "fn main(a: [u32; 1]) -> u32 requires { true } ensures { true } { let b = move a; let x: u32 = a[0]; return x; }",
        "fn main() -> u32 requires { true } ensures { true } { let x: bool = 1; return 0; }",
        "fn main() -> u32 requires { true } ensures { true } { let x: u32 = y; let y: u32 = 1; return x; }",
        "fn main() -> u32 requires { true } ensures { true } { let x: u32 = 1; let x: bool = true; return 0; }",
    ] { let c = Case::new(source); assert!(!c.run(&["ast", "main.zx"]).0, "accepted {source}"); }
}

#[test]
fn native_verifier_handles_closed_programs_without_z3() {
    let source = "fn main() -> u32 requires { true } ensures { result == 7 } { let x: u32 = 3 + 4; let good: bool = !(x == 0); return if good { x } else { 1 / 0 }; }";
    let c = Case::new(source);
    c.accept();
    let output = Command::new(&c.exe)
        .current_dir(&c.dir)
        .env("ZORIX_Z3", c.dir.join("no-z3"))
        .args([
            "build",
            "main.zx",
            "--verifier",
            "native",
            "--output",
            "native.exe",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{out}");
    assert!(out.contains("\"backend\":\"native\""));
    let result = Command::new(c.dir.join("native.exe")).output().unwrap();
    assert!(result.status.success());
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "7");
    let c = Case::new("fn main(x: u32) -> u32 requires { true } ensures { true } { return x; }");
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx", "--verifier", "native"]);
    assert!(
        !ok && out.contains("only programs without parameters"),
        "{out}"
    );
    let (ok, out) = c.run(&[
        "check",
        "main.zx",
        "--verifier",
        "unknown",
        "--experimental",
    ]);
    assert!(!ok && out.contains("unknown or missing verifier"), "{out}");
}

#[test]
fn native_and_z3_agree_on_closed_programs() {
    assert!(solver_available(), "Z3 required");
    for (source, expected) in [
        ("fn main() -> u32 requires { true } ensures { result == 8 } { return 20 / 5 * 2; }", true),
        ("fn main() -> u32 requires { false } ensures { true } { return 0; }", false),
        ("fn main() -> u32 requires { true } ensures { true } { let unused: u32 = 1 / 0; return 0; }", false),
        ("fn main() -> u32 requires { true } ensures { result == 0 } { return 1; }", false),
        ("fn main() -> u32 requires { true || 1 / 0 == 0 } ensures { result == 1 } { return 1; }", true),
    ] {
        let c = Case::new(source); c.accept();
        let (native, native_out) = c.run(&["check", "main.zx", "--verifier", "native"]);
        let (z3, z3_out) = c.run(&["check", "main.zx", "--verifier", "z3"]);
        assert_eq!(native, expected, "{native_out}"); assert_eq!(z3, expected, "{z3_out}");
    }
}

#[test]
fn mutable_scalars_and_bounded_repeat_are_verified_and_execute() {
    assert!(solver_available(), "Z3 required");
    let c = Case::new("fn main(x: u32) -> u32 requires { x <= 4294967292 } ensures { result == x + 3 } { let mut n: u32 = x; repeat 3 { n = n + 1; } return n; }");
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "repeat.exe"]);
    assert!(ok && out.contains("assignment_safety:n"), "{out}");
    let output = Command::new(c.dir.join("repeat.exe"))
        .arg("4")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7");
}

#[test]
fn repeated_assignments_reject_intermediate_errors() {
    assert!(solver_available(), "Z3 required");
    for source in [
        "fn main(x: u32) -> u32 requires { x == 4294967294 } ensures { true } { let mut n: u32 = x; repeat 2 { n = n + 1; } return 0; }",
        "fn main(x: u32) -> u32 requires { true } ensures { true } { let mut n: u32 = 0; n = 1 / x; n = 0; return n; }",
    ] {
        let c = Case::new(source); c.accept();
        let (ok, out) = c.run(&["check", "main.zx"]);
        assert!(!ok && out.contains("assignment_safety:n"), "{out}");
    }
}

#[test]
fn rejects_invalid_assignment_and_repeat_forms() {
    for source in [
        "fn main() -> u32 requires { true } ensures { true } { let x: u32 = 0; x = 1; return x; }",
        "fn main(x: u32) -> u32 requires { true } ensures { true } { x = 1; return x; }",
        "fn main() -> u32 requires { true } ensures { true } { let mut x: u32 = 0; x = true; return x; }",
        "fn main() -> u32 requires { true } ensures { true } { let mut x: u32 = 0; repeat 0 { x = 1; } return x; }",
        "fn main() -> u32 requires { true } ensures { true } { let mut x: u32 = 0; repeat 33 { x = 1; } return x; }",
        "fn main() -> u32 requires { true } ensures { true } { repeat 1 { x = 1; } return 0; }",
    ] {
        let c = Case::new(source);
        assert!(!c.run(&["ast", "main.zx"]).0, "accepted {source}");
        assert!(!c.run(&["check", "main.zx", "--experimental"]).0, "accepted experimentally {source}");
    }
}

#[test]
fn mutable_closed_program_has_matching_verification_backends() {
    assert!(solver_available(), "Z3 required");
    for (body, expected) in [
        (
            "let mut x: u32 = 0; repeat 3 { x = x + 1; } return x;",
            true,
        ),
        (
            "let mut x: u32 = 4294967294; repeat 2 { x = x + 1; } return 3;",
            false,
        ),
    ] {
        let c = Case::new(&format!(
            "fn main() -> u32 requires {{ true }} ensures {{ result == 3 }} {{ {body} }}"
        ));
        c.accept();
        for backend in ["native", "z3"] {
            let (ok, out) = c.run(&["check", "main.zx", "--verifier", backend]);
            assert_eq!(ok, expected, "{backend}: {out}");
        }
    }
}

#[test]
fn exclusive_borrow_enforces_alias_rules_and_executes() {
    assert!(solver_available(), "Z3 required");
    let c = Case::new("fn main(a: [u32; 2]) -> u32 requires { true } ensures { result == a[0] } { let owned = move a; let view = borrow mut owned; let x: u32 = view[0]; end view; let b = borrow owned; return x + b[1] - b[1]; }");
    // This expression can overflow, so the default verifier must reject it.
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("body_safety"), "{out}");
    let c = Case::new("fn main(a: [u32; 2]) -> u32 requires { true } ensures { result == a[0] } { let owned = move a; let view = borrow mut owned; let x: u32 = view[0]; end view; let b = borrow owned; return if b[1] == 0 { x } else { x }; }");
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "exclusive.exe"]);
    assert!(ok, "{out}");
    let out = Command::new(c.dir.join("exclusive.exe"))
        .args(["7", "8"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "7");
}

#[test]
fn exclusive_borrow_rejects_aliasing_and_expired_uses() {
    let prefix = "fn main(a: [u32; 2]) -> u32 requires { true } ensures { true } { ";
    for body in [
        "let r = borrow a; let m = borrow mut a; return r[0]; }",
        "let m = borrow mut a; let r = borrow a; return m[0]; }",
        "let m = borrow mut a; let n = borrow mut a; return m[0]; }",
        "let m = borrow mut a; let b = move a; return b[0]; }",
        "let m = borrow mut a; return a[0]; }",
        "let m = borrow mut a; end m; return m[0]; }",
    ] {
        let c = Case::new(&format!("{prefix}{body}"));
        let (ok, out) = c.run(&["ast", "main.zx"]);
        assert!(!ok && out.contains("ZRX-OWNERSHIP"), "{body}: {out}");
        let (ok, out) = c.run(&["check", "main.zx", "--experimental"]);
        assert!(!ok && out.contains("ZRX-OWNERSHIP"), "{body}: {out}");
    }
}

const FUNCTION_PROGRAM: &str = "fn inc(x: u32) -> u32 requires { x < 4294967295 } ensures { result == x + 1 } { return x + 1; } fn twice(x: u32) -> u32 requires { x < 4294967294 } ensures { result == x + 2 } { return inc(inc(x)); } fn main(x: u32) -> u32 requires { x < 100 } ensures { result == x + 2 } { let y: u32 = twice(x); return y; }";

#[test]
fn verifies_and_executes_user_functions_and_nested_calls() {
    assert!(solver_available(), "Z3 required");
    let c = Case::new(FUNCTION_PROGRAM);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "functions.exe"]);
    assert!(
        ok && out.contains("function:inc:postcondition")
            && out.contains("function:twice:postcondition"),
        "{out}"
    );
    let output = Command::new(c.dir.join("functions.exe"))
        .arg("5")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7");
}

#[test]
fn rejects_callee_contract_and_call_site_failures() {
    assert!(solver_available(), "Z3 required");
    for (source, expected) in [
        ("fn id(x: u32) -> u32 requires { true } ensures { result == 1 } { return x; } fn main() -> u32 requires { true } ensures { true } { return id(1); }", "function:id:postcondition"),
        ("fn id(x: u32) -> u32 requires { x > 0 } ensures { result == x } { return x; } fn main() -> u32 requires { true } ensures { true } { return id(0); }", "body_safety"),
        ("fn first(x: u32, y: u32) -> u32 requires { true } ensures { result == x } { return x; } fn main(x: u32) -> u32 requires { true } ensures { true } { return first(1, 10 / x); }", "body_safety"),
    ] {
        let c = Case::new(source); c.accept();
        let (ok, out) = c.run(&["check", "main.zx"]);
        assert!(!ok && out.contains(expected), "{out}");
    }
}

#[test]
fn function_contract_baselines_lock_contracts_not_implementations() {
    assert!(solver_available(), "Z3 required");
    let c = Case::new(FUNCTION_PROGRAM);
    c.accept();
    fs::write(
        c.dir.join("main.zx"),
        FUNCTION_PROGRAM.replace("result == x + 1", "result >= x"),
    )
    .unwrap();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("contract differs"), "{out}");
    fs::write(
        c.dir.join("main.zx"),
        FUNCTION_PROGRAM.replacen("return x + 1;", "return x;", 1),
    )
    .unwrap();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("function:inc:postcondition"), "{out}");
}

#[test]
fn function_calls_reject_bad_signatures_cycles_and_moved_arrays() {
    for source in [
        "fn main() -> u32 requires { true } ensures { true } { return missing(1); }",
        "fn f(x: u32) -> u32 requires { true } ensures { true } { return f(x); } fn main() -> u32 requires { true } ensures { true } { return f(1); }",
        "fn f(x: u32) -> u32 requires { true } ensures { true } { return x; } fn main() -> u32 requires { true } ensures { true } { return f(true); }",
        "fn f(x: u32) -> u32 requires { true } ensures { true } { return x; } fn main() -> u32 requires { true } ensures { true } { return f(); }",
        "fn f(x: u32) -> u32 requires { true } ensures { true } { return x; } fn main(a: [u32; 1]) -> u32 requires { true } ensures { true } { let b = move a; return f(a[0]); }",
        "fn f(x: u32) -> u32 requires { true } ensures { true } { return x; } fn main(x: u32) -> u32 requires { f(x) == x } ensures { true } { return x; }",
        "fn f(x: u32) -> u32 requires { true } ensures { true } { return x; } fn g(x: u32) -> u32 requires { true } ensures { result == f(x) } { return x; } fn main() -> u32 requires { true } ensures { true } { return g(0); }",
    ] {
        let c = Case::new(source);
        assert!(!c.run(&["ast", "main.zx"]).0, "accepted {source}");
        assert!(!c.run(&["check", "main.zx", "--experimental"]).0, "accepted experimentally {source}");
    }
}

#[test]
fn function_arguments_are_eager_scoped_and_short_circuit_aware() {
    assert!(solver_available(), "Z3 required");
    let source = "fn diff(x: u32, y: u32) -> u32 requires { x >= y } ensures { result == x - y } { return x - y; } fn main(x: u32) -> u32 requires { x < 4 } ensures { result == 4 - x } { return diff(4, x); }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "scopes.exe"]);
    assert!(ok, "{out}");
    let output = Command::new(c.dir.join("scopes.exe"))
        .arg("1")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "3");
    let source = "fn id(x: u32) -> u32 requires { true } ensures { result == x } { return x; } fn main() -> u32 requires { true } ensures { result == 0 } { return if false { id(1 / 0) } else { 0 }; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(ok, "{out}");
}

#[test]
fn native_backend_fails_closed_for_user_functions() {
    assert!(solver_available(), "Z3 required");
    let c = Case::new("fn f() -> u32 requires { true } ensures { result == 1 } { return 1; } fn main() -> u32 requires { true } ensures { result == 1 } { return f(); }");
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx", "--verifier", "native"]);
    assert!(
        !ok && out.contains("does not support user-defined functions"),
        "{out}"
    );
    let (ok, out) = c.run(&["check", "main.zx", "--verifier", "z3"]);
    assert!(ok, "{out}");
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--verifier",
        "native",
        "--experimental",
        "--output",
        "experimental-function.exe",
    ]);
    assert!(ok && out.contains("experimental_unverified"), "{out}");
    let output = Command::new(c.dir.join("experimental-function.exe"))
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("UNVERIFIED"));
}

#[test]
fn array_writes_verify_entry_and_final_snapshots() {
    assert!(solver_available(), "Z3 required");
    let source = "fn main(i: u32, a: [u32; 3]) -> u32 requires { i < 3 } ensures { final(a[i]) == 7 && result == a[i] && (i == 0 || final(a[0]) == a[0]) } { let before: u32 = a[i]; a[i] = 7; return before; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "store.exe"]);
    assert!(ok && out.contains("store_safety:a"), "{out}");
    let output = Command::new(c.dir.join("store.exe"))
        .args(["1", "11", "22", "33"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "22");
}

#[test]
fn array_writes_follow_moves_mutable_borrows_and_repeat() {
    assert!(solver_available(), "Z3 required");
    let source = "fn main(i: u32, a: [u32; 2]) -> u32 requires { i < 2 && a[i] < 10 } ensures { final(a[i]) == a[i] + 2 && result == final(a[i]) } { let owned = move a; let view = borrow mut owned; repeat 2 { view[i] = view[i] + 1; } end view; return owned[i]; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "mut-store.exe"]);
    assert!(ok && out.matches("store_safety:view").count() == 2, "{out}");
    let output = Command::new(c.dir.join("mut-store.exe"))
        .args(["1", "1", "4"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "6");
}

#[test]
fn unsafe_array_writes_and_wrong_final_contract_are_rejected() {
    assert!(solver_available(), "Z3 required");
    for (source, expected) in [
        ("fn main(i: u32, a: [u32; 2]) -> u32 requires { true } ensures { true } { a[i] = 1; return 0; }", "store_safety:a"),
        ("fn main(x: u32, a: [u32; 2]) -> u32 requires { true } ensures { true } { a[0] = 1 / x; return 0; }", "store_safety:a"),
        ("fn main(a: [u32; 2]) -> u32 requires { true } ensures { final(a[0]) == a[0] } { a[0] = 1; return 0; }", "postcondition"),
        ("fn main(a: [u32; 2]) -> u32 requires { true } ensures { true } { a[0] = 4294967295; a[0] = a[0] + 1; return 0; }", "store_safety:a"),
    ] {
        let c = Case::new(source); c.accept();
        let (ok, out) = c.run(&["check", "main.zx"]);
        assert!(!ok && out.contains(expected), "{out}");
    }
}

#[test]
fn array_writes_reject_illegal_borrows_and_contract_positions() {
    for body in [
        "let r = borrow a; a[0] = 1; return r[0]; }",
        "let r = borrow a; r[0] = 1; return 0; }",
        "let r = borrow mut a; a[0] = 1; return r[0]; }",
        "let r = borrow mut a; end r; r[0] = 1; return 0; }",
        "let b = move a; a[0] = 1; return b[0]; }",
    ] {
        let c = Case::new(&format!(
            "fn main(a: [u32; 2]) -> u32 requires {{ true }} ensures {{ true }} {{ {body}"
        ));
        let (ok, out) = c.run(&["ast", "main.zx"]);
        assert!(!ok && out.contains("ZRX-OWNERSHIP"), "{body}: {out}");
        assert!(!c.run(&["check", "main.zx", "--experimental"]).0);
    }
    for source in [
        "fn main(a: [u32; 2]) -> u32 requires { final(a[0]) == 0 } ensures { true } { return 0; }",
        "fn main(a: [u32; 2]) -> u32 requires { true } ensures { true } { return final(a[0]); }",
        "fn main(a: [u32; 2]) -> u32 requires { true } ensures { true } { a[true] = 1; return 0; }",
        "fn main(a: [u32; 2]) -> u32 requires { true } ensures { true } { a[0] = true; return 0; }",
    ] {
        let c = Case::new(source);
        assert!(!c.run(&["ast", "main.zx"]).0, "accepted {source}");
    }
}

#[test]
fn array_store_checks_function_calls_and_independent_arrays() {
    assert!(solver_available(), "Z3 required");
    let source = "fn inc(x: u32) -> u32 requires { x < 100 } ensures { result == x + 1 } { return x + 1; } fn main(i: u32, a: [u32; 2], b: [u32; 2]) -> u32 requires { i < 2 && a[i] < 100 } ensures { final(a[i]) == a[i] + 1 && final(b[i]) == b[i] && result == final(a[i]) } { a[i] = inc(a[i]); return a[i]; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "store-call.exe"]);
    assert!(ok && out.contains("function:inc:postcondition"), "{out}");
    let output = Command::new(c.dir.join("store-call.exe"))
        .args(["1", "7", "8", "13", "14"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "9");
    let invalid = source.replace("result == x + 1", "result == x");
    let c = Case::new(&invalid);
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("function:inc:postcondition"), "{out}");
}

#[test]
fn array_store_preserves_old_contract_and_checks_final_bounds() {
    assert!(solver_available(), "Z3 required");
    let source =
        "fn main(a: [u32; 2]) -> u32 requires { true } ensures { result == a[0] } { return a[0]; }";
    let c = Case::new(source);
    c.accept();
    fs::write(
        c.dir.join("main.zx"),
        source.replace("return a[0];", "let old: u32 = a[0]; a[0] = 9; return old;"),
    )
    .unwrap();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "old-contract.exe"]);
    assert!(ok, "{out}");
    let output = Command::new(c.dir.join("old-contract.exe"))
        .args(["5", "6"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "5");
    let c = Case::new("fn main(i: u32, a: [u32; 2]) -> u32 requires { true } ensures { final(a[i]) == 1 } { a[0] = 1; return 0; }");
    c.accept();
    let (ok, out) = c.run(&["check", "main.zx"]);
    assert!(!ok && out.contains("postcondition_safety"), "{out}");
}

#[test]
fn array_final_snapshot_handles_live_borrow_and_prewrite_index() {
    assert!(solver_available(), "Z3 required");
    let source = "fn main(a: [u32; 2]) -> u32 requires { a[0] < 2 } ensures { final(a[a[0]]) == 5 && result == final(a[0]) } { let r = borrow mut a; r[r[0]] = 5; return r[0]; }";
    let c = Case::new(source);
    c.accept();
    let (ok, out) = c.run(&["build", "main.zx", "--output", "live-borrow.exe"]);
    assert!(ok, "{out}");
    for (args, expected) in [(["0", "9"], "5"), (["1", "9"], "1")] {
        let output = Command::new(c.dir.join("live-borrow.exe"))
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }
}
#[test]
fn experiment_builds_but_marks_unverified() {
    let c = Case::new(GOOD);
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--experimental",
        "--output",
        "experiment.exe",
    ]);
    assert!(ok, "{out}");
    assert!(out.contains("experimental_unverified"));
    assert!(Path::new(&c.dir.join("experiment.exe")).exists());
    let out = Command::new(c.dir.join("experiment.exe"))
        .args(["0", "7", "8", "9"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("UNVERIFIED"));
}

#[test]
fn run_builds_and_reports_program_execution_as_json() {
    assert!(solver_available(), "Z3 required");
    let c = Case::new(GOOD);
    c.accept();
    let (ok, out) = c.run(&["run", "main.zx", "--", "1", "7", "8", "9"]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(report["status"], "verified");
    assert_eq!(report["details"]["execution"]["stdout"], "8\n");
    assert_eq!(report["details"]["execution"]["exit_code"], 0);

    let (ok, out) = c.run(&["run", "main.zx", "--", "3", "7", "8", "9"]);
    assert!(!ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(report["status"], "execution_failed");
    assert!(report["details"]["execution"]["stderr"]
        .as_str()
        .unwrap()
        .contains("precondition failed"));
}

#[test]
fn run_preserves_unverified_marker_and_rejects_missing_baseline() {
    let c = Case::new("fn main() -> u32 requires { true } ensures { result == 7 } { return 7; }");
    let (ok, out) = c.run(&["run", "main.zx", "--verifier", "native"]);
    assert!(!ok && out.contains("baseline unavailable"), "{out}");
    let (ok, out) = c.run(&["run", "main.zx", "--verifier", "native", "--experimental"]);
    assert!(ok, "{out}");
    let report: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(report["status"], "experimental_unverified");
    assert_eq!(report["details"]["execution"]["stdout"], "7\n");
    assert!(report["details"]["execution"]["stderr"]
        .as_str()
        .unwrap()
        .contains("UNVERIFIED"));
}

#[test]
fn build_refuses_to_overwrite_source_or_contract_and_cleans_failure() {
    let c = Case::new("fn main() -> u32 requires { true } ensures { result == 7 } { return 7; }");
    c.accept();
    let source = fs::read(c.dir.join("main.zx")).unwrap();
    let baseline = fs::read(c.dir.join("main.zx.baseline.json")).unwrap();
    for path in ["main.zx", "main.zx.baseline.json"] {
        let (ok, out) = c.run(&["build", "main.zx", "--verifier", "native", "--output", path]);
        assert!(!ok && out.contains("must not overwrite"), "{out}");
    }
    assert_eq!(fs::read(c.dir.join("main.zx")).unwrap(), source);
    assert_eq!(
        fs::read(c.dir.join("main.zx.baseline.json")).unwrap(),
        baseline
    );

    let output = c.dir.join("existing.exe");
    fs::write(&output, b"preserve existing file").unwrap();
    let result = Command::new(&c.exe)
        .current_dir(&c.dir)
        .env("ZORIX_RUSTC", c.dir.join("missing-rustc"))
        .args([
            "build",
            "main.zx",
            "--verifier",
            "native",
            "--output",
            "existing.exe",
        ])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("cannot run rustc"));
    assert_eq!(fs::read(output).unwrap(), b"preserve existing file");
    assert!(fs::read_dir(&c.dir).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".zorix-build-")));
}

#[test]
fn build_replaces_existing_executable_only_after_success() {
    let c = Case::new("fn main() -> u32 requires { true } ensures { result == 7 } { return 7; }");
    c.accept();
    fs::write(c.dir.join("program.exe"), b"old file").unwrap();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--verifier",
        "native",
        "--output",
        "program.exe",
    ]);
    assert!(ok, "{out}");
    let output = Command::new(c.dir.join("program.exe")).output().unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7");
    assert!(!c.dir.join("program.exe.zorix-generated.rs").exists());
}

#[test]
fn command_line_help_and_version_are_available_without_source() {
    let c = Case::new("");
    let (ok, out) = c.run(&["--help"]);
    assert!(
        ok && out.contains("build|run") && out.contains("program arguments"),
        "{out}"
    );
    let (ok, out) = c.run(&["--version"]);
    assert!(
        ok && out.trim() == format!("zorix {}", env!("CARGO_PKG_VERSION")),
        "{out}"
    );
}

#[test]
fn command_line_rejects_missing_duplicate_and_inapplicable_options() {
    let c = Case::new("fn main() -> u32 requires { true } ensures { result == 7 } { return 7; }");
    c.accept();
    for args in [
        vec!["build", "main.zx", "--output", "--experimental"],
        vec![
            "check",
            "main.zx",
            "--verifier",
            "native",
            "--verifier",
            "z3",
        ],
        vec!["run", "main.zx", "--output", "program.exe"],
        vec!["check", "main.zx", "--", "7"],
        vec!["check", "main.zx", "--verifer", "native"],
    ] {
        let (ok, out) = c.run(&args);
        assert!(
            !ok && out.contains("\"status\":\"error\""),
            "{args:?}: {out}"
        );
    }
}

#[test]
fn executable_build_supports_paths_with_spaces() {
    let c = Case::new("fn main() -> u32 requires { true } ensures { result == 7 } { return 7; }");
    c.accept();
    fs::create_dir(c.dir.join("output directory")).unwrap();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--verifier",
        "native",
        "--output",
        "output directory/program file.exe",
    ]);
    assert!(ok, "{out}");
    let output = Command::new(c.dir.join("output directory/program file.exe"))
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7");
}

#[cfg(unix)]
#[test]
fn build_does_not_follow_output_symlinks() {
    use std::os::unix::fs::symlink;
    let c = Case::new("fn main() -> u32 requires { true } ensures { result == 7 } { return 7; }");
    c.accept();
    fs::write(c.dir.join("unrelated"), b"keep this file").unwrap();
    symlink("unrelated", c.dir.join("output-link")).unwrap();
    let (ok, out) = c.run(&[
        "build",
        "main.zx",
        "--verifier",
        "native",
        "--output",
        "output-link",
    ]);
    assert!(!ok && out.contains("symbolic link"), "{out}");
    assert_eq!(
        fs::read(c.dir.join("unrelated")).unwrap(),
        b"keep this file"
    );
}
