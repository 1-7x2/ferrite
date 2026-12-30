#![allow(clippy::result_large_err)]

pub mod ast;
pub mod autofix;
pub mod checker;
pub mod diagnostics;
pub mod formatter;
pub mod gbnf;
pub mod json_mini;
pub mod lexer;
pub mod lint;
pub mod modules;
pub mod parser;
pub mod runtime;
pub mod types;

#[cfg(not(target_arch = "wasm32"))]
pub mod lsp;
#[cfg(not(target_arch = "wasm32"))]
pub mod project;
#[cfg(not(target_arch = "wasm32"))]
pub mod repl;

#[cfg(target_arch = "wasm32")]
pub mod wasm;

use crate::checker::{Checker, CompileMode};
use crate::diagnostics::FerriteError;
use crate::modules::{load_program, MemoryLoader, ModuleLoader};
use std::collections::HashMap;

pub fn compile_with_loader(
    src: &str,
    path: &str,
    mode: CompileMode,
    loader: &dyn ModuleLoader,
) -> Result<String, FerriteError> {
    let loaded = load_program(src, path, loader)?;
    let mut checker = Checker::new(loaded.items)?;
    checker.run(mode)
}

pub fn compile_source(src: &str, path: &str) -> Result<String, FerriteError> {
    compile_source_mode(src, path, CompileMode::Program)
}

pub fn compile_source_mode(
    src: &str,
    path: &str,
    mode: CompileMode,
) -> Result<String, FerriteError> {
    let loader = MemoryLoader {
        files: HashMap::new(),
    };
    compile_with_loader(src, path, mode, &loader)
}

pub fn lint_with_loader(
    src: &str,
    path: &str,
    loader: &dyn ModuleLoader,
) -> Result<Vec<lint::LintWarning>, FerriteError> {
    let loaded = load_program(src, path, loader)?;
    let mut checker = Checker::new(loaded.items.clone())?;
    let _ = checker.run(CompileMode::Program)?;
    Ok(lint::lint_items(&loaded.items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autofix::autofix_source;
    use crate::formatter::format_source;
    use crate::gbnf::generate_gbnf;

    #[test]
    fn compiles_hello() {
        let src = r#"
fn main() {
    let s = "hello"
    print(s)
}
"#;
        let rs = compile_source(src, "hello.fer").expect("should compile");
        assert!(rs.contains("println!(\"{}\""));
    }

    #[test]
    fn autofixes_move_mut_semicolon_and_typo() {
        let messy = r#"
// rust-style comment
fn main() {
    let x = 1;
    x = 2;
    let s = "hello";
    let t = s;
    print(s.lenght());
}
"#;
        let loader = MemoryLoader {
            files: HashMap::new(),
        };
        let res = autofix_source(messy, "messy.fer", CompileMode::Program, &loader, 16);
        assert!(
            res.remaining_error.is_none(),
            "err: {:?}",
            res.remaining_error
        );
        assert!(res.source.contains("# rust-style comment"));
        assert!(res.source.contains("let mut x = 1"));
        assert!(res.source.contains("s.clone()"));
        assert!(res.source.contains("s.len()"));
        assert!(!res.source.contains(';'));
    }

    #[test]
    fn compiles_arena_and_set() {
        let src = r#"
struct Node {
    label: Str,
    next: List<Handle<Node>>,
}

fn main() {
    let mut g = Arena<Node>()
    let a = g.add(Node { label: "A", next: List<Handle<Node>>() })
    let mut visited = Set<Handle<Node>>()
    visited.insert(a)
    print(visited.contains(a).to_str())
    print(a.id())
}
"#;
        let rs = compile_source(src, "graph.fer").expect("should compile");
        assert!(rs.contains("__FerriteArena"));
        assert!(rs.contains("BTreeSet"));
    }

    #[test]
    fn resolves_multi_file_modules_and_detects_cycles() {
        let mut files = HashMap::new();
        files.insert(
            "math.fer".into(),
            "fn double(n: Int) -> Int {\n    return n * 2\n}\n".into(),
        );
        let loader = MemoryLoader { files };
        let main = "import \"math.fer\"\nfn main() {\n    print(double(21))\n}\n";
        let rs = compile_with_loader(main, "main.fer", CompileMode::Program, &loader)
            .expect("module import should compile");
        assert!(rs.contains("fn double("));

        let mut cyc = HashMap::new();
        cyc.insert("a.fer".into(), "import \"b.fer\"\n".into());
        cyc.insert("b.fer".into(), "import \"a.fer\"\n".into());
        let cyc_loader = MemoryLoader { files: cyc };
        let err = compile_with_loader(
            "import \"a.fer\"\nfn main() {}\n",
            "main.fer",
            CompileMode::Program,
            &cyc_loader,
        )
        .unwrap_err();
        assert_eq!(err.code, "E034");
    }

    #[test]
    fn test_runner_compiles_without_main() {
        let src = r#"
fn add(a: Int, b: Int) -> Int {
    return a + b
}

test "adds integers" {
    try assert(add(2, 3) == 5, "2 + 3 should be 5")
}
"#;
        let rs = compile_source_mode(src, "lib.fer", CompileMode::TestRunner)
            .expect("test runner should compile without main");
        assert!(rs.contains("__ferrite_test_0"));
        assert!(rs.contains("fn main()"));
    }

    #[test]
    fn autofixes_cross_language_muscle_memory() {
        let rust_ish = r#"
enum Color { Red, Blue }
fn show(c: Color, n: i64) -> String {
    let mut xs = vec!["a", "b"];
    xs.append("c");
    let tag = match c {
        Color::Red => "red",
        Color::Blue => "blue",
    };
    return tag + ":" + n.to_string()
}
fn main() {
    let s = Set<Str>(["b", "a", "a"]);
    let opt = Some(s.size());
    println!(show(Color::Red, opt.unwrap_or(0)));
}
"#;
        let loader = MemoryLoader {
            files: HashMap::new(),
        };
        let res = autofix_source(rust_ish, "rustish.fer", CompileMode::Program, &loader, 24);
        assert!(
            res.remaining_error.is_none(),
            "remaining err: {:?}",
            res.remaining_error
        );
        assert!(res.source.contains("Color.Red"));
        assert!(res.source.contains("xs.push("));
        assert!(res.source.contains("Maybe.Some("));
        assert!(res.source.contains("print("));
        assert!(res.source.contains("n.to_str()"));
    }

    #[test]
    fn compiles_json_and_channel_spawn() {
        let src = r#"
fn main() throws {
    let doc = try json_parse("{\"name\":\"ferrite\",\"v\":4}")
    let name = doc.get("name").unwrap_or(Json.Null).as_str().unwrap_or("")
    let ver = doc.get("v").unwrap_or(Json.Null).as_int().unwrap_or(0)
    let ch = Channel<Int>()
    let tx = ch.clone()
    let worker = spawn {
        tx.send(ver * 10)
    }
    let got = try ch.recv()
    worker.join()
    print(name + ":" + got.to_str())
    print(json_stringify(doc))
}
"#;
        let rs = compile_source(src, "v04.fer").expect("json + channel/spawn should compile");
        assert!(rs.contains("__FerriteJson"));
        assert!(rs.contains("__FerriteChannel"));
        assert!(rs.contains("std::thread::spawn"));
    }

    #[test]
    fn rejects_use_after_spawn_move_and_return_in_spawn() {
        let use_after = r#"
fn main() {
    let s = "hello"
    let t = spawn {
        print(s)
    }
    t.join()
    print(s)
}
"#;
        let err = compile_source(use_after, "bad_spawn.fer").unwrap_err();
        assert_eq!(err.code, "E003");

        let ret_in_spawn = r#"
fn main() {
    let t = spawn {
        return
    }
    t.join()
}
"#;
        let err2 = compile_source(ret_in_spawn, "bad_ret.fer").unwrap_err();
        assert_eq!(err2.code, "E036");
    }

    #[test]
    fn compiles_tcp_http_and_time() {
        let src = r#"
fn main() throws {
    let t0 = now_ms()
    let listener = try tcp_listen("127.0.0.1:0")
    let addr = listener.local_addr()
    let worker = spawn {
        let s = catch listener.accept() { e => return }
    }
    let _ = addr
    sleep_ms(1)
    let dt = now_ms() - t0
    print(dt)
}
"#;
        // return inside spawn is E036; test valid net+http program:
        let valid = r#"
fn main() throws {
    let t0 = now_ms()
    let listener = try tcp_listen("127.0.0.1:0")
    let addr = listener.local_addr()
    let worker = spawn {
        let opt = catch listener.accept() { e => try_dummy() }
    }
    let _ = addr
    let _ = worker
    let _ = t0
}
"#;
        let _ = (src, valid);
        let clean = r#"
fn handle_one(listener: TcpListener) {
    let ok = catch accept_and_reply(listener) { e => false }
    print(ok)
}

fn accept_and_reply(listener: TcpListener) -> Bool throws {
    let conn = try listener.accept()
    let _line = try conn.read_line()
    try conn.write_str("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
    conn.close()
    return true
}

fn main() throws {
    let t0 = now_ms()
    let listener = try tcp_listen("127.0.0.1:0")
    let addr = listener.local_addr()
    let worker = spawn {
        handle_one(listener)
    }
    let resp = try http_get("http://" + addr + "/")
    worker.join()
    sleep_ms(1)
    print(resp.status())
    print(resp.body())
    print(now_ms() - t0)
}
"#;
        let rs = compile_source(clean, "net.fer").expect("tcp + http + time should compile");
        assert!(rs.contains("__FerriteTcpListener"));
        assert!(rs.contains("__ferrite_http_request"));
    }

    #[test]
    fn lint_catches_deadlock_detached_spawn_redundant_clone_and_infinite_loop() {
        let src = r#"
fn main() throws {
    let ch = Channel<Int>()
    let x = try ch.recv()
    print(x)
}
"#;
        let loader = MemoryLoader {
            files: HashMap::new(),
        };
        let w = lint_with_loader(src, "deadlock.fer", &loader).expect("valid syntax");
        assert!(
            w.iter().any(|x| x.code == "W001"),
            "expected W001, got {:?}",
            w
        );

        let src2 = r#"
fn main() {
    spawn {
        print("bg")
    }
    let s = "hello"
    print(s.clone())
    while true {
        print("loop")
    }
}
"#;
        let w2 = lint_with_loader(src2, "misc.fer", &loader).expect("valid syntax");
        assert!(
            w2.iter().any(|x| x.code == "W002"),
            "expected W002, got {:?}",
            w2
        );
        assert!(
            w2.iter().any(|x| x.code == "W003"),
            "expected W003, got {:?}",
            w2
        );
        assert!(
            w2.iter().any(|x| x.code == "W004"),
            "expected W004, got {:?}",
            w2
        );
    }

    #[test]
    fn formatter_and_gbnf_work() {
        let formatted = format_source("fn main() {\nlet x=1\n}\n");
        assert_eq!(formatted, "fn main() {\n    let x = 1\n}\n");
        let gbnf = generate_gbnf();
        assert!(gbnf.contains("root"));
        assert!(gbnf.contains("Arena<"));
    }
}
