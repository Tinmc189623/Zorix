pub(super) fn lex(s: &str) -> Result<Vec<String>, String> {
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

pub(super) fn parse_u32_literal(token: &str) -> Result<u32, String> {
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
