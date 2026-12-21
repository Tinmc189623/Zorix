use super::ast::*;

fn rust_expr(e: &Expr) -> String {
    rust_expr_with_raw(e, &std::collections::HashSet::new())
}
fn rust_expr_with_raw(e: &Expr, raw: &std::collections::HashSet<String>) -> String {
    match e {
        Expr::Num(n) => format!("{n}u32"),
        Expr::Bool(b) => b.to_string(),
        Expr::Not(inner) => format!("(!{})", rust_expr_with_raw(inner, raw)),
        Expr::Var(s) => format!("v_{s}"),
        Expr::Index(s, i) if raw.contains(s) => format!(
            "unsafe {{ (&*v_{s})[({}) as usize] }}",
            rust_expr_with_raw(i, raw)
        ),
        Expr::Index(s, i) => format!("v_{s}[({}) as usize]", rust_expr_with_raw(i, raw)),
        Expr::FinalIndex(s, i) => format!(
            "__zorix_final_{s}[({}) as usize]",
            rust_expr_with_raw(i, raw)
        ),
        Expr::Bin(op, a, b) => match op.as_str() {
            "+" => format!(
                "({}).checked_add({}).expect(\"u32 overflow\")",
                rust_expr_with_raw(a, raw),
                rust_expr_with_raw(b, raw)
            ),
            "-" => format!(
                "({}).checked_sub({}).expect(\"u32 underflow\")",
                rust_expr_with_raw(a, raw),
                rust_expr_with_raw(b, raw)
            ),
            "*" => format!(
                "({}).checked_mul({}).expect(\"u32 overflow\")",
                rust_expr_with_raw(a, raw),
                rust_expr_with_raw(b, raw)
            ),
            "/" => format!(
                "({}).checked_div({}).expect(\"division by zero\")",
                rust_expr_with_raw(a, raw),
                rust_expr_with_raw(b, raw)
            ),
            "%" => format!(
                "({}).checked_rem({}).expect(\"remainder by zero\")",
                rust_expr_with_raw(a, raw),
                rust_expr_with_raw(b, raw)
            ),
            _ => format!(
                "({} {} {})",
                rust_expr_with_raw(a, raw),
                op,
                rust_expr_with_raw(b, raw)
            ),
        },
        Expr::If(c, a, b) => format!(
            "(if {} {{ {} }} else {{ {} }})",
            rust_expr_with_raw(c, raw),
            rust_expr_with_raw(a, raw),
            rust_expr_with_raw(b, raw)
        ),
        Expr::Call(name, args) => format!(
            "z_fn_{name}({})",
            args.iter()
                .map(|e| rust_expr_with_raw(e, raw))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}
pub fn emit_rust(p: &Program, verified: bool) -> Result<String, String> {
    let mut out = String::new();
    if !p.intrinsics.is_empty() {
        if verified {
            return Err("privileged intrinsics cannot be emitted as verified".into());
        }
        out.push_str("#[cfg(not(target_arch = \"x86_64\"))] compile_error!(\"privileged intrinsics require x86_64\");\n");
        for intrinsic in &p.intrinsics {
            let code = match intrinsic.name.as_str() {
                "io_read8" => {
                    r#"fn z_fn_io_read8(port: u32) -> u32 {
                    let port = u16::try_from(port).expect("I/O port exceeds u16");
                    let value: u8;
                    unsafe { core::arch::asm!("in al, dx", in("dx") port, out("al") value, options(nostack, preserves_flags)); }
                    u32::from(value)
                }
"#
                }
                "io_write8" => {
                    r#"fn z_fn_io_write8(port: u32, value: u32) -> u32 {
                    let port = u16::try_from(port).expect("I/O port exceeds u16");
                    let value = u8::try_from(value).expect("I/O value exceeds u8");
                    unsafe { core::arch::asm!("out dx, al", in("dx") port, in("al") value, options(nostack, preserves_flags)); }
                    0
                }
"#
                }
                "irq_save_disable" => {
                    r#"fn z_fn_irq_save_disable() -> u32 {
                    let flags: u64;
                    unsafe { core::arch::asm!("pushfq", "pop {}", "cli", out(reg) flags); }
                    ((flags >> 9) & 1) as u32
                }
"#
                }
                "irq_restore" => {
                    r#"fn z_fn_irq_restore(state: u32) -> u32 {
                    assert!(state <= 1, "interrupt state must be 0 or 1");
                    unsafe {
                        if state == 1 { core::arch::asm!("sti", options(nostack)); }
                        else { core::arch::asm!("cli", options(nostack)); }
                    }
                    0
                }
"#
                }
                _ => return Err("unsupported privileged intrinsic".into()),
            };
            out.push_str(code);
        }
    }
    for f in &p.externs {
        let params = f
            .params
            .iter()
            .map(|param| format!("v_{}: u32", param.name))
            .collect::<Vec<_>>()
            .join(", ");
        let args = f
            .params
            .iter()
            .map(|param| format!("v_{}", param.name))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("extern \"C\" {{ #[link_name = \"{}\"] fn __zorix_foreign_{}({params}) -> u32; }}\nfn z_fn_{}({params}) -> u32 {{ unsafe {{ __zorix_foreign_{}({args}) }} }}\n", f.name, f.name, f.name, f.name));
    }
    for f in &p.functions {
        let params = f
            .params
            .iter()
            .map(|p| format!("v_{}: u32", p.name))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("fn z_fn_{}({params}) -> u32 {{\n assert!({}, \"precondition failed\");\n let v_result = {};\n assert!({}, \"postcondition failed\");\n v_result\n}}\n", f.name, rust_expr(&f.pre), rust_expr(&f.body), rust_expr(&f.post)));
    }
    out.push_str("fn main() {\n let mut __args = std::env::args().skip(1);\n");
    if !verified {
        out.push_str(" eprintln!(\"ZORIX EXPERIMENTAL: UNVERIFIED\");\n");
    }
    if !p.intrinsics.is_empty() {
        out.push_str(" eprintln!(\"ZORIX PRIVILEGED X86-64 INSTRUCTIONS\");\n");
    }
    for param in &p.params {
        match param.ty {
        Ty::U32 => out.push_str(&format!(" let v_{}: u32 = __args.next().expect(\"missing input\").parse().expect(\"invalid u32\");\n",param.name)),
        Ty::Array(n) => { out.push_str(&format!(" let mut v_{} = [0u32; {}];\n",param.name,n)); out.push_str(&format!(" for v in &mut v_{} {{ *v = __args.next().expect(\"missing array input\").parse().expect(\"invalid u32\"); }}\n",param.name)); }, Ty::Bool => return Err("bool parameters unsupported".into())
    }
    }
    out.push_str(" if __args.next().is_some() { panic!(\"unexpected input\"); }\n");
    out.push_str(&format!(
        " assert!({}, \"precondition failed\");\n",
        rust_expr(&p.pre)
    ));
    let ownership = crate::ownership::analyze(&p.params, &p.statements)?;
    for param in &p.params {
        if matches!(param.ty, Ty::Array(_)) {
            out.push_str(&format!(
                " let __zorix_input_{} = v_{};\n",
                param.name, param.name
            ));
        }
    }
    let mut raw = std::collections::HashSet::new();
    let mut lengths: std::collections::HashMap<String, usize> = p
        .params
        .iter()
        .filter_map(|param| match param.ty {
            Ty::Array(n) => Some((param.name.clone(), n)),
            _ => None,
        })
        .collect();
    for (statement_index, stmt) in p.statements.iter().enumerate() {
        if let Statement::Heap { from, to }
        | Statement::Raw { from, to }
        | Statement::Move { from, to }
        | Statement::Borrow { from, to }
        | Statement::BorrowMut { from, to } = stmt
        {
            let length = *lengths.get(from).ok_or("missing array length")?;
            lengths.insert(to.clone(), length);
        }
        match stmt {
            Statement::Spawn { name, call } => {
                let Expr::Call(function, args) = call else {
                    return Err("invalid spawn call".into());
                };
                for (index, arg) in args.iter().enumerate() {
                    out.push_str(&format!(
                        " let __zorix_thread_arg_{statement_index}_{index} = {};\n",
                        rust_expr_with_raw(arg, &raw)
                    ));
                }
                let args = (0..args.len())
                    .map(|index| format!("__zorix_thread_arg_{statement_index}_{index}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                out.push_str(&format!(
                    " let v_{name} = std::thread::spawn(move || z_fn_{function}({args}));\n"
                ));
            }
            Statement::Join {
                name,
                thread,
                mutable,
            } => {
                let binding = if *mutable { "mut " } else { "" };
                out.push_str(&format!(" let {binding}v_{name}: u32 = v_{thread}.join().expect(\"spawned thread panicked\");\n"));
            }
            Statement::Alloc { name, length } => {
                lengths.insert(name.clone(), 0);
                out.push_str(&format!(" let __zorix_length_{statement_index} = {};\n assert!(__zorix_length_{statement_index} <= {MAX_DYNAMIC_LENGTH}, \"allocation length exceeds {MAX_DYNAMIC_LENGTH}\");\n let mut v_{name} = vec![0u32; __zorix_length_{statement_index} as usize].into_boxed_slice();\n", rust_expr_with_raw(length, &raw)));
            }
            Statement::Free { name } => {
                for param in &p.params {
                    if ownership.freed_owners.get(&param.name) == Some(name) {
                        out.push_str(&format!(
                            " let __zorix_freed_final_{} = *v_{name};\n",
                            param.name
                        ));
                    }
                }
                out.push_str(&format!(" drop(v_{name});\n"));
            }
            Statement::Heap { from, to } => {
                out.push_str(&format!(" let mut v_{to} = Box::new(v_{from});\n"))
            }
            Statement::Raw { from, to } => {
                raw.insert(to.clone());
                let length = lengths[to];
                if length == 0 {
                    out.push_str(&format!(" let v_{to}: *mut [u32] = &mut *v_{from};\n"));
                } else {
                    out.push_str(&format!(
                        " let v_{to}: *mut [u32; {length}] = &mut *v_{from};\n"
                    ));
                }
            }
            Statement::Move { from, to } => out.push_str(&format!(" let mut v_{to} = v_{from};\n")),
            Statement::Borrow { from, to } => out.push_str(&format!(" let v_{to} = &v_{from};\n")),
            Statement::BorrowMut { from, to } => {
                out.push_str(&format!(" let v_{to} = &mut v_{from};\n"))
            }
            Statement::End { name } => out.push_str(&format!(" let _ = v_{name};\n")),
            Statement::Let {
                name,
                ty,
                value,
                mutable,
            } => {
                let ty = match ty {
                    Ty::U32 => "u32",
                    Ty::Bool => "bool",
                    Ty::Array(_) => return Err("array locals unsupported".into()),
                };
                let binding = if *mutable { "mut " } else { "" };
                out.push_str(&format!(
                    " let {binding}v_{name}: {ty} = {};\n",
                    rust_expr_with_raw(value, &raw)
                ));
            }
            Statement::Assign { name, value } => out.push_str(&format!(
                " v_{name} = {};\n",
                rust_expr_with_raw(value, &raw)
            )),
            Statement::Store { name, index, value } => {
                let target = if raw.contains(name) {
                    format!("unsafe {{ (&mut *v_{name})[__zorix_index_{statement_index} as usize] = __zorix_value_{statement_index}; }}")
                } else {
                    format!("v_{name}[__zorix_index_{statement_index} as usize] = __zorix_value_{statement_index};")
                };
                out.push_str(&format!(" let __zorix_index_{statement_index} = {};\n let __zorix_value_{statement_index} = {};\n {target}\n", rust_expr_with_raw(index, &raw), rust_expr_with_raw(value, &raw)));
            }
        }
    }
    out.push_str(&format!(
        " let v_result = {};\n",
        rust_expr_with_raw(&p.body, &raw)
    ));
    for param in &p.params {
        if matches!(param.ty, Ty::Array(_)) {
            let owner = if let Some(owner) = ownership.final_owners.get(&param.name) {
                format!("v_{owner}")
            } else if ownership.freed_owners.contains_key(&param.name) {
                format!("__zorix_freed_final_{}", param.name)
            } else {
                return Err("missing final array owner".into());
            };
            out.push_str(&format!(
                " let __zorix_final_{} = {};\n let v_{} = __zorix_input_{};\n",
                param.name, owner, param.name, param.name
            ));
        }
    }
    out.push_str(&format!(
        " assert!({}, \"postcondition failed\");\n println!(\"{{}}\", v_result);\n}}\n",
        rust_expr(&p.post)
    ));
    Ok(out)
}
