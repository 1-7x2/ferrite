use crate::diagnostics::{AutoFix, FerriteError};

pub const KEYWORDS: &[&str] = &[
    "fn", "let", "mut", "return", "if", "else", "while", "for", "in", "break", "continue",
    "struct", "enum", "match", "throws", "throw", "try", "catch", "and", "or", "not", "true",
    "false", "import", "test", "spawn",
];

pub const SYMBOLS: &[&str] = &[
    "->", "=>", "==", "!=", "<=", ">=", "{", "}", "(", ")", "[", "]", ",", ":", ".", "=", "<", ">",
    "+", "-", "*", "/", "%",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tok {
    pub kind: String,
    pub val: String,
    pub line: usize,
    pub col: usize,
    pub end_col: usize,
}

impl Tok {
    pub fn new(
        kind: impl Into<String>,
        val: impl Into<String>,
        line: usize,
        col: usize,
        len: usize,
    ) -> Self {
        Self {
            kind: kind.into(),
            val: val.into(),
            line,
            col,
            end_col: col + len,
        }
    }
}

pub fn is_keyword(s: &str) -> bool {
    KEYWORDS.contains(&s)
}

pub fn lex(raw_src: &str, _path: &str) -> Result<Vec<Tok>, FerriteError> {
    let src = raw_src.strip_prefix('\u{feff}').unwrap_or(raw_src);
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut toks = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;

    while i < n {
        let c = chars[i];
        if c == '\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            col += 1;
            continue;
        }
        if c == '#' {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        // Helpful small-model guard for `//` comments
        if c == '/' && i + 1 < n && chars[i + 1] == '/' {
            return Err(FerriteError::new(
                "E001",
                "Ferrite comments start with `#`, not `//`",
                line,
                col,
            )
            .why("Ferrite has one comment syntax: `#` to end of line")
            .fix("replace `//` with `#`")
            .rule("§2")
            .with_auto_fix(AutoFix {
                kind: "replace_comment".into(),
                description: "Replace `//` with `#`".into(),
                line,
                col,
                end_line: line,
                end_col: col + 2,
                replacement: "#".into(),
            }));
        }
        // Helpful small-model guard for `;`
        if c == ';' {
            return Err(FerriteError::new(
                "E001",
                "unexpected `;` — Ferrite has no semicolons",
                line,
                col,
            )
            .why("statements end at newline or block boundary; semicolons do not exist")
            .fix("remove `;`")
            .rule("§2")
            .with_auto_fix(AutoFix {
                kind: "remove_semicolon".into(),
                description: "Remove stray `;`".into(),
                line,
                col,
                end_line: line,
                end_col: col + 1,
                replacement: String::new(),
            }));
        }
        // Helpful small-model guard for `&&` / `||`
        if c == '&' && i + 1 < n && chars[i + 1] == '&' {
            return Err(FerriteError::new(
                "E001",
                "unexpected `&&` — use `and` instead",
                line,
                col,
            )
            .why("Ferrite boolean operators are `and`, `or`, `not`")
            .fix("replace `&&` with `and`")
            .rule("§7")
            .with_auto_fix(AutoFix {
                kind: "replace_and".into(),
                description: "Replace `&&` with `and`".into(),
                line,
                col,
                end_line: line,
                end_col: col + 2,
                replacement: "and".into(),
            }));
        }
        if c == '|' && i + 1 < n && chars[i + 1] == '|' {
            return Err(
                FerriteError::new("E001", "unexpected `||` — use `or` instead", line, col)
                    .why("Ferrite boolean operators are `and`, `or`, `not`")
                    .fix("replace `||` with `or`")
                    .rule("§7")
                    .with_auto_fix(AutoFix {
                        kind: "replace_or".into(),
                        description: "Replace `||` with `or`".into(),
                        line,
                        col,
                        end_line: line,
                        end_col: col + 2,
                        replacement: "or".into(),
                    }),
            );
        }
        // Helpful small-model guard for `::` (Rust path separator)
        if c == ':' && i + 1 < n && chars[i + 1] == ':' {
            return Err(FerriteError::new(
                "E001",
                "Ferrite uses `.` instead of `::` (e.g. `Maybe.Some(x)`, `Shape.Circle(r)`)",
                line,
                col,
            )
            .why("enum variants and Maybe use dot syntax in Ferrite")
            .fix("replace `::` with `.`")
            .rule("§4")
            .with_auto_fix(AutoFix {
                kind: "replace_coloncolon".into(),
                description: "Replace `::` with `.`".into(),
                line,
                col,
                end_line: line,
                end_col: col + 2,
                replacement: ".".into(),
            }));
        }
        // Helpful small-model guard for `vec![` (Rust macro)
        if c == 'v'
            && i + 4 < n
            && chars[i + 1] == 'e'
            && chars[i + 2] == 'c'
            && chars[i + 3] == '!'
            && chars[i + 4] == '['
        {
            return Err(FerriteError::new(
                "E001",
                "Ferrite has no `vec![...]` macro — use plain `[...]` list literals",
                line,
                col,
            )
            .why("list literals are written `[a, b, c]` (or `List<T>()` when empty)")
            .fix("replace `vec![` with `[`")
            .rule("§3")
            .with_auto_fix(AutoFix {
                kind: "replace_vecmac".into(),
                description: "Replace `vec![` with `[`".into(),
                line,
                col,
                end_line: line,
                end_col: col + 5,
                replacement: "[".into(),
            }));
        }
        // Helpful small-model guard for `println!(` (Rust macro)
        if c == 'p' && i + 8 < n && chars[i..i + 9].iter().collect::<String>() == "println!(" {
            return Err(FerriteError::new(
                "E001",
                "Ferrite uses `print(...)` instead of `println!(...)`",
                line,
                col,
            )
            .why("Ferrite has no macros; `print(x)` prints one line")
            .fix("replace `println!(` with `print(`")
            .rule("§8")
            .with_auto_fix(AutoFix {
                kind: "replace_println".into(),
                description: "Replace `println!(` with `print(`".into(),
                line,
                col,
                end_line: line,
                end_col: col + 9,
                replacement: "print(".into(),
            }));
        }
        // Helpful small-model guard for `&` (references)
        if c == '&' {
            return Err(
                FerriteError::new("E001", "Ferrite has no references (`&`)", line, col)
                    .why("Ferrite uses move-by-default + explicit `.clone()` instead of borrows")
                    .fix("remove `&` (use `.clone()` if you need to keep the original value)")
                    .rule("§5"),
            );
        }
        // Identifier or keyword
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < n && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let len = i - start;
            let kind = if is_keyword(&word) {
                word.clone()
            } else {
                "ident".to_string()
            };
            toks.push(Tok::new(kind, word, line, col, len));
            col += len;
            continue;
        }
        // Number
        if c.is_ascii_digit() {
            let start = i;
            while i < n && chars[i].is_ascii_digit() {
                i += 1;
            }
            let mut is_float = false;
            if i + 1 < n && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                is_float = true;
                i += 1;
                while i < n && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let text: String = chars[start..i].iter().collect();
            let len = i - start;
            toks.push(Tok::new(
                if is_float { "float" } else { "int" },
                text,
                line,
                col,
                len,
            ));
            col += len;
            continue;
        }
        // String literal
        if c == '"' {
            let start = i;
            let mut j = i + 1;
            let mut buf = String::new();
            loop {
                if j >= n || chars[j] == '\n' {
                    return Err(FerriteError::new(
                        "E001",
                        "unterminated string literal",
                        line,
                        col,
                    )
                    .fix("close the string with `\"`"));
                }
                if chars[j] == '"' {
                    break;
                }
                if chars[j] == '\\' {
                    if j + 1 >= n {
                        return Err(FerriteError::new(
                            "E001",
                            "unknown escape sequence",
                            line,
                            col + (j - start),
                        )
                        .fix(r#"allowed escapes: \" \\ \n \r \t"#));
                    }
                    let esc = match chars[j + 1] {
                        '"' => '"',
                        '\\' => '\\',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        _ => {
                            return Err(FerriteError::new(
                                "E001",
                                "unknown escape sequence",
                                line,
                                col + (j - start),
                            )
                            .fix(r#"allowed escapes: \" \\ \n \r \t"#));
                        }
                    };
                    buf.push(esc);
                    j += 2;
                } else {
                    buf.push(chars[j]);
                    j += 1;
                }
            }
            let len = j + 1 - start;
            toks.push(Tok::new("str", buf, line, col, len));
            col += len;
            i = j + 1;
            continue;
        }
        // Symbols (2-char first)
        let mut matched = None;
        for &sym in SYMBOLS {
            let sc: Vec<char> = sym.chars().collect();
            if i + sc.len() <= n && chars[i..i + sc.len()] == sc[..] {
                matched = Some((sym, sc.len()));
                break;
            }
        }
        if let Some((sym, slen)) = matched {
            toks.push(Tok::new(sym, sym, line, col, slen));
            i += slen;
            col += slen;
            continue;
        }
        // Guard for `!` (when not `!=`)
        if c == '!' {
            return Err(FerriteError::new(
                "E001",
                "unexpected `!` — use `not` for boolean negation",
                line,
                col,
            )
            .why("Ferrite uses `not` instead of `!` and has no macros")
            .fix("replace `!x` with `not x`")
            .rule("§7")
            .with_auto_fix(AutoFix {
                kind: "replace_not".into(),
                description: "Replace `!` with `not `".into(),
                line,
                col,
                end_line: line,
                end_col: col + 1,
                replacement: "not ".into(),
            }));
        }
        return Err(
            FerriteError::new("E001", format!("unexpected character {:?}", c), line, col)
                .fix("remove it; Ferrite has no such symbol"),
        );
    }

    toks.push(Tok::new("eof", "", line, col, 0));
    Ok(toks)
}
