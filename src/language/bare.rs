//! Freestanding scalar code generation for linkable x86-64 objects.
use super::ast::{Expr, Program, Statement, Ty};

fn expr(e: &Expr) -> Result<String, String> {
    Ok(match e {
        Expr::Num(n) => format!("{n}u32"),
        Expr::Bool(b) => b.to_string(),
        Expr::Var(name) => format!("v_{name}"),
        Expr::Not(value) => format!("(!{})", expr(value)?),
        Expr::If(c, yes, no) => format!(
            "(if {} {{ {} }} else {{ {} }})",
            expr(c)?,
            expr(yes)?,
            expr(no)?
        ),
        Expr::Call(name, args) => format!(
            "z_fn_{name}({})",
            args.iter()
                .map(expr)
                .collect::<Result<Vec<_>, _>>()?
                .join(", ")
        ),
        Expr::Bin(op, a, b) => {
            let a = expr(a)?;
            let b = expr(b)?;
            match op.as_str() {
                "+" | "-" | "*" | "/" | "%" => {
                    let method = match op.as_str() {
                        "+" => "checked_add",
                        "-" => "checked_sub",
                        "*" => "checked_mul",
                        "/" => "checked_div",
                        _ => "checked_rem",
                    };
                    format!("(match ({a}).{method}({b}) {{ Some(value) => value, None => __zorix_trap() }})")
                }
                _ => format!("({a} {op} {b})"),
            }
        }
        Expr::Index(..) | Expr::FinalIndex(..) => {
            return Err("bare target does not support arrays".into())
        }
    })
}

pub fn valid_export_symbol(symbol: &str) -> bool {
    symbol.len() <= 96
        && !symbol.starts_with("__")
        && !symbol.starts_with("ZORIX_VERIFICATION_STATUS")
        && symbol
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && symbol
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn emit_bare(
    p: &Program,
    verified: bool,
    entry: &str,
    export: Option<&str>,
) -> Result<String, String> {
    if p.params.iter().any(|param| param.ty != Ty::U32) {
        return Err("bare target supports only u32 parameters".into());
    }
    if entry == "interrupt-callback" && p.params.len() != 1 {
        return Err("interrupt callback requires exactly one u32 vector parameter".into());
    }
    let default_symbol = if entry == "interrupt-callback" {
        "zorix_interrupt_dispatch"
    } else {
        "zorix_entry"
    };
    if export.is_some_and(|name| !valid_export_symbol(name)) {
        return Err("invalid bare export symbol".into());
    }
    let symbol = export.unwrap_or(default_symbol);
    let status_symbol = if export.is_some() {
        format!("ZORIX_VERIFICATION_STATUS_{symbol}")
    } else {
        "ZORIX_VERIFICATION_STATUS".into()
    };
    if p.externs
        .iter()
        .any(|f| f.name == symbol || f.name == status_symbol)
    {
        return Err("external symbol conflicts with a bare target export".into());
    }
    let mut out = String::from("#![no_std]\n#[inline(never)] fn __zorix_trap() -> ! { unsafe { core::arch::asm!(\"ud2\", options(noreturn, nostack)); } }\n");
    out.push_str(&super::hardware::emit(p, true, verified)?);
    out.push_str(&format!(
        "#[export_name = {status_symbol:?}] pub static __ZORIX_STATUS: u8 = {};\n",
        u8::from(verified)
    ));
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
            .map(|param| format!("v_{}: u32", param.name))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("fn z_fn_{}({params}) -> u32 {{ if !({}) {{ __zorix_trap(); }} let v_result = {}; if !({}) {{ __zorix_trap(); }} v_result }}\n", f.name, expr(&f.pre)?, expr(&f.body)?, expr(&f.post)?));
    }
    let params = p
        .params
        .iter()
        .map(|param| format!("v_{}: u32", param.name))
        .collect::<Vec<_>>()
        .join(", ");
    out.push_str(&format!("#[export_name = {symbol:?}] pub extern \"sysv64\" fn __zorix_export({params}) -> u32 {{\n if !({}) {{ __zorix_trap(); }}\n", expr(&p.pre)?));
    for statement in &p.statements {
        match statement {
            Statement::Let {
                name,
                ty,
                value,
                mutable,
            } => {
                let ty = match ty {
                    Ty::U32 => "u32",
                    Ty::Bool => "bool",
                    _ => return Err("bare target does not support array locals".into()),
                };
                let mutable = if *mutable { "mut " } else { "" };
                out.push_str(&format!(
                    " let {mutable}v_{name}: {ty} = {};\n",
                    expr(value)?
                ));
            }
            Statement::Assign { name, value } => {
                out.push_str(&format!(" v_{name} = {};\n", expr(value)?))
            }
            _ => return Err("bare target supports only scalar statements".into()),
        }
    }
    out.push_str(&format!(
        " let v_result = {};\n if !({}) {{ __zorix_trap(); }}\n v_result\n}}\n",
        expr(&p.body)?,
        expr(&p.post)?
    ));
    Ok(out)
}
