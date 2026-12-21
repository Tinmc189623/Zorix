//! x86-64 privileged instruction wrappers shared by hosted and freestanding output.
use super::ast::Program;

fn fail(message: &str, bare: bool) -> String {
    if bare {
        "__zorix_trap()".into()
    } else {
        format!("panic!({message:?})")
    }
}

pub(super) fn emit(p: &Program, bare: bool, verified: bool) -> Result<String, String> {
    if p.intrinsics.is_empty() {
        return Ok(String::new());
    }
    if verified {
        return Err("privileged intrinsics cannot be emitted as verified".into());
    }
    let mut out = String::from("#[cfg(not(target_arch = \"x86_64\"))] compile_error!(\"privileged intrinsics require x86_64\");\n");
    for intrinsic in &p.intrinsics {
        let code = match intrinsic.name.as_str() {
            "io_read8" => format!(
                r#"fn z_fn_io_read8(port: u32) -> u32 {{
                if port > u16::MAX as u32 {{ {} }}
                let value: u8;
                unsafe {{ core::arch::asm!("in al, dx", in("dx") port as u16, out("al") value, options(nostack, preserves_flags)); }}
                u32::from(value)
            }}
"#,
                fail("I/O port exceeds u16", bare)
            ),
            "io_write8" => format!(
                r#"fn z_fn_io_write8(port: u32, value: u32) -> u32 {{
                if port > u16::MAX as u32 {{ {} }}
                if value > u8::MAX as u32 {{ {} }}
                unsafe {{ core::arch::asm!("out dx, al", in("dx") port as u16, in("al") value as u8, options(nostack, preserves_flags)); }}
                0
            }}
"#,
                fail("I/O port exceeds u16", bare),
                fail("I/O value exceeds u8", bare)
            ),
            "irq_save_disable" => r#"fn z_fn_irq_save_disable() -> u32 {
                let flags: u64;
                unsafe { core::arch::asm!("pushfq", "pop {}", "cli", out(reg) flags); }
                ((flags >> 9) & 1) as u32
            }
"#
            .to_string(),
            "irq_restore" => format!(
                r#"fn z_fn_irq_restore(state: u32) -> u32 {{
                if state > 1 {{ {} }}
                unsafe {{
                    if state == 1 {{ core::arch::asm!("sti", options(nostack)); }}
                    else {{ core::arch::asm!("cli", options(nostack)); }}
                }}
                0
            }}
"#,
                fail("interrupt state must be 0 or 1", bare)
            ),
            "mmio_read32" => format!(
                r#"fn z_fn_mmio_read32(low: u32, high: u32) -> u32 {{
                let address = ((high as u64) << 32) | u64::from(low);
                if address == 0 || address & 3 != 0 {{ {} }}
                unsafe {{ core::ptr::read_volatile(address as usize as *const u32) }}
            }}
"#,
                fail("MMIO address must be nonzero and 4-byte aligned", bare)
            ),
            "mmio_write32" => format!(
                r#"fn z_fn_mmio_write32(low: u32, high: u32, value: u32) -> u32 {{
                let address = ((high as u64) << 32) | u64::from(low);
                if address == 0 || address & 3 != 0 {{ {} }}
                unsafe {{ core::ptr::write_volatile(address as usize as *mut u32, value); }}
                0
            }}
"#,
                fail("MMIO address must be nonzero and 4-byte aligned", bare)
            ),
            _ => return Err("unsupported privileged intrinsic".into()),
        };
        out.push_str(&code);
    }
    Ok(out)
}
