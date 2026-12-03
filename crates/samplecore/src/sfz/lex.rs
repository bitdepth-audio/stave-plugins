//! SFZ text to tokens: headers and `opcode=value` pairs, with their
//! lines. Comments (`//` and `/* */`) are dropped; `#define` and
//! `#include` are the parser's.

/// One token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    Header(String),
    Opcode { name: String, value: String },
    Define { name: String, value: String },
    Include(String),
}

/// A token and the line (1-based) it starts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lexed {
    pub token: Token,
    pub line: u32,
}

/// Why text does not tokenize.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexError {
    pub line: u32,
    pub reason: String,
}

fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                // Keep the line count.
                if b[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i += 2;
        } else {
            let ch = text[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// Where in `s` (from `from`) the next `name=` starts after whitespace,
/// or a header: a value ends there.
fn value_end(s: &str, from: usize) -> usize {
    let b = s.as_bytes();
    let mut i = from;
    while i < b.len() {
        if b[i] == b'<' {
            return i;
        }
        if b[i].is_ascii_whitespace() {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_whitespace() {
                j += 1;
            }
            let mut k = j;
            while k < b.len() && is_name(b[k] as char) {
                k += 1;
            }
            if k > j && b.get(k) == Some(&b'=') {
                return i;
            }
            if b.get(j) == Some(&b'<') {
                return i;
            }
        }
        i += 1;
    }
    b.len()
}

/// Tokenize `text`.
pub fn lex(text: &str) -> Result<Vec<Lexed>, LexError> {
    let text = strip_comments(text);
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line_no = n as u32 + 1;
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("#define") {
            let mut it = rest.split_whitespace();
            let (Some(name), Some(value)) = (it.next(), it.next()) else {
                return Err(LexError { line: line_no, reason: "#define needs a $name and a value".into() });
            };
            if !name.starts_with('$') {
                return Err(LexError { line: line_no, reason: format!("#define name {name} must start with $") });
            }
            out.push(Lexed { token: Token::Define { name: name.into(), value: value.into() }, line: line_no });
            continue;
        }
        if let Some(rest) = t.strip_prefix("#include") {
            let path = rest.trim().trim_matches('"');
            if path.is_empty() {
                return Err(LexError { line: line_no, reason: "#include needs a \"path\"".into() });
            }
            out.push(Lexed { token: Token::Include(path.into()), line: line_no });
            continue;
        }
        if t.starts_with('#') {
            return Err(LexError { line: line_no, reason: format!("unknown directive {}", t.split_whitespace().next().unwrap_or(t)) });
        }
        let b = line.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            if c.is_ascii_whitespace() {
                i += 1;
            } else if c == b'<' {
                let Some(close) = line[i..].find('>') else {
                    return Err(LexError { line: line_no, reason: "a header without its >".into() });
                };
                out.push(Lexed { token: Token::Header(line[i + 1..i + close].trim().into()), line: line_no });
                i += close + 1;
            } else {
                let Some(eq) = line[i..].find('=') else {
                    return Err(LexError { line: line_no, reason: format!("expected opcode=value at '{}'", line[i..].trim()) });
                };
                let name = line[i..i + eq].trim();
                if name.is_empty() || !name.chars().all(is_name) {
                    return Err(LexError { line: line_no, reason: format!("bad opcode name '{name}'") });
                }
                let start = i + eq + 1;
                let end = value_end(line, start);
                let value = line[start..end].trim();
                out.push(Lexed { token: Token::Opcode { name: name.into(), value: value.into() }, line: line_no });
                i = end;
            }
        }
    }
    Ok(out)
}
