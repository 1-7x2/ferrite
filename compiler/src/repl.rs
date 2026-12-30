//! Interactive Ferrite REPL (`ferrite repl`).
//! Accumulates top-level items (fn/struct/enum) and statements (let/assign/loops),
//! compiles via Ferrite -> safe Rust -> rustc, and executes immediately.

use std::io::{self, BufRead, Write};
use std::process::Command;

use crate::checker::CompileMode;
use crate::compile_source_mode;
use crate::diagnostics::VERSION;

pub fn run_repl() -> i32 {
    println!(
        "Ferrite v{} REPL — type :help for commands, :quit to exit",
        VERSION
    );
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut items: Vec<String> = Vec::new();
    let mut stmts: Vec<String> = Vec::new();
    let mut pending = String::new();
    let mut brace_depth: isize = 0;

    let mut lines = stdin.lock().lines();
    loop {
        if brace_depth == 0 {
            print!("ferrite> ");
        } else {
            print!("...      ");
        }
        let _ = stdout.flush();

        let Some(Ok(line)) = lines.next() else {
            break;
        };
        let trimmed = line.trim();
        if brace_depth == 0 {
            if trimmed.is_empty() {
                continue;
            }
            match trimmed {
                ":quit" | ":q" | ":exit" => break,
                ":help" | ":h" => {
                    println!("Commands:");
                    println!("  :help   show this help");
                    println!("  :show   show accumulated session code");
                    println!("  :rust   show generated Rust for current session");
                    println!("  :clear  reset session state");
                    println!("  :quit   exit REPL");
                    continue;
                }
                ":clear" => {
                    items.clear();
                    stmts.clear();
                    println!("session cleared");
                    continue;
                }
                ":show" => {
                    println!("{}", build_session_src(&items, &stmts, None));
                    continue;
                }
                ":rust" => {
                    let src = build_session_src(&items, &stmts, None);
                    match compile_source_mode(&src, "<repl>", CompileMode::Program) {
                        Ok(rs) => println!("{}", rs),
                        Err(e) => eprintln!("{}", e.render("<repl>", &src)),
                    }
                    continue;
                }
                _ => {}
            }
        }

        pending.push_str(&line);
        pending.push('\n');
        brace_depth += count_braces(&line);
        if brace_depth > 0 {
            continue;
        }
        brace_depth = 0;
        let entry = pending.trim().to_string();
        pending.clear();

        let is_top_item = entry.starts_with("fn ")
            || entry.starts_with("struct ")
            || entry.starts_with("enum ")
            || entry.starts_with("import ");

        if is_top_item {
            let mut next_items = items.clone();
            next_items.push(entry.clone());
            let src = build_session_src(&next_items, &stmts, None);
            match compile_source_mode(&src, "<repl>", CompileMode::Program) {
                Ok(_) => {
                    items = next_items;
                    println!("defined.");
                }
                Err(e) => eprintln!("{}", e.render("<repl>", &src)),
            }
            continue;
        }

        // Decide if it's a statement that mutates session (`let`, assignment, loop, print)
        // or a bare expression to evaluate and print.
        let is_stmt = entry.starts_with("let ")
            || entry.starts_with("if ")
            || entry.starts_with("while ")
            || entry.starts_with("for ")
            || entry.starts_with("print(")
            || entry.starts_with("eprint(")
            || looks_like_top_assign(&entry);

        if is_stmt {
            let mut next_stmts = stmts.clone();
            next_stmts.push(entry.clone());
            let src = build_session_src(&items, &next_stmts, None);
            match compile_source_mode(&src, "<repl>", CompileMode::Program) {
                Ok(rs) => {
                    // Only run the new statement output? Running whole session prints old prints;
                    // keep session clean by keeping non-print statements in `stmts`!
                    if entry.starts_with("print(") || entry.starts_with("eprint(") {
                        run_rust_snippet(&rs);
                    } else {
                        stmts = next_stmts;
                        // Still verify rustc compiles cleanly
                        if let Err(msg) = check_rustc(&rs) {
                            stmts.pop();
                            eprintln!("{}", msg);
                        }
                    }
                }
                Err(e) => eprintln!("{}", e.render("<repl>", &src)),
            }
        } else {
            // Try printing as expression directly: `print(entry)` or `print((entry).to_str())`
            let eval_stmt = format!("print({})", entry);
            let src = build_session_src(&items, &stmts, Some(&eval_stmt));
            match compile_source_mode(&src, "<repl>", CompileMode::Program) {
                Ok(rs) => run_rust_snippet(&rs),
                Err(_) => {
                    // Fallback: try as statement (e.g. `xs.push(1)` or `xs.sort()`)
                    let mut next_stmts = stmts.clone();
                    next_stmts.push(entry.clone());
                    let src2 = build_session_src(&items, &next_stmts, None);
                    match compile_source_mode(&src2, "<repl>", CompileMode::Program) {
                        Ok(rs) => {
                            if let Err(msg) = check_rustc(&rs) {
                                eprintln!("{}", msg);
                            } else {
                                stmts = next_stmts;
                            }
                        }
                        Err(e) => eprintln!("{}", e.render("<repl>", &src2)),
                    }
                }
            }
        }
    }
    0
}

fn count_braces(line: &str) -> isize {
    let mut delta = 0isize;
    let mut in_str = false;
    let mut esc = false;
    for ch in line.chars() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '#' => break,
            '"' => in_str = true,
            '{' => delta += 1,
            '}' => delta -= 1,
            _ => {}
        }
    }
    delta
}

fn looks_like_top_assign(s: &str) -> bool {
    if let Some(eq) = s.find('=') {
        let before = &s[..eq];
        let after = s.as_bytes().get(eq + 1).copied();
        if after == Some(b'=') || after == Some(b'>') {
            return false;
        }
        if before.ends_with('!') || before.ends_with('<') || before.ends_with('>') {
            return false;
        }
        let lhs = before.trim();
        !lhs.is_empty() && !lhs.contains(' ')
    } else {
        false
    }
}

fn build_session_src(items: &[String], stmts: &[String], eval: Option<&str>) -> String {
    let mut out = String::new();
    for it in items {
        out.push_str(it);
        out.push_str("\n\n");
    }
    out.push_str("fn main() throws {\n");
    for s in stmts {
        for l in s.lines() {
            out.push_str("    ");
            out.push_str(l);
            out.push('\n');
        }
    }
    if let Some(ev) = eval {
        out.push_str("    ");
        out.push_str(ev);
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

fn run_rust_snippet(rs: &str) {
    let dir = std::env::temp_dir().join(format!("ferrite-repl-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let rs_path = dir.join("repl.rs");
    let exe_path = dir.join(if cfg!(windows) { "repl.exe" } else { "repl" });
    if std::fs::write(&rs_path, rs).is_err() {
        eprintln!("error: could not write temp file");
        return;
    }
    let cc = Command::new("rustc")
        .args(["--edition", "2021", "-A", "warnings", "-o"])
        .arg(&exe_path)
        .arg(&rs_path)
        .output();
    match cc {
        Ok(o) if o.status.success() => {
            if let Ok(run) = Command::new(&exe_path).output() {
                print!("{}", String::from_utf8_lossy(&run.stdout));
                if !run.stderr.is_empty() {
                    eprint!("{}", String::from_utf8_lossy(&run.stderr));
                }
            }
        }
        Ok(o) => eprintln!("rustc error:\n{}", String::from_utf8_lossy(&o.stderr)),
        Err(e) => eprintln!("failed to invoke rustc: {}", e),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn check_rustc(rs: &str) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("ferrite-repl-chk-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let rs_path = dir.join("repl.rs");
    let exe_path = dir.join(if cfg!(windows) { "repl.exe" } else { "repl" });
    std::fs::write(&rs_path, rs).map_err(|e| e.to_string())?;
    let cc = Command::new("rustc")
        .args(["--edition", "2021", "-A", "warnings", "-o"])
        .arg(&exe_path)
        .arg(&rs_path)
        .output()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&dir);
    if cc.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&cc.stderr).into_owned())
    }
}
