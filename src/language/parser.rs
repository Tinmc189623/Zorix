use super::{
    ast::*,
    lexer::{lex, parse_u32_literal},
    typecheck::type_of,
};
use std::collections::HashMap;

struct Parser {
    t: Vec<String>,
    i: usize,
    allow_final: bool,
}
impl Parser {
    fn peek(&self) -> &str {
        self.t.get(self.i).map(String::as_str).unwrap_or("<eof>")
    }
    fn take(&mut self) -> String {
        let s = self.peek().to_string();
        if self.i < self.t.len() {
            self.i += 1;
        }
        s
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek() == s {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> Result<(), String> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(format!(
                "expected {s}, got {} at token {}",
                self.peek(),
                self.i
            ))
        }
    }
    fn ident(&mut self) -> Result<String, String> {
        let s = self.take();
        if s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            Ok(s)
        } else {
            Err(format!("expected identifier, got {s}"))
        }
    }
    fn ty(&mut self) -> Result<Ty, String> {
        if self.eat("u32") {
            Ok(Ty::U32)
        } else if self.eat("[") {
            self.need("u32")?;
            self.need(";")?;
            let n = parse_u32_literal(&self.take()).map_err(|_| "expected array length")? as usize;
            if !(1..=32).contains(&n) {
                return Err("array length must be 1..=32".into());
            }
            self.need("]")?;
            Ok(Ty::Array(n))
        } else {
            Err(format!("unsupported parameter type {}", self.peek()))
        }
    }
    fn expr(&mut self, min: u8) -> Result<Expr, String> {
        let mut lhs = if self.eat("!") {
            Expr::Not(Box::new(self.expr(7)?))
        } else if self.eat("if") {
            let c = self.expr(0)?;
            self.need("{")?;
            let a = self.expr(0)?;
            self.need("}")?;
            self.need("else")?;
            self.need("{")?;
            let b = self.expr(0)?;
            self.need("}")?;
            Expr::If(Box::new(c), Box::new(a), Box::new(b))
        } else if self.eat("(") {
            let e = self.expr(0)?;
            self.need(")")?;
            e
        } else if self.eat("final") {
            if !self.allow_final {
                return Err("final is only allowed in the entry postcondition".into());
            }
            self.need("(")?;
            let name = self.ident()?;
            self.need("[")?;
            let index = self.expr(0)?;
            self.need("]")?;
            self.need(")")?;
            Expr::FinalIndex(name, Box::new(index))
        } else if self.eat("true") {
            Expr::Bool(true)
        } else if self.eat("false") {
            Expr::Bool(false)
        } else if self
            .peek()
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
        {
            Expr::Num(parse_u32_literal(&self.take())?)
        } else {
            let name = self.ident()?;
            if self.eat("(") {
                let mut args = Vec::new();
                if !self.eat(")") {
                    loop {
                        args.push(self.expr(0)?);
                        if args.len() > 16 {
                            return Err("at most 16 call arguments are supported".into());
                        }
                        if self.eat(")") {
                            break;
                        }
                        self.need(",")?;
                        if self.eat(")") {
                            break;
                        }
                    }
                }
                Expr::Call(name, args)
            } else if self.eat("[") {
                let index = self.expr(0)?;
                self.need("]")?;
                Expr::Index(name, Box::new(index))
            } else {
                Expr::Var(name)
            }
        };
        loop {
            let prec = match self.peek() {
                "||" => 1,
                "&&" => 2,
                "==" | "!=" => 3,
                "<" | "<=" | ">" | ">=" => 4,
                "+" | "-" => 5,
                "*" | "/" | "%" => 6,
                _ => 0,
            };
            if prec == 0 || prec < min {
                break;
            }
            let op = self.take();
            let rhs = self.expr(prec + 1)?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }
    fn assignment(&mut self) -> Result<Statement, String> {
        let name = self.ident()?;
        let index = if self.eat("[") {
            let index = self.expr(0)?;
            self.need("]")?;
            Some(index)
        } else {
            None
        };
        self.need("=")?;
        let value = self.expr(0)?;
        self.need(";")?;
        Ok(if let Some(index) = index {
            Statement::Store { name, index, value }
        } else {
            Statement::Assign { name, value }
        })
    }
}

pub fn parse(s: &str) -> Result<Program, String> {
    let mut p = Parser {
        t: lex(s)?,
        i: 0,
        allow_final: false,
    };
    let mut functions = Vec::new();
    let mut externs = Vec::new();
    let mut intrinsics = Vec::new();
    let mut signatures = HashMap::new();
    while p.peek() == "extern" || p.peek() == "intrinsic" {
        let privileged = p.take() == "intrinsic";
        p.need("fn")?;
        let name = p.ident()?;
        if reserved(&name) || signatures.contains_key(&name) {
            return Err(format!("reserved or duplicate function {name}"));
        }
        p.need("(")?;
        let mut params = Vec::new();
        let mut names = std::collections::HashSet::new();
        if !p.eat(")") {
            loop {
                let param = p.ident()?;
                if reserved(&param) || !names.insert(param.clone()) {
                    return Err(format!("reserved or duplicate parameter {param}"));
                }
                p.need(":")?;
                p.need("u32")?;
                params.push(Param {
                    name: param,
                    ty: Ty::U32,
                });
                if params.len() > 16 {
                    return Err("at most 16 function parameters are supported".into());
                }
                if p.eat(")") {
                    break;
                }
                p.need(",")?;
                if p.eat(")") {
                    break;
                }
            }
        }
        p.need("->")?;
        p.need("u32")?;
        p.need(";")?;
        if privileged {
            let arity = match name.as_str() {
                "io_read8" | "irq_restore" => 1,
                "io_write8" | "mmio_read32" => 2,
                "mmio_write32" => 3,
                "irq_save_disable" => 0,
                _ => return Err(format!("unsupported intrinsic {name}")),
            };
            if params.len() != arity {
                return Err(format!("incorrect intrinsic signature for {name}"));
            }
        }
        signatures.insert(name.clone(), params.len());
        if privileged {
            intrinsics.push(ExternalFunction { name, params });
        } else {
            externs.push(ExternalFunction { name, params });
        }
        if externs.len() > 32 {
            return Err("at most 32 external functions are supported".into());
        }
    }
    while p.peek() == "fn" && p.t.get(p.i + 1).is_some_and(|s| s != "main") {
        p.need("fn")?;
        let name = p.ident()?;
        if reserved(&name) || signatures.contains_key(&name) {
            return Err(format!("reserved or duplicate function {name}"));
        }
        if functions.len() >= 32 {
            return Err("at most 32 helper functions are supported".into());
        }
        p.need("(")?;
        let mut params = Vec::new();
        let mut env = HashMap::new();
        if !p.eat(")") {
            loop {
                let param = p.ident()?;
                if reserved(&param) || env.insert(param.clone(), Ty::U32).is_some() {
                    return Err(format!("reserved or duplicate parameter {param}"));
                }
                p.need(":")?;
                p.need("u32")?;
                params.push(Param {
                    name: param,
                    ty: Ty::U32,
                });
                if params.len() > 16 {
                    return Err("at most 16 function parameters are supported".into());
                }
                if p.eat(")") {
                    break;
                }
                p.need(",")?;
                if p.eat(")") {
                    break;
                }
            }
        }
        p.need("->")?;
        p.need("u32")?;
        p.need("requires")?;
        p.need("{")?;
        let pre = p.expr(0)?;
        p.need("}")?;
        p.need("ensures")?;
        p.need("{")?;
        let post = p.expr(0)?;
        p.need("}")?;
        p.need("{")?;
        p.need("return")?;
        let body = p.expr(0)?;
        p.need(";")?;
        p.need("}")?;
        if contains_call(&pre) || contains_call(&post) {
            return Err("function calls in contracts are not supported".into());
        }
        if type_of(&pre, &env, &signatures)? != Ty::Bool {
            return Err(format!("requires of {name} must be boolean"));
        }
        if type_of(&body, &env, &signatures)? != Ty::U32 {
            return Err(format!("return of {name} must be u32"));
        }
        env.insert("result".into(), Ty::U32);
        if type_of(&post, &env, &signatures)? != Ty::Bool {
            return Err(format!("ensures of {name} must be boolean"));
        }
        signatures.insert(name.clone(), params.len());
        functions.push(Function {
            name,
            params,
            pre,
            post,
            body,
        });
    }
    p.need("fn")?;
    p.need("main")?;
    p.need("(")?;
    let mut params = Vec::new();
    let mut env = HashMap::new();
    if !p.eat(")") {
        loop {
            let name = p.ident()?;
            if [
                "result",
                "true",
                "false",
                "if",
                "else",
                "fn",
                "main",
                "requires",
                "ensures",
                "return",
                "u32",
                "bool",
                "let",
                "move",
                "borrow",
                "end",
                "mut",
                "repeat",
                "final",
                "heap",
                "raw",
                "alloc",
                "free",
                "extern",
                "spawn",
                "join",
                "intrinsic",
            ]
            .contains(&name.as_str())
                || name.starts_with("__")
            {
                return Err(format!("reserved identifier {name}"));
            }
            p.need(":")?;
            let ty = p.ty()?;
            if env.insert(name.clone(), ty.clone()).is_some() {
                return Err(format!("duplicate parameter {name}"));
            }
            params.push(Param { name, ty });
            if p.eat(")") {
                break;
            }
            p.need(",")?;
            if p.eat(")") {
                break;
            }
        }
    }
    p.need("->")?;
    p.need("u32")?;
    p.need("requires")?;
    p.need("{")?;
    let pre = p.expr(0)?;
    p.need("}")?;
    p.need("ensures")?;
    p.need("{")?;
    p.allow_final = true;
    let post = p.expr(0)?;
    p.allow_final = false;
    p.need("}")?;
    if contains_call(&pre) || contains_call(&post) {
        return Err("function calls in contracts are not supported".into());
    }
    p.need("{")?;
    let mut statements = Vec::new();
    while p.peek() != "return" && p.peek() != "<eof>" {
        if statements.len() > 256 {
            return Err("function body exceeds 256 statements".into());
        }
        if p.eat("repeat") {
            let count = parse_u32_literal(&p.take())? as usize;
            if !(1..=32).contains(&count) {
                return Err("repeat count must be 1..=32".into());
            }
            p.need("{")?;
            let mut loop_body = Vec::new();
            while !p.eat("}") {
                if p.peek() == "<eof>" {
                    return Err("unterminated repeat body".into());
                }
                loop_body.push(p.assignment()?);
                if loop_body.len() > 256 {
                    return Err("repeat body exceeds 256 statements".into());
                }
            }
            if loop_body.is_empty() || statements.len() + loop_body.len() * count > 256 {
                return Err("repeat must contain 1..=256 expanded statements".into());
            }
            for _ in 0..count {
                statements.extend(loop_body.iter().cloned());
            }
            continue;
        }
        if p.eat("free") {
            let name = p.ident()?;
            p.need(";")?;
            statements.push(Statement::Free { name });
        } else if p.eat("end") {
            let name = p.ident()?;
            p.need(";")?;
            statements.push(Statement::End { name });
        } else if p.peek() == "let" {
            p.need("let")?;
            let mutable = p.eat("mut");
            let to = p.ident()?;
            if [
                "result",
                "true",
                "false",
                "if",
                "else",
                "fn",
                "main",
                "requires",
                "ensures",
                "return",
                "u32",
                "bool",
                "let",
                "move",
                "borrow",
                "end",
                "mut",
                "repeat",
                "final",
                "heap",
                "raw",
                "alloc",
                "free",
                "extern",
                "spawn",
                "join",
                "intrinsic",
            ]
            .contains(&to.as_str())
                || to.starts_with("__")
            {
                return Err(format!("reserved identifier {to}"));
            }
            if p.eat(":") {
                let ty = match p.take().as_str() {
                    "u32" => Ty::U32,
                    "bool" => Ty::Bool,
                    _ => return Err("local type must be u32 or bool".into()),
                };
                p.need("=")?;
                if p.eat("join") {
                    if ty != Ty::U32 {
                        return Err("join result must be u32".into());
                    }
                    let thread = p.ident()?;
                    p.need(";")?;
                    statements.push(Statement::Join {
                        name: to,
                        thread,
                        mutable,
                    });
                    continue;
                }
                let value = p.expr(0)?;
                p.need(";")?;
                statements.push(Statement::Let {
                    name: to,
                    ty,
                    value,
                    mutable,
                });
                continue;
            }
            if mutable {
                return Err("mutable local requires an explicit scalar type".into());
            }
            p.need("=")?;
            let op = p.take();
            if op == "spawn" {
                let call = p.expr(0)?;
                if !matches!(call, Expr::Call(..)) {
                    return Err("spawn requires a function call".into());
                }
                p.need(";")?;
                statements.push(Statement::Spawn { name: to, call });
                continue;
            }
            if op == "alloc" {
                p.need("(")?;
                let length = p.expr(0)?;
                p.need(")")?;
                p.need(";")?;
                statements.push(Statement::Alloc { name: to, length });
                continue;
            }
            let exclusive = op == "borrow" && p.eat("mut");
            let from = p.ident()?;
            p.need(";")?;
            statements.push(match op.as_str() {
                "move" => Statement::Move { from, to },
                "heap" => Statement::Heap { from, to },
                "raw" => Statement::Raw { from, to },
                "borrow" if exclusive => Statement::BorrowMut { from, to },
                "borrow" => Statement::Borrow { from, to },
                _ => {
                    return Err(format!(
                        "expected alloc, move, heap, raw or borrow, got {op}"
                    ))
                }
            });
        } else {
            statements.push(p.assignment()?);
        }
        if statements.len() > 256 {
            return Err("function body exceeds 256 statements".into());
        }
    }
    if statements.len() > 256 {
        return Err("function body exceeds 256 statements".into());
    }
    p.need("return")?;
    let body = p.expr(0)?;
    p.need(";")?;
    p.need("}")?;
    if p.peek() != "<eof>" {
        return Err(format!("unsupported trailing token {}", p.peek()));
    }
    if type_of(&pre, &env, &signatures)? != Ty::Bool {
        return Err("requires must be boolean".into());
    }
    let ownership = crate::ownership::analyze(&params, &statements)?;
    if (!externs.is_empty() || !intrinsics.is_empty())
        && statements
            .iter()
            .any(|s| matches!(s, Statement::Spawn { .. }))
    {
        return Err("concurrency with external or privileged declarations is unsupported".into());
    }
    let mut body_env = env.clone();
    let mut mutable_locals = std::collections::HashSet::new();
    let mut local_index = 0;
    for statement in &statements {
        if let Statement::Spawn { call, .. } = statement {
            let mut local_env = body_env.clone();
            for (alias, (_, len)) in &ownership.let_arrays[local_index] {
                local_env.insert(alias.clone(), Ty::Array(*len));
            }
            if type_of(call, &local_env, &signatures)? != Ty::U32 {
                return Err("spawn call must return u32".into());
            }
            local_index += 1;
        } else if let Statement::Join { name, mutable, .. } = statement {
            body_env.insert(name.clone(), Ty::U32);
            if *mutable {
                mutable_locals.insert(name.clone());
            }
        } else if let Statement::Alloc { length, .. } = statement {
            let mut local_env = body_env.clone();
            for (alias, (_, len)) in &ownership.let_arrays[local_index] {
                local_env.insert(alias.clone(), Ty::Array(*len));
            }
            if type_of(length, &local_env, &signatures)? != Ty::U32 {
                return Err("allocation length must be u32".into());
            }
            local_index += 1;
        } else if let Statement::Let {
            name,
            ty,
            value,
            mutable,
        } = statement
        {
            let mut local_env = body_env.clone();
            for (alias, (_, len)) in &ownership.let_arrays[local_index] {
                local_env.insert(alias.clone(), Ty::Array(*len));
            }
            if type_of(value, &local_env, &signatures)? != *ty {
                return Err(format!("local {name} has an incompatible initializer"));
            }
            body_env.insert(name.clone(), ty.clone());
            if *mutable {
                mutable_locals.insert(name.clone());
            }
            local_index += 1;
        } else if let Statement::Assign { name, value } = statement {
            if !mutable_locals.contains(name) {
                return Err(format!("assignment requires a mutable local: {name}"));
            }
            let mut local_env = body_env.clone();
            for (alias, (_, len)) in &ownership.let_arrays[local_index] {
                local_env.insert(alias.clone(), Ty::Array(*len));
            }
            if Some(&type_of(value, &local_env, &signatures)?) != body_env.get(name) {
                return Err(format!("assignment to {name} has an incompatible type"));
            }
            local_index += 1;
        } else if let Statement::Store { name, index, value } = statement {
            let mut local_env = body_env.clone();
            for (alias, (_, len)) in &ownership.let_arrays[local_index] {
                local_env.insert(alias.clone(), Ty::Array(*len));
            }
            if !matches!(local_env.get(name), Some(Ty::Array(_))) {
                return Err(format!("{name} is not an array"));
            }
            if type_of(index, &local_env, &signatures)? != Ty::U32
                || type_of(value, &local_env, &signatures)? != Ty::U32
            {
                return Err("array index and value must be u32".into());
            }
            local_index += 1;
        }
    }
    for (name, (_, len)) in &ownership.live_arrays {
        body_env.insert(name.clone(), Ty::Array(*len));
    }
    crate::ownership::check_uses(&body, &ownership)?;
    if type_of(&body, &body_env, &signatures)? != Ty::U32 {
        return Err("return expression must be u32".into());
    }
    env.insert("result".into(), Ty::U32);
    if type_of(&post, &env, &signatures)? != Ty::Bool {
        return Err("ensures must be boolean".into());
    }
    Ok(Program {
        externs,
        intrinsics,
        functions,
        params,
        pre,
        post,
        statements,
        body,
    })
}
fn contains_call(e: &Expr) -> bool {
    match e {
        Expr::Call(_, _) => true,
        Expr::Index(_, inner) | Expr::FinalIndex(_, inner) | Expr::Not(inner) => {
            contains_call(inner)
        }
        Expr::Bin(_, left, right) => contains_call(left) || contains_call(right),
        Expr::If(cond, left, right) => {
            contains_call(cond) || contains_call(left) || contains_call(right)
        }
        Expr::Num(_) | Expr::Bool(_) | Expr::Var(_) => false,
    }
}
fn reserved(name: &str) -> bool {
    name.starts_with("__")
        || [
            "result",
            "true",
            "false",
            "if",
            "else",
            "fn",
            "main",
            "requires",
            "ensures",
            "return",
            "u32",
            "bool",
            "let",
            "move",
            "borrow",
            "end",
            "mut",
            "repeat",
            "final",
            "heap",
            "raw",
            "alloc",
            "free",
            "extern",
            "spawn",
            "join",
            "intrinsic",
        ]
        .contains(&name)
}
