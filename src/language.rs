use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub enum Ty {
    U32,
    Bool,
    Array(usize),
}
#[derive(Clone, Debug, Serialize)]
pub struct Param {
    pub name: String,
    pub ty: Ty,
}
#[derive(Clone, Debug, Serialize)]
pub enum Expr {
    Num(u32),
    Bool(bool),
    Var(String),
    Index(String, Box<Expr>),
    FinalIndex(String, Box<Expr>),
    Not(Box<Expr>),
    Bin(String, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}
#[derive(Clone, Debug, Serialize)]
pub struct Function {
    pub name: String,
    pub params: Vec<Param>,
    pub pre: Expr,
    pub post: Expr,
    pub body: Expr,
}
#[derive(Clone, Debug, Serialize)]
pub enum Statement {
    Move {
        from: String,
        to: String,
    },
    Borrow {
        from: String,
        to: String,
    },
    BorrowMut {
        from: String,
        to: String,
    },
    End {
        name: String,
    },
    Let {
        name: String,
        ty: Ty,
        value: Expr,
        mutable: bool,
    },
    Assign {
        name: String,
        value: Expr,
    },
    Store {
        name: String,
        index: Expr,
        value: Expr,
    },
}
#[derive(Clone, Debug, Serialize)]
pub struct Program {
    pub functions: Vec<Function>,
    pub params: Vec<Param>,
    pub pre: Expr,
    pub post: Expr,
    pub statements: Vec<Statement>,
    pub body: Expr,
}

fn lex(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            let start = i;
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
            continue;
        }
        if i + 1 < chars.len() {
            let pair: String = chars[i..i + 2].iter().collect();
            if ["->", "==", "!=", "<=", ">=", "&&", "||"].contains(&pair.as_str()) {
                out.push(pair);
                i += 2;
                continue;
            }
        }
        if "(){}[],:;+-<>=*/%!".contains(c) {
            out.push(c.to_string());
            i += 1;
            continue;
        }
        return Err(format!("unsupported character {c:?} at character {i}"));
    }
    Ok(out)
}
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

fn parse_u32_literal(token: &str) -> Result<u32, String> {
    if token.starts_with('_')
        || token.ends_with('_')
        || token.contains("__")
        || !token.chars().all(|c| c.is_ascii_digit() || c == '_')
    {
        return Err("invalid u32 literal".into());
    }
    token
        .replace('_', "")
        .parse::<u32>()
        .map_err(|_| "invalid u32 literal".into())
}

pub fn parse(s: &str) -> Result<Program, String> {
    let mut p = Parser {
        t: lex(s)?,
        i: 0,
        allow_final: false,
    };
    let mut functions = Vec::new();
    while p.peek() == "fn" && p.t.get(p.i + 1).is_some_and(|s| s != "main") {
        p.need("fn")?;
        let name = p.ident()?;
        if reserved(&name) || functions.iter().any(|f: &Function| f.name == name) {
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
        if type_of(&pre, &env, &functions)? != Ty::Bool {
            return Err(format!("requires of {name} must be boolean"));
        }
        if type_of(&body, &env, &functions)? != Ty::U32 {
            return Err(format!("return of {name} must be u32"));
        }
        env.insert("result".into(), Ty::U32);
        if type_of(&post, &env, &functions)? != Ty::Bool {
            return Err(format!("ensures of {name} must be boolean"));
        }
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
                "result", "true", "false", "if", "else", "fn", "main", "requires", "ensures",
                "return", "u32", "bool", "let", "move", "borrow", "end", "mut", "repeat", "final",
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
        if p.eat("end") {
            let name = p.ident()?;
            p.need(";")?;
            statements.push(Statement::End { name });
        } else if p.peek() == "let" {
            p.need("let")?;
            let mutable = p.eat("mut");
            let to = p.ident()?;
            if [
                "result", "true", "false", "if", "else", "fn", "main", "requires", "ensures",
                "return", "u32", "bool", "let", "move", "borrow", "end", "mut", "repeat", "final",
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
            let exclusive = op == "borrow" && p.eat("mut");
            let from = p.ident()?;
            p.need(";")?;
            statements.push(match op.as_str() {
                "move" => Statement::Move { from, to },
                "borrow" if exclusive => Statement::BorrowMut { from, to },
                "borrow" => Statement::Borrow { from, to },
                _ => return Err(format!("expected move or borrow, got {op}")),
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
    if type_of(&pre, &env, &functions)? != Ty::Bool {
        return Err("requires must be boolean".into());
    }
    let ownership = crate::ownership::analyze(&params, &statements)?;
    let mut body_env = env.clone();
    let mut mutable_locals = std::collections::HashSet::new();
    let mut local_index = 0;
    for statement in &statements {
        if let Statement::Let {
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
            if type_of(value, &local_env, &functions)? != *ty {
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
            if Some(&type_of(value, &local_env, &functions)?) != body_env.get(name) {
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
            if type_of(index, &local_env, &functions)? != Ty::U32
                || type_of(value, &local_env, &functions)? != Ty::U32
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
    if type_of(&body, &body_env, &functions)? != Ty::U32 {
        return Err("return expression must be u32".into());
    }
    env.insert("result".into(), Ty::U32);
    if type_of(&post, &env, &functions)? != Ty::Bool {
        return Err("ensures must be boolean".into());
    }
    Ok(Program {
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
            "result", "true", "false", "if", "else", "fn", "main", "requires", "ensures", "return",
            "u32", "bool", "let", "move", "borrow", "end", "mut", "repeat", "final",
        ]
        .contains(&name)
}
fn type_of(e: &Expr, env: &HashMap<String, Ty>, functions: &[Function]) -> Result<Ty, String> {
    match e {
        Expr::Num(_) => Ok(Ty::U32),
        Expr::Bool(_) => Ok(Ty::Bool),
        Expr::Not(e) => {
            if type_of(e, env, functions)? == Ty::Bool {
                Ok(Ty::Bool)
            } else {
                Err("! requires a boolean operand".into())
            }
        }
        Expr::Var(v) => match env.get(v) {
            Some(Ty::U32) => Ok(Ty::U32),
            Some(Ty::Bool) => Ok(Ty::Bool),
            Some(_) => Err(format!("array {v} must be indexed")),
            None => Err(format!("unknown variable {v}")),
        },
        Expr::Index(v, idx) | Expr::FinalIndex(v, idx) => {
            if !matches!(env.get(v), Some(Ty::Array(_))) {
                return Err(format!("{v} is not an array"));
            }
            if type_of(idx, env, functions)? != Ty::U32 {
                return Err("index must be u32".into());
            }
            Ok(Ty::U32)
        }
        Expr::Bin(op, a, b) => {
            let ta = type_of(a, env, functions)?;
            let tb = type_of(b, env, functions)?;
            match op.as_str() {
                "+" | "-" | "*" | "/" | "%" if ta == Ty::U32 && tb == Ty::U32 => Ok(Ty::U32),
                "<" | "<=" | ">" | ">=" if ta == Ty::U32 && tb == Ty::U32 => Ok(Ty::Bool),
                "==" | "!=" if ta == tb && ta != Ty::Array(0) => Ok(Ty::Bool),
                "&&" | "||" if ta == Ty::Bool && tb == Ty::Bool => Ok(Ty::Bool),
                _ => Err(format!("invalid operands for {op}")),
            }
        }
        Expr::If(c, a, b) => {
            let ct = type_of(c, env, functions)?;
            let at = type_of(a, env, functions)?;
            let bt = type_of(b, env, functions)?;
            if ct != Ty::Bool || at != bt {
                Err("if requires a boolean condition and branches of the same type".into())
            } else {
                Ok(at)
            }
        }
        Expr::Call(name, args) => {
            let f = functions
                .iter()
                .find(|f| f.name == *name)
                .ok_or_else(|| format!("unknown or forward/recursive function {name}"))?;
            if args.len() != f.params.len() {
                return Err(format!("incorrect argument count for {name}"));
            }
            for arg in args {
                if type_of(arg, env, functions)? != Ty::U32 {
                    return Err(format!("arguments to {name} must be u32"));
                }
            }
            Ok(Ty::U32)
        }
    }
}
fn rust_expr(e: &Expr) -> String {
    match e {
        Expr::Num(n) => format!("{n}u32"),
        Expr::Bool(b) => b.to_string(),
        Expr::Not(inner) => format!("(!{})", rust_expr(inner)),
        Expr::Var(s) => format!("v_{s}"),
        Expr::Index(s, i) => format!("v_{s}[({}) as usize]", rust_expr(i)),
        Expr::FinalIndex(s, i) => format!("__zorix_final_{s}[({}) as usize]", rust_expr(i)),
        Expr::Bin(op, a, b) => match op.as_str() {
            "+" => format!(
                "({}).checked_add({}).expect(\"u32 overflow\")",
                rust_expr(a),
                rust_expr(b)
            ),
            "-" => format!(
                "({}).checked_sub({}).expect(\"u32 underflow\")",
                rust_expr(a),
                rust_expr(b)
            ),
            "*" => format!(
                "({}).checked_mul({}).expect(\"u32 overflow\")",
                rust_expr(a),
                rust_expr(b)
            ),
            "/" => format!(
                "({}).checked_div({}).expect(\"division by zero\")",
                rust_expr(a),
                rust_expr(b)
            ),
            "%" => format!(
                "({}).checked_rem({}).expect(\"remainder by zero\")",
                rust_expr(a),
                rust_expr(b)
            ),
            _ => format!("({} {} {})", rust_expr(a), op, rust_expr(b)),
        },
        Expr::If(c, a, b) => format!(
            "(if {} {{ {} }} else {{ {} }})",
            rust_expr(c),
            rust_expr(a),
            rust_expr(b)
        ),
        Expr::Call(name, args) => format!(
            "z_fn_{name}({})",
            args.iter().map(rust_expr).collect::<Vec<_>>().join(", ")
        ),
    }
}
pub fn emit_rust(p: &Program, verified: bool) -> Result<String, String> {
    let mut out = String::new();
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
    for (statement_index, stmt) in p.statements.iter().enumerate() {
        match stmt {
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
                    rust_expr(value)
                ));
            }
            Statement::Assign { name, value } => {
                out.push_str(&format!(" v_{name} = {};\n", rust_expr(value)))
            }
            Statement::Store { name, index, value } => {
                out.push_str(&format!(" let __zorix_index_{statement_index} = {};\n let __zorix_value_{statement_index} = {};\n v_{name}[__zorix_index_{statement_index} as usize] = __zorix_value_{statement_index};\n", rust_expr(index), rust_expr(value)));
            }
        }
    }
    out.push_str(&format!(" let v_result = {};\n", rust_expr(&p.body)));
    for param in &p.params {
        if matches!(param.ty, Ty::Array(_)) {
            let owner = ownership
                .final_owners
                .get(&param.name)
                .ok_or("missing final array owner")?;
            out.push_str(&format!(
                " let __zorix_final_{} = v_{};\n let v_{} = __zorix_input_{};\n",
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
