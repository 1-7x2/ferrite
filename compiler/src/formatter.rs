//! Canonical line-based formatter for Ferrite.
//! Deterministic, idempotent, preserves comments and line structure.

use crate::lexer::is_keyword;

const SYMBOLS: &[&str] = &[
    "->", "=>", "==", "!=", "<=", ">=", "{", "}", "(", ")", "[", "]", ",", ":", ".", "=", "<", ">",
    "+", "-", "*", "/", "%", ";",
];
const TYPE_CTORS: &[&str] = &["List", "Map", "Maybe", "Set", "Arena", "Handle", "Channel"];
const BINARY_OPS: &[&str] = &[
    "=", "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "%", "->", "=>", "and", "or",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct FTok {
    kind: &'static str,
    val: String,
}

fn tokenize_line(line: &str) -> Vec<FTok> {
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut toks = Vec::new();
    let mut i = 0;

    while i < n {
        let c = chars[i];
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            continue;
        }
        if c == '#' {
            let rest: String = chars[i..].iter().collect();
            toks.push(FTok {
                kind: "comment",
                val: rest.trim_end().to_string(),
            });
            break;
        }
        if c == '"' {
            let start = i;
            let mut j = i + 1;
            while j < n {
                if chars[j] == '\\' && j + 1 < n {
                    j += 2;
                    continue;
                }
                if chars[j] == '"' {
                    j += 1;
                    break;
                }
                j += 1;
            }
            toks.push(FTok {
                kind: "str",
                val: chars[start..j].iter().collect(),
            });
            i = j;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < n && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let kind = if is_keyword(&word) { "kw" } else { "ident" };
            toks.push(FTok { kind, val: word });
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < n && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < n && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                while i < n && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            toks.push(FTok {
                kind: "num",
                val: chars[start..i].iter().collect(),
            });
            continue;
        }
        let mut matched = None;
        for &sym in SYMBOLS {
            let sc: Vec<char> = sym.chars().collect();
            if i + sc.len() <= n && chars[i..i + sc.len()] == sc[..] {
                matched = Some((sym, sc.len()));
                break;
            }
        }
        if let Some((sym, slen)) = matched {
            toks.push(FTok {
                kind: "sym",
                val: sym.to_string(),
            });
            i += slen;
        } else {
            toks.push(FTok {
                kind: "other",
                val: c.to_string(),
            });
            i += 1;
        }
    }
    toks
}

fn wordlike(tok: &FTok) -> bool {
    matches!(tok.kind, "ident" | "num" | "str" | "kw")
}

fn is_unary_minus(code: &[FTok], idx: usize) -> bool {
    if code[idx].kind != "sym" || code[idx].val != "-" {
        return false;
    }
    if idx == 0 {
        return true;
    }
    let prev = &code[idx - 1];
    if prev.kind == "kw" {
        return true;
    }
    if matches!(prev.val.as_str(), "(" | "[" | "{" | "," | ":") {
        return true;
    }
    BINARY_OPS.contains(&prev.val.as_str())
}

fn space_between(
    prev: &FTok,
    cur: &FTok,
    prev_generic: bool,
    cur_generic: bool,
    prev_unary: bool,
) -> bool {
    let (pk, pv) = (prev.kind, prev.val.as_str());
    let (ck, cv) = (cur.kind, cur.val.as_str());

    if cur_generic && cv == "<" {
        return false;
    }
    if prev_generic && pv == "<" {
        return false;
    }
    if cur_generic && cv == ">" {
        return false;
    }

    if matches!(cv, "," | ":" | ")" | "]" | "." | ";") {
        return false;
    }
    if matches!(pv, "(" | "[" | ".") {
        return false;
    }
    if pv == "," || pv == ":" {
        return true;
    }
    if cv == "." {
        return false;
    }

    if cv == "{" {
        return !matches!(pv, "(" | "[" | "{" | ".");
    }
    if pv == "{" {
        return cv != "}";
    }
    if cv == "}" {
        return pv != "{";
    }
    if pv == "}" {
        return true;
    }

    if prev_generic && pv == ">" {
        return !matches!(cv, "(" | "[" | ">");
    }

    if cv == "(" {
        return pk == "kw" || BINARY_OPS.contains(&pv);
    }
    if cv == "[" {
        if matches!(pk, "ident" | "num" | "str") {
            return false;
        }
        return !matches!(pv, ")" | "]" | ">");
    }

    if prev_unary {
        return false;
    }

    if BINARY_OPS.contains(&cv) || BINARY_OPS.contains(&pv) {
        return true;
    }

    if matches!(pv, ")" | "]" | "}") {
        return wordlike(cur) || ck == "kw";
    }
    if wordlike(prev) && wordlike(cur) {
        return true;
    }
    if wordlike(prev) && ck == "kw" {
        return true;
    }
    if pk == "kw" && wordlike(cur) {
        return true;
    }
    false
}

fn format_code_tokens(code: &[FTok]) -> String {
    let n = code.len();
    let mut is_generic = vec![false; n];
    let mut gdepth = 0usize;
    for i in 0..n {
        if code[i].kind == "sym"
            && code[i].val == "<"
            && i > 0
            && code[i - 1].kind == "ident"
            && TYPE_CTORS.contains(&code[i - 1].val.as_str())
        {
            gdepth += 1;
            is_generic[i] = true;
        } else if code[i].kind == "sym" && code[i].val == ">" && gdepth > 0 {
            gdepth -= 1;
            is_generic[i] = true;
        }
    }

    let mut out = String::new();
    let mut prev: Option<&FTok> = None;
    let mut prev_generic = false;
    let mut prev_unary = false;
    for i in 0..n {
        let tok = &code[i];
        let cur_generic = is_generic[i];
        let cur_unary = is_unary_minus(code, i);
        if let Some(p) = prev {
            if space_between(p, tok, prev_generic, cur_generic, prev_unary) {
                out.push(' ');
            }
        }
        out.push_str(&tok.val);
        prev = Some(tok);
        prev_generic = cur_generic;
        prev_unary = cur_unary;
    }
    out
}

pub fn format_source(raw_src: &str) -> String {
    let src = raw_src
        .strip_prefix('\u{feff}')
        .unwrap_or(raw_src)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut out: Vec<String> = Vec::new();
    let mut depth: isize = 0;

    for raw in src.split('\n') {
        let line = raw.trim();
        if line.is_empty() {
            if matches!(out.last(), Some(prev) if !prev.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        let mut toks = tokenize_line(line);
        let mut comment = None;
        if matches!(toks.last(), Some(t) if t.kind == "comment") {
            comment = toks.pop().map(|t| t.val);
        }
        if toks.is_empty() {
            out.push(format!(
                "{}{}",
                "    ".repeat(depth.max(0) as usize),
                comment.unwrap_or_default()
            ));
            continue;
        }
        let mut leading_closers = 0isize;
        while (leading_closers as usize) < toks.len()
            && toks[leading_closers as usize].kind == "sym"
            && toks[leading_closers as usize].val == "}"
        {
            leading_closers += 1;
        }
        let indent = (depth - leading_closers).max(0) as usize;
        let opens = toks
            .iter()
            .filter(|t| t.kind == "sym" && t.val == "{")
            .count() as isize;
        let closes = toks
            .iter()
            .filter(|t| t.kind == "sym" && t.val == "}")
            .count() as isize;
        depth = (depth + opens - closes).max(0);
        let mut code = format_code_tokens(&toks);
        if let Some(c) = comment {
            code.push_str("  ");
            code.push_str(&c);
        }
        out.push(format!("{}{}", "    ".repeat(indent), code));
    }

    while matches!(out.last(), Some(s) if s.is_empty()) {
        out.pop();
    }
    if out.is_empty() {
        String::new()
    } else {
        let mut s = out.join("\n");
        s.push('\n');
        s
    }
}
