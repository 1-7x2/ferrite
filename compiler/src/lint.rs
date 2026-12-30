//! Static analyzer & linter (`ferrite lint` + LSP warnings).
//! Catches concurrency pitfalls, infinite loops, and redundant last-use clones:
//! - W001: Blocking `ch.recv()` on an unshared channel with no `send()` (guaranteed deadlock)
//! - W002: Detached `spawn { ... }` discarding `Task` with no channel synchronization
//! - W003: Redundant `.clone()` on a variable's final use outside a loop
//! - W004: `while true` loop with no `break`, `return`, `throw`, or `.accept()`

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diagnostics::json_str;
use crate::types::Type;

#[derive(Debug, Clone)]
pub struct LintWarning {
    pub code: String,
    pub message: String,
    pub line: usize,
    pub col: usize,
    pub why: String,
    pub fix: String,
}

impl LintWarning {
    pub fn render(&self, path: &str, source: &str) -> String {
        let lines: Vec<&str> = source.lines().collect();
        let src = if self.line > 0 && self.line <= lines.len() {
            lines[self.line - 1]
        } else {
            ""
        };
        let pad = " ".repeat(self.col.saturating_sub(1));
        let numw = self.line.to_string().len();
        let sp = " ".repeat(numw);
        [
            format!("warning[{}]: {}", self.code, self.message),
            format!("{}--> {}:{}:{}", sp, path, self.line, self.col),
            format!("{} |", sp),
            format!("{} | {}", self.line, src),
            format!("{} | {}^", sp, pad),
            format!("{} = why: {}", sp, self.why),
            format!("{} = fix: {}", sp, self.fix),
        ]
        .join("\n")
    }

    pub fn to_json(&self, path: &str, source: Option<&str>) -> String {
        let src_line = source.and_then(|s| {
            if self.line > 0 {
                s.lines().nth(self.line - 1)
            } else {
                None
            }
        });
        let mut s = String::new();
        s.push('{');
        s.push_str(&format!("\"code\": {}, ", json_str(&self.code)));
        s.push_str("\"severity\": \"warning\", ");
        s.push_str(&format!("\"file\": {}, ", json_str(path)));
        s.push_str(&format!("\"line\": {}, ", self.line));
        s.push_str(&format!("\"col\": {}, ", self.col));
        if let Some(sl) = src_line {
            s.push_str(&format!("\"source_line\": {}, ", json_str(sl)));
        }
        s.push_str(&format!("\"message\": {}, ", json_str(&self.message)));
        s.push_str(&format!("\"why\": {}, ", json_str(&self.why)));
        s.push_str(&format!("\"fix\": {}", json_str(&self.fix)));
        s.push('}');
        s
    }
}

pub fn lint_items(items: &[Item]) -> Vec<LintWarning> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Item::Fn(f) if f.file.is_none() => lint_body(&f.body, &mut out),
            Item::Test(t) if t.file.is_none() => lint_body(&t.body, &mut out),
            _ => {}
        }
    }
    out.sort_by_key(|w| (w.line, w.col));
    out
}

#[derive(Default)]
struct ChannelState {
    sent_or_shared: bool,
    recv_sites: Vec<(usize, usize)>,
}

fn lint_body(stmts: &[Stmt], out: &mut Vec<LintWarning>) {
    // 1. Track local Channel<T> declarations and shared-handle bindings
    let mut channels: HashMap<String, ChannelState> = HashMap::new();
    let mut shared_handles: HashSet<String> = HashSet::new();
    let mut has_any_channel = false;

    for s in stmts {
        collect_channel_info(s, &mut channels, &mut shared_handles, &mut has_any_channel);
    }

    // W001: recv() on a channel that was never sent to, cloned, or passed out
    for (name, st) in &channels {
        if !st.sent_or_shared {
            for &(line, col) in &st.recv_sites {
                out.push(LintWarning {
                    code: "W001".into(),
                    message: format!("`{}.recv()` will deadlock — nothing ever sends to `{}`", name, name),
                    line,
                    col,
                    why: format!("`{}` was created locally and never cloned, sent to, or passed into another function/spawn", name),
                    fix: format!("clone it (`let tx = {}.clone()`) and call `tx.send(...)` in a `spawn` block before `recv()`", name),
                });
            }
        }
    }

    // W002: detached spawn { ... } with no channel synchronization in function
    for s in stmts {
        check_detached_spawn(s, has_any_channel, out);
    }

    // W004: `while true` with no break/return/throw/accept
    for s in stmts {
        check_infinite_while(s, out);
    }

    // W003: redundant .clone() on a local variable's final top-level use (outside loops)
    let mut local_vars: HashSet<String> = HashSet::new();
    for s in stmts {
        if let StmtKind::Let { name, expr, .. } = &s.kind {
            if !is_shared_handle_ctor(expr) {
                local_vars.insert(name.clone());
            } else {
                shared_handles.insert(name.clone());
            }
        }
    }

    for (idx, s) in stmts.iter().enumerate() {
        // Only inspect non-loop, non-branching sequential statements for guaranteed soundness
        if matches!(
            s.kind,
            StmtKind::While { .. } | StmtKind::For { .. } | StmtKind::If { .. }
        ) {
            continue;
        }
        let mut clones_here = Vec::new();
        find_ident_clones_in_stmt(s, &mut clones_here);
        if clones_here.is_empty() {
            continue;
        }
        // Gather all identifiers referenced in subsequent statements
        let mut used_later = HashSet::new();
        for later in &stmts[idx + 1..] {
            collect_all_idents_in_stmt(later, &mut used_later);
        }
        // Also count total references within the current statement itself
        let mut counts_here: HashMap<String, usize> = HashMap::new();
        count_idents_in_stmt(s, &mut counts_here);

        for (vname, line, col) in clones_here {
            if local_vars.contains(&vname)
                && !shared_handles.contains(&vname)
                && !used_later.contains(&vname)
                && counts_here.get(&vname).copied().unwrap_or(0) == 1
            {
                out.push(LintWarning {
                    code: "W003".into(),
                    message: format!("redundant `.clone()` on last use of `{}`", vname),
                    line,
                    col,
                    why: format!("`{}` is never used again after line {}, so ownership can be moved directly", vname, line),
                    fix: format!("use `{}` directly without `.clone()` to avoid an extra allocation", vname),
                });
            }
        }
    }
}

fn is_shared_handle_ctor(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Ctor {
            ty: Type::Channel(_),
            ..
        } => true,
        ExprKind::Spawn { .. } => true,
        ExprKind::Try { expr, .. } | ExprKind::Catch { expr, .. } => is_shared_handle_ctor(expr),
        ExprKind::Call { callee, .. } => matches!(
            &callee.kind,
            ExprKind::Ident(n) if matches!(n.as_str(), "tcp_listen" | "tcp_connect")
        ),
        ExprKind::Method { recv, name, .. } if name == "clone" => is_shared_handle_ctor(recv),
        _ => false,
    }
}

fn collect_channel_info(
    s: &Stmt,
    channels: &mut HashMap<String, ChannelState>,
    shared: &mut HashSet<String>,
    has_any: &mut bool,
) {
    match &s.kind {
        StmtKind::Let { name, expr, .. } => {
            if matches!(
                &expr.kind,
                ExprKind::Ctor {
                    ty: Type::Channel(_),
                    ..
                }
            ) {
                channels.insert(name.clone(), ChannelState::default());
                shared.insert(name.clone());
                *has_any = true;
            } else if is_shared_handle_ctor(expr) {
                shared.insert(name.clone());
            }
            if let ExprKind::Method {
                recv, name: mname, ..
            } = &expr.kind
            {
                if mname == "clone" {
                    if let ExprKind::Ident(rn) = &recv.kind {
                        if channels.contains_key(rn) || shared.contains(rn) {
                            shared.insert(name.clone());
                        }
                    }
                }
            }
            scan_expr_channels(expr, channels, has_any);
        }
        StmtKind::Assign { target, expr } => {
            scan_expr_channels(target, channels, has_any);
            scan_expr_channels(expr, channels, has_any);
        }
        StmtKind::ExprStmt(e) | StmtKind::Throw(e) => scan_expr_channels(e, channels, has_any),
        StmtKind::Return(Some(e)) => scan_expr_channels(e, channels, has_any),
        StmtKind::If { cond, then, els } => {
            scan_expr_channels(cond, channels, has_any);
            for st in then {
                collect_channel_info(st, channels, shared, has_any);
            }
            if let Some(el) = els {
                for st in el {
                    collect_channel_info(st, channels, shared, has_any);
                }
            }
        }
        StmtKind::While { cond, body } => {
            scan_expr_channels(cond, channels, has_any);
            for st in body {
                collect_channel_info(st, channels, shared, has_any);
            }
        }
        StmtKind::For { iter, body, .. } => {
            scan_expr_channels(iter, channels, has_any);
            for st in body {
                collect_channel_info(st, channels, shared, has_any);
            }
        }
        _ => {}
    }
}

fn scan_expr_channels(e: &Expr, channels: &mut HashMap<String, ChannelState>, has_any: &mut bool) {
    match &e.kind {
        ExprKind::Ctor {
            ty: Type::Channel(_),
            ..
        } => *has_any = true,
        ExprKind::Method {
            recv,
            name,
            name_span,
            args,
        } => {
            if let ExprKind::Ident(rn) = &recv.kind {
                if let Some(st) = channels.get_mut(rn) {
                    match name.as_str() {
                        "send" | "clone" | "close" => st.sent_or_shared = true,
                        "recv" => st.recv_sites.push((name_span.line, name_span.col)),
                        _ => {}
                    }
                } else if matches!(name.as_str(), "send" | "recv" | "try_recv") {
                    *has_any = true;
                }
            }
            scan_expr_channels(recv, channels, has_any);
            for a in args {
                scan_expr_channels(a, channels, has_any);
            }
        }
        ExprKind::Call { callee, args } => {
            scan_expr_channels(callee, channels, has_any);
            for a in args {
                if let ExprKind::Ident(n) = &a.kind {
                    if let Some(st) = channels.get_mut(n) {
                        st.sent_or_shared = true;
                    }
                }
                scan_expr_channels(a, channels, has_any);
            }
        }
        ExprKind::Try { expr, .. } | ExprKind::Un { expr, .. } => {
            scan_expr_channels(expr, channels, has_any);
        }
        ExprKind::Catch { expr, fallback, .. } => {
            scan_expr_channels(expr, channels, has_any);
            scan_expr_channels(fallback, channels, has_any);
        }
        ExprKind::Bin { left, right, .. } => {
            scan_expr_channels(left, channels, has_any);
            scan_expr_channels(right, channels, has_any);
        }
        ExprKind::Field { base, .. } => scan_expr_channels(base, channels, has_any),
        ExprKind::Index { base, index } => {
            scan_expr_channels(base, channels, has_any);
            scan_expr_channels(index, channels, has_any);
        }
        ExprKind::ListLit(xs) => {
            for x in xs {
                scan_expr_channels(x, channels, has_any);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, fe, _, _) in fields {
                scan_expr_channels(fe, channels, has_any);
            }
        }
        ExprKind::Match { subject, arms } => {
            scan_expr_channels(subject, channels, has_any);
            for (_, body) in arms {
                match body {
                    MatchBody::Expr(ex) => scan_expr_channels(ex, channels, has_any),
                    MatchBody::Block(bs) => {
                        let mut dummy = HashSet::new();
                        for st in bs {
                            collect_channel_info(st, channels, &mut dummy, has_any);
                        }
                    }
                }
            }
        }
        ExprKind::Spawn { body } => {
            // Any channel referenced inside spawn is shared with the spawned thread
            let mut used = HashSet::new();
            for st in body {
                collect_all_idents_in_stmt(st, &mut used);
            }
            for (k, st) in channels.iter_mut() {
                if used.contains(k) {
                    st.sent_or_shared = true;
                }
            }
        }
        _ => {}
    }
}

fn check_detached_spawn(s: &Stmt, has_channel: bool, out: &mut Vec<LintWarning>) {
    match &s.kind {
        StmtKind::ExprStmt(Expr {
            kind: ExprKind::Spawn { .. },
            span,
        }) if !has_channel => {
            out.push(LintWarning {
                code: "W002".into(),
                message: "detached `spawn` discards its `Task` handle with no `Channel` synchronization".into(),
                line: span.line,
                col: span.col,
                why: "the program may exit before the spawned thread finishes its work".into(),
                fix: "capture the handle (`let t = spawn { ... }`) and call `t.join()`, or synchronize via a `Channel<T>`".into(),
            });
        }
        StmtKind::If { then, els, .. } => {
            for st in then {
                check_detached_spawn(st, has_channel, out);
            }
            if let Some(el) = els {
                for st in el {
                    check_detached_spawn(st, has_channel, out);
                }
            }
        }
        StmtKind::While { body, .. } | StmtKind::For { body, .. } => {
            for st in body {
                check_detached_spawn(st, has_channel, out);
            }
        }
        _ => {}
    }
}

fn check_infinite_while(s: &Stmt, out: &mut Vec<LintWarning>) {
    match &s.kind {
        StmtKind::While { cond, body } => {
            if matches!(cond.kind, ExprKind::Bool(true)) && !body_can_exit_loop(body) {
                out.push(LintWarning {
                    code: "W004".into(),
                    message: "`while true` loop has no `break`, `return`, or `throw`".into(),
                    line: s.span.line,
                    col: s.span.col,
                    why: "this loop can never terminate normally".into(),
                    fix: "add an exit condition (`break` / `return`), or use `while cond { ... }`"
                        .into(),
                });
            }
            for st in body {
                check_infinite_while(st, out);
            }
        }
        StmtKind::If { then, els, .. } => {
            for st in then {
                check_infinite_while(st, out);
            }
            if let Some(el) = els {
                for st in el {
                    check_infinite_while(st, out);
                }
            }
        }
        StmtKind::For { body, .. } => {
            for st in body {
                check_infinite_while(st, out);
            }
        }
        _ => {}
    }
}

fn body_can_exit_loop(stmts: &[Stmt]) -> bool {
    for s in stmts {
        match &s.kind {
            StmtKind::Break | StmtKind::Return(_) | StmtKind::Throw(_) => return true,
            StmtKind::If { then, els, .. } => {
                if body_can_exit_loop(then)
                    || els.as_ref().map(|e| body_can_exit_loop(e)).unwrap_or(false)
                {
                    return true;
                }
            }
            StmtKind::ExprStmt(e)
            | StmtKind::Let { expr: e, .. }
            | StmtKind::Assign { expr: e, .. }
                if expr_can_exit_or_accept(e) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn expr_can_exit_or_accept(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Method {
            name, recv, args, ..
        } => {
            name == "accept"
                || expr_can_exit_or_accept(recv)
                || args.iter().any(expr_can_exit_or_accept)
        }
        ExprKind::Try { expr, .. } | ExprKind::Catch { expr, .. } => expr_can_exit_or_accept(expr),
        ExprKind::Match { subject, arms } => {
            expr_can_exit_or_accept(subject)
                || arms.iter().any(|(_, b)| match b {
                    MatchBody::Expr(ex) => expr_can_exit_or_accept(ex),
                    MatchBody::Block(bs) => body_can_exit_loop(bs),
                })
        }
        _ => false,
    }
}

fn find_ident_clones_in_stmt(s: &Stmt, out: &mut Vec<(String, usize, usize)>) {
    match &s.kind {
        StmtKind::Let { expr, .. } | StmtKind::ExprStmt(expr) | StmtKind::Throw(expr) => {
            find_ident_clones_in_expr(expr, out);
        }
        StmtKind::Assign { target, expr } => {
            find_ident_clones_in_expr(target, out);
            find_ident_clones_in_expr(expr, out);
        }
        StmtKind::Return(Some(e)) => find_ident_clones_in_expr(e, out),
        _ => {}
    }
}

fn find_ident_clones_in_expr(e: &Expr, out: &mut Vec<(String, usize, usize)>) {
    match &e.kind {
        ExprKind::Method {
            recv,
            name,
            name_span,
            args,
        } => {
            if name == "clone" && args.is_empty() {
                if let ExprKind::Ident(vname) = &recv.kind {
                    out.push((vname.clone(), name_span.line, name_span.col));
                }
            }
            find_ident_clones_in_expr(recv, out);
            for a in args {
                find_ident_clones_in_expr(a, out);
            }
        }
        ExprKind::Call { callee, args } => {
            find_ident_clones_in_expr(callee, out);
            for a in args {
                find_ident_clones_in_expr(a, out);
            }
        }
        ExprKind::Bin { left, right, .. } => {
            find_ident_clones_in_expr(left, out);
            find_ident_clones_in_expr(right, out);
        }
        ExprKind::Un { expr, .. } | ExprKind::Try { expr, .. } => {
            find_ident_clones_in_expr(expr, out)
        }
        ExprKind::Catch { expr, fallback, .. } => {
            find_ident_clones_in_expr(expr, out);
            find_ident_clones_in_expr(fallback, out);
        }
        ExprKind::ListLit(xs) => {
            for x in xs {
                find_ident_clones_in_expr(x, out);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, fe, _, _) in fields {
                find_ident_clones_in_expr(fe, out);
            }
        }
        ExprKind::Field { base, .. } => find_ident_clones_in_expr(base, out),
        ExprKind::Index { base, index } => {
            find_ident_clones_in_expr(base, out);
            find_ident_clones_in_expr(index, out);
        }
        _ => {}
    }
}

fn collect_all_idents_in_stmt(s: &Stmt, out: &mut HashSet<String>) {
    let mut counts = HashMap::new();
    count_idents_in_stmt(s, &mut counts);
    for k in counts.into_keys() {
        out.insert(k);
    }
}

fn count_idents_in_stmt(s: &Stmt, counts: &mut HashMap<String, usize>) {
    match &s.kind {
        StmtKind::Let { expr, .. } | StmtKind::ExprStmt(expr) | StmtKind::Throw(expr) => {
            count_idents_in_expr(expr, counts);
        }
        StmtKind::Assign { target, expr } => {
            count_idents_in_expr(target, counts);
            count_idents_in_expr(expr, counts);
        }
        StmtKind::Return(Some(e)) => count_idents_in_expr(e, counts),
        StmtKind::If { cond, then, els } => {
            count_idents_in_expr(cond, counts);
            for st in then {
                count_idents_in_stmt(st, counts);
            }
            if let Some(el) = els {
                for st in el {
                    count_idents_in_stmt(st, counts);
                }
            }
        }
        StmtKind::While { cond, body } => {
            count_idents_in_expr(cond, counts);
            for st in body {
                count_idents_in_stmt(st, counts);
            }
        }
        StmtKind::For { iter, body, .. } => {
            count_idents_in_expr(iter, counts);
            for st in body {
                count_idents_in_stmt(st, counts);
            }
        }
        _ => {}
    }
}

fn count_idents_in_expr(e: &Expr, counts: &mut HashMap<String, usize>) {
    match &e.kind {
        ExprKind::Ident(n) => {
            *counts.entry(n.clone()).or_insert(0) += 1;
        }
        ExprKind::Call { callee, args } => {
            count_idents_in_expr(callee, counts);
            for a in args {
                count_idents_in_expr(a, counts);
            }
        }
        ExprKind::Method { recv, args, .. } => {
            count_idents_in_expr(recv, counts);
            for a in args {
                count_idents_in_expr(a, counts);
            }
        }
        ExprKind::Field { base, .. } => count_idents_in_expr(base, counts),
        ExprKind::Index { base, index } => {
            count_idents_in_expr(base, counts);
            count_idents_in_expr(index, counts);
        }
        ExprKind::Bin { left, right, .. } => {
            count_idents_in_expr(left, counts);
            count_idents_in_expr(right, counts);
        }
        ExprKind::Un { expr, .. } | ExprKind::Try { expr, .. } => {
            count_idents_in_expr(expr, counts)
        }
        ExprKind::Catch { expr, fallback, .. } => {
            count_idents_in_expr(expr, counts);
            count_idents_in_expr(fallback, counts);
        }
        ExprKind::ListLit(xs) => {
            for x in xs {
                count_idents_in_expr(x, counts);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, fe, _, _) in fields {
                count_idents_in_expr(fe, counts);
            }
        }
        ExprKind::Match { subject, arms } => {
            count_idents_in_expr(subject, counts);
            for (_, b) in arms {
                match b {
                    MatchBody::Expr(ex) => count_idents_in_expr(ex, counts),
                    MatchBody::Block(bs) => {
                        for st in bs {
                            count_idents_in_stmt(st, counts);
                        }
                    }
                }
            }
        }
        ExprKind::Spawn { body } => {
            for st in body {
                count_idents_in_stmt(st, counts);
            }
        }
        ExprKind::Ctor { init: Some(ex), .. } => count_idents_in_expr(ex, counts),
        _ => {}
    }
}
