//! Native Rust Language Server Protocol (JSON-RPC over stdio) for Ferrite.
//! Supports:
//! - textDocument/publishDiagnostics (exact Ferrite single-error model)
//! - textDocument/formatting (canonical formatter)
//! - textDocument/codeAction (one-click AutoFix quick fixes)
//! - textDocument/hover (inferred variable types, fn signatures, stdlib methods)
//! - textDocument/completion (dot-completion on receiver types + keywords/builtins/locals)

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};

use crate::checker::{CheckMetadata, Checker, CompileMode};
use crate::diagnostics::{FerriteError, VERSION};
use crate::formatter::format_source;
use crate::json_mini::{parse_json, Json};
use crate::lexer::KEYWORDS;
use crate::lint::{lint_items, LintWarning};
use crate::modules::{load_program, FsLoader};

fn read_message<R: BufRead>(reader: &mut R) -> Option<Json> {
    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().ok()?;
            }
        }
    }
    if content_length == 0 {
        return None;
    }
    let mut buf = vec![0u8; content_length];
    reader.read_exact(&mut buf).ok()?;
    let text = String::from_utf8(buf).ok()?;
    parse_json(&text).ok()
}

fn send_message<W: Write>(writer: &mut W, obj: &Json) {
    let body = obj.to_json_string();
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let _ = writer.write_all(header.as_bytes());
    let _ = writer.write_all(body.as_bytes());
    let _ = writer.flush();
}

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    let mut m = HashMap::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    Json::Obj(m)
}

fn uri_to_path(uri: &str) -> String {
    if let Some(rest) = uri.strip_prefix("file:///") {
        let decoded = rest.replace("%20", " ");
        // On Windows file:///C:/... -> C:/..., on Unix file:///foo -> /foo
        if decoded.len() >= 2 && decoded.as_bytes()[1] == b':' {
            decoded
        } else {
            format!("/{}", decoded)
        }
    } else {
        uri.to_string()
    }
}

fn analyze(uri: &str, text: &str) -> (Option<FerriteError>, Vec<LintWarning>, CheckMetadata) {
    let path = uri_to_path(uri);
    let loader = FsLoader;
    match load_program(text, &path, &loader) {
        Ok(loaded) => match Checker::new(loaded.items.clone()) {
            Ok(mut chk) => {
                let res = chk.run(CompileMode::Program);
                match res {
                    Ok(_) => (None, lint_items(&loaded.items), chk.meta),
                    Err(e) => (Some(e), Vec::new(), chk.meta),
                }
            }
            Err(e) => (Some(e), Vec::new(), CheckMetadata::default()),
        },
        Err(e) => (Some(e), Vec::new(), CheckMetadata::default()),
    }
}

fn warn_json(w: &LintWarning) -> Json {
    let line = w.line.saturating_sub(1) as f64;
    let col = w.col.saturating_sub(1) as f64;
    let msg = format!("{}\nwhy: {}\nfix: {}", w.message, w.why, w.fix);
    obj(vec![
        (
            "range",
            obj(vec![
                (
                    "start",
                    obj(vec![
                        ("line", Json::Num(line)),
                        ("character", Json::Num(col)),
                    ]),
                ),
                (
                    "end",
                    obj(vec![
                        ("line", Json::Num(line)),
                        ("character", Json::Num(col + 1.0)),
                    ]),
                ),
            ]),
        ),
        ("severity", Json::Num(2.0)),
        ("code", Json::Str(w.code.clone())),
        ("source", Json::Str("ferrite-lint".into())),
        ("message", Json::Str(msg)),
    ])
}

fn diag_json(err: &FerriteError) -> Json {
    let line = err.line.saturating_sub(1) as f64;
    let col = err.col.saturating_sub(1) as f64;
    let mut msg = err.message.clone();
    if !err.why.is_empty() {
        msg.push_str("\nwhy: ");
        msg.push_str(&err.why);
    }
    if !err.fix.is_empty() {
        msg.push_str("\nfix: ");
        msg.push_str(&err.fix);
    }
    if !err.rule.is_empty() {
        msg.push_str("\nrule: SPEC.md ");
        msg.push_str(&err.rule);
    }
    obj(vec![
        (
            "range",
            obj(vec![
                (
                    "start",
                    obj(vec![
                        ("line", Json::Num(line)),
                        ("character", Json::Num(col)),
                    ]),
                ),
                (
                    "end",
                    obj(vec![
                        ("line", Json::Num(line)),
                        ("character", Json::Num(col + 1.0)),
                    ]),
                ),
            ]),
        ),
        ("severity", Json::Num(1.0)),
        ("code", Json::Str(err.code.clone())),
        ("source", Json::Str("ferrite".into())),
        ("message", Json::Str(msg)),
    ])
}

fn publish_diagnostics<W: Write>(
    writer: &mut W,
    uri: &str,
    err: Option<&FerriteError>,
    warnings: &[LintWarning],
) {
    let mut diags = Vec::new();
    if let Some(e) = err {
        diags.push(diag_json(e));
    }
    for w in warnings {
        diags.push(warn_json(w));
    }
    send_message(
        writer,
        &obj(vec![
            ("jsonrpc", Json::Str("2.0".into())),
            (
                "method",
                Json::Str("textDocument/publishDiagnostics".into()),
            ),
            (
                "params",
                obj(vec![
                    ("uri", Json::Str(uri.into())),
                    ("diagnostics", Json::Arr(diags)),
                ]),
            ),
        ]),
    );
}

fn code_actions(uri: &str, last_err: Option<&FerriteError>) -> Json {
    let mut actions = Vec::new();
    if let Some(err) = last_err {
        if let Some(af) = &err.auto_fix {
            let edit = obj(vec![
                (
                    "range",
                    obj(vec![
                        (
                            "start",
                            obj(vec![
                                ("line", Json::Num(af.line.saturating_sub(1) as f64)),
                                ("character", Json::Num(af.col.saturating_sub(1) as f64)),
                            ]),
                        ),
                        (
                            "end",
                            obj(vec![
                                ("line", Json::Num(af.end_line.saturating_sub(1) as f64)),
                                ("character", Json::Num(af.end_col.saturating_sub(1) as f64)),
                            ]),
                        ),
                    ]),
                ),
                ("newText", Json::Str(af.replacement.clone())),
            ]);
            let mut changes = HashMap::new();
            changes.insert(uri.to_string(), Json::Arr(vec![edit]));
            actions.push(obj(vec![
                (
                    "title",
                    Json::Str(format!("Ferrite fix [{}]: {}", err.code, af.description)),
                ),
                ("kind", Json::Str("quickfix".into())),
                ("isPreferred", Json::Bool(true)),
                ("edit", obj(vec![("changes", Json::Obj(changes))])),
            ]));
        }
    }
    Json::Arr(actions)
}

fn hover_at(meta: &CheckMetadata, line0: usize, col0: usize) -> Json {
    let line = line0 + 1;
    let col = col0 + 1;
    for h in &meta.hovers {
        if h.line == line && col >= h.col && col <= h.end_col {
            return obj(vec![(
                "contents",
                obj(vec![
                    ("kind", Json::Str("markdown".into())),
                    ("value", Json::Str(format!("```ferrite\n{}\n```", h.label))),
                ]),
            )]);
        }
    }
    Json::Null
}

fn completions_at(text: &str, meta: &CheckMetadata, line0: usize, col0: usize) -> Json {
    let mut items = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let cur_line = lines.get(line0).copied().unwrap_or("");
    let prefix: String = cur_line.chars().take(col0).collect();

    // Dot-completion: e.g. `counts.` -> methods for `counts`'s type or struct fields
    if let Some(before_dot) = prefix.trim_end().strip_suffix('.') {
        let ident: String = before_dot
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if ident == "Json" {
            for (label, detail) in [
                ("Null", "Json.Null"),
                ("Bool", "Json.Bool(b: Bool)"),
                ("Num", "Json.Num(n: Float)"),
                ("Str", "Json.Str(s: Str)"),
                ("Arr", "Json.Arr(xs: List<Json>)"),
                ("Obj", "Json.Obj(m: Map<Str, Json>)"),
            ] {
                items.push(obj(vec![
                    ("label", Json::Str(label.into())),
                    ("kind", Json::Num(20.0)),
                    ("detail", Json::Str(detail.into())),
                ]));
            }
            return Json::Arr(items);
        }
        if ident == "Maybe" {
            for (label, detail) in [("Some", "Maybe.Some(value)"), ("None", "Maybe.None")] {
                items.push(obj(vec![
                    ("label", Json::Str(label.into())),
                    ("kind", Json::Num(20.0)),
                    ("detail", Json::Str(detail.into())),
                ]));
            }
            return Json::Arr(items);
        }
        if let Some(variants) = meta.enum_variants.get(&ident) {
            for (v, ps) in variants {
                let detail = if ps.is_empty() {
                    format!("{}.{}", ident, v)
                } else {
                    format!(
                        "{}.{}({})",
                        ident,
                        v,
                        ps.iter().map(|t| t.tstr()).collect::<Vec<_>>().join(", ")
                    )
                };
                items.push(obj(vec![
                    ("label", Json::Str(v.clone())),
                    ("kind", Json::Num(20.0)),
                    ("detail", Json::Str(detail)),
                ]));
            }
            return Json::Arr(items);
        }
        if let Some(ty) = meta.locals_by_line.get(&ident) {
            // Struct fields
            if let crate::types::Type::User(sname) = ty {
                if let Some(fields) = meta.struct_fields.get(sname) {
                    for (fname, fty) in fields {
                        items.push(obj(vec![
                            ("label", Json::Str(fname.clone())),
                            ("kind", Json::Num(5.0)),
                            ("detail", Json::Str(fty.tstr())),
                        ]));
                    }
                }
            }
            // Methods for built-in types (works even while the current line is incomplete!)
            if let Ok(chk) = Checker::new(Vec::new()) {
                for (mname, msig) in chk.methods_for_type(ty) {
                    items.push(obj(vec![
                        ("label", Json::Str(mname)),
                        ("kind", Json::Num(2.0)),
                        ("detail", Json::Str(msig)),
                    ]));
                }
            }
            if matches!(ty, crate::types::Type::User(_)) {
                items.push(obj(vec![
                    ("label", Json::Str("clone".into())),
                    ("kind", Json::Num(2.0)),
                    ("detail", Json::Str(format!(".clone() -> {}", ty.tstr()))),
                ]));
            }
            return Json::Arr(items);
        }
    }

    // General completions: functions, structs, enums, locals, builtins, keywords
    for (fname, sig) in &meta.fn_sigs {
        items.push(obj(vec![
            ("label", Json::Str(fname.clone())),
            ("kind", Json::Num(3.0)),
            ("detail", Json::Str(sig.clone())),
        ]));
    }
    for (lname, lty) in &meta.locals_by_line {
        items.push(obj(vec![
            ("label", Json::Str(lname.clone())),
            ("kind", Json::Num(6.0)),
            ("detail", Json::Str(lty.tstr())),
        ]));
    }
    for (bname, bsig) in [
        ("print", "print(x: Int | Float | Bool | Str)"),
        ("eprint", "eprint(x: Int | Float | Bool | Str)"),
        ("range", "range(start: Int, end: Int) (for-loop only)"),
        ("args", "args() -> List<Str>"),
        ("read_line", "read_line() -> Maybe<Str>"),
        ("read_file", "read_file(path: Str) -> Str throws"),
        ("write_file", "write_file(path: Str, content: Str) throws"),
        ("file_exists", "file_exists(path: Str) -> Bool"),
        ("env_get", "env_get(name: Str) -> Maybe<Str>"),
        ("assert", "assert(cond: Bool, msg: Str) throws"),
        ("json_parse", "json_parse(src: Str) -> Json throws"),
        ("json_stringify", "json_stringify(val: Json) -> Str"),
        ("tcp_listen", "tcp_listen(addr: Str) -> TcpListener throws"),
        ("tcp_connect", "tcp_connect(addr: Str) -> TcpStream throws"),
        ("http_get", "http_get(url: Str) -> HttpRes throws"),
        (
            "http_post",
            "http_post(url: Str, body: Str) -> HttpRes throws",
        ),
        ("now_ms", "now_ms() -> Int"),
        ("sleep_ms", "sleep_ms(ms: Int)"),
    ] {
        items.push(obj(vec![
            ("label", Json::Str(bname.into())),
            ("kind", Json::Num(3.0)),
            ("detail", Json::Str(bsig.into())),
        ]));
    }
    for kw in KEYWORDS {
        items.push(obj(vec![
            ("label", Json::Str((*kw).into())),
            ("kind", Json::Num(14.0)),
        ]));
    }
    Json::Arr(items)
}

pub fn run_lsp() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();

    let mut docs: HashMap<String, String> = HashMap::new();
    let mut last_errs: HashMap<String, Option<FerriteError>> = HashMap::new();
    let mut metas: HashMap<String, CheckMetadata> = HashMap::new();
    let mut shutdown = false;

    while let Some(msg) = read_message(&mut reader) {
        let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let mid = msg.get("id").cloned();
        let params = msg.get("params");

        match method {
            "initialize" => {
                if let Some(id) = mid {
                    send_message(
                        &mut writer,
                        &obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", id),
                            (
                                "result",
                                obj(vec![
                                    (
                                        "capabilities",
                                        obj(vec![
                                            (
                                                "textDocumentSync",
                                                obj(vec![
                                                    ("openClose", Json::Bool(true)),
                                                    ("change", Json::Num(1.0)),
                                                ]),
                                            ),
                                            ("documentFormattingProvider", Json::Bool(true)),
                                            ("codeActionProvider", Json::Bool(true)),
                                            ("hoverProvider", Json::Bool(true)),
                                            (
                                                "completionProvider",
                                                obj(vec![(
                                                    "triggerCharacters",
                                                    Json::Arr(vec![Json::Str(".".into())]),
                                                )]),
                                            ),
                                        ]),
                                    ),
                                    (
                                        "serverInfo",
                                        obj(vec![
                                            ("name", Json::Str("ferrite-lsp".into())),
                                            ("version", Json::Str(VERSION.into())),
                                        ]),
                                    ),
                                ]),
                            ),
                        ]),
                    );
                }
            }
            "initialized" => {}
            "shutdown" => {
                shutdown = true;
                if let Some(id) = mid {
                    send_message(
                        &mut writer,
                        &obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", id),
                            ("result", Json::Null),
                        ]),
                    );
                }
            }
            "exit" => {
                return if shutdown { 0 } else { 1 };
            }
            "textDocument/didOpen" => {
                if let Some(td) = params.and_then(|p| p.get("textDocument")) {
                    let uri = td
                        .get("uri")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let text = td
                        .get("text")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let (err, warns, meta) = analyze(&uri, &text);
                    publish_diagnostics(&mut writer, &uri, err.as_ref(), &warns);
                    docs.insert(uri.clone(), text);
                    last_errs.insert(uri.clone(), err);
                    metas.insert(uri, meta);
                }
            }
            "textDocument/didChange" => {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if let Some(changes) = params
                    .and_then(|p| p.get("contentChanges"))
                    .and_then(|v| v.as_arr())
                {
                    if let Some(last) = changes.last() {
                        let text = last
                            .get("text")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let (err, warns, meta) = analyze(&uri, &text);
                        publish_diagnostics(&mut writer, &uri, err.as_ref(), &warns);
                        docs.insert(uri.clone(), text);
                        last_errs.insert(uri.clone(), err);
                        if !meta.hovers.is_empty() || !meta.fn_sigs.is_empty() {
                            metas.insert(uri, meta);
                        }
                    }
                }
            }
            "textDocument/didClose" => {
                let uri = params
                    .and_then(|p| p.get("textDocument"))
                    .and_then(|td| td.get("uri"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                docs.remove(&uri);
                last_errs.remove(&uri);
                metas.remove(&uri);
                publish_diagnostics(&mut writer, &uri, None, &[]);
            }
            "textDocument/formatting" => {
                if let Some(id) = mid {
                    let uri = params
                        .and_then(|p| p.get("textDocument"))
                        .and_then(|td| td.get("uri"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let mut edits = Vec::new();
                    if let Some(text) = docs.get(uri) {
                        let formatted = format_source(text);
                        if formatted != *text {
                            let lines: Vec<&str> = text.split('\n').collect();
                            let last_line = lines.len().saturating_sub(1);
                            let last_col = lines.last().map(|l| l.chars().count()).unwrap_or(0);
                            edits.push(obj(vec![
                                (
                                    "range",
                                    obj(vec![
                                        (
                                            "start",
                                            obj(vec![
                                                ("line", Json::Num(0.0)),
                                                ("character", Json::Num(0.0)),
                                            ]),
                                        ),
                                        (
                                            "end",
                                            obj(vec![
                                                ("line", Json::Num(last_line as f64)),
                                                ("character", Json::Num(last_col as f64)),
                                            ]),
                                        ),
                                    ]),
                                ),
                                ("newText", Json::Str(formatted)),
                            ]));
                        }
                    }
                    send_message(
                        &mut writer,
                        &obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", id),
                            ("result", Json::Arr(edits)),
                        ]),
                    );
                }
            }
            "textDocument/codeAction" => {
                if let Some(id) = mid {
                    let uri = params
                        .and_then(|p| p.get("textDocument"))
                        .and_then(|td| td.get("uri"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let res = code_actions(uri, last_errs.get(uri).and_then(|o| o.as_ref()));
                    send_message(
                        &mut writer,
                        &obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", id),
                            ("result", res),
                        ]),
                    );
                }
            }
            "textDocument/hover" => {
                if let Some(id) = mid {
                    let uri = params
                        .and_then(|p| p.get("textDocument"))
                        .and_then(|td| td.get("uri"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let line = params
                        .and_then(|p| p.get("position"))
                        .and_then(|pos| pos.get("line"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0) as usize;
                    let col = params
                        .and_then(|p| p.get("position"))
                        .and_then(|pos| pos.get("character"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0) as usize;
                    let res = metas
                        .get(uri)
                        .map(|m| hover_at(m, line, col))
                        .unwrap_or(Json::Null);
                    send_message(
                        &mut writer,
                        &obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", id),
                            ("result", res),
                        ]),
                    );
                }
            }
            "textDocument/completion" => {
                if let Some(id) = mid {
                    let uri = params
                        .and_then(|p| p.get("textDocument"))
                        .and_then(|td| td.get("uri"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let line = params
                        .and_then(|p| p.get("position"))
                        .and_then(|pos| pos.get("line"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0) as usize;
                    let col = params
                        .and_then(|p| p.get("position"))
                        .and_then(|pos| pos.get("character"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0) as usize;
                    let res = match (docs.get(uri), metas.get(uri)) {
                        (Some(t), Some(m)) => completions_at(t, m, line, col),
                        (Some(t), None) => completions_at(t, &CheckMetadata::default(), line, col),
                        _ => Json::Arr(vec![]),
                    };
                    send_message(
                        &mut writer,
                        &obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", id),
                            ("result", res),
                        ]),
                    );
                }
            }
            _ => {
                if let Some(id) = mid {
                    send_message(
                        &mut writer,
                        &obj(vec![
                            ("jsonrpc", Json::Str("2.0".into())),
                            ("id", id),
                            (
                                "error",
                                obj(vec![
                                    ("code", Json::Num(-32601.0)),
                                    (
                                        "message",
                                        Json::Str(format!("method not found: {}", method)),
                                    ),
                                ]),
                            ),
                        ]),
                    );
                }
            }
        }
    }
    0
}
