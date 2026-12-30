use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::{SystemTime, UNIX_EPOCH};

use ferrite_core::autofix::autofix_source;
use ferrite_core::checker::CompileMode;
use ferrite_core::compile_with_loader;
use ferrite_core::diagnostics::VERSION;
use ferrite_core::formatter::format_source;
use ferrite_core::gbnf::generate_gbnf;
use ferrite_core::lint_with_loader;
use ferrite_core::lsp::run_lsp;
use ferrite_core::modules::{load_program, FsLoader};
use ferrite_core::project::{discover_test_files, find_manifest, init_project};
use ferrite_core::repl::run_repl;

fn usage() {
    eprintln!(
        "ferrite {} — small-model-friendly language compiling to safe Rust",
        VERSION
    );
    eprintln!();
    eprintln!("Usage:");
    eprintln!(
        "  ferrite init [dir]                         scaffold a Ferrite project (ferrite.toml)"
    );
    eprintln!("  ferrite check [--json] [file.fer]          parse + check without rustc (uses ferrite.toml if omitted)");
    eprintln!("  ferrite build [-o out.rs] [file.fer]       emit safe Rust source");
    eprintln!("  ferrite run [file.fer] [-- args...]        transpile, rustc -O, execute");
    eprintln!("  ferrite test [file.fer | dir]              compile & run all `test` blocks");
    eprintln!("  ferrite fmt [--check|--stdout] <file.fer>  canonical formatter");
    eprintln!("  ferrite fix [--check|--stdout|--json] <file.fer>");
    eprintln!("                                             apply deterministic auto-fixes");
    eprintln!(
        "  ferrite lint [--json] [file.fer]           static concurrency, loop & clone linter"
    );
    eprintln!("  ferrite lsp                                stdio Language Server (JSON-RPC)");
    eprintln!("  ferrite repl                               interactive REPL");
    eprintln!("  ferrite gbnf [-o out.gbnf]                 print GBNF grammar for llama.cpp");
    eprintln!("  ferrite --version                          print version");
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage();
        process::exit(2);
    }

    if args[0] == "--version" || args[0] == "-V" {
        println!("ferrite {}", VERSION);
        return;
    }
    if args[0] == "--help" || args[0] == "-h" {
        usage();
        return;
    }

    let cmd = args[0].as_str();
    let rest = &args[1..];

    let code = match cmd {
        "init" => cmd_init(rest),
        "lsp" => run_lsp(),
        "repl" => run_repl(),
        "gbnf" => cmd_gbnf(rest),
        "fmt" => cmd_fmt(rest),
        "fix" => cmd_fix(rest),
        "lint" => cmd_lint(rest),
        "check" => cmd_compile(rest, Action::Check),
        "build" => cmd_compile(rest, Action::Build),
        "run" => cmd_compile(rest, Action::Run),
        "test" => cmd_compile(rest, Action::Test),
        _ => {
            eprintln!("error: unknown command {:?}", cmd);
            usage();
            2
        }
    };
    if code != 0 {
        process::exit(code);
    }
}

#[derive(PartialEq, Eq)]
enum Action {
    Check,
    Build,
    Run,
    Test,
}

fn cmd_init(args: &[String]) -> i32 {
    let dir = if let Some(d) = args.first() {
        PathBuf::from(d)
    } else {
        env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    };
    let name_opt = args.first().map(|s| {
        Path::new(s)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| s.clone())
    });
    match init_project(&dir, name_opt.as_deref()) {
        Ok(toml_path) => {
            println!("initialized Ferrite project: {}", toml_path.display());
            0
        }
        Err(e) => {
            eprintln!("error: {}", e);
            1
        }
    }
}

fn cmd_lint(args: &[String]) -> i32 {
    let mut json_mode = false;
    let mut file: Option<String> = None;
    for a in args {
        match a.as_str() {
            "--json" => json_mode = true,
            _ if !a.starts_with('-') && file.is_none() => file = Some(a.clone()),
            _ => {
                eprintln!("error: unexpected argument {:?}", a);
                return 2;
            }
        }
    }
    let path = match file {
        Some(p) => p,
        None => {
            let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            if let Some(m) = find_manifest(&cwd) {
                m.root.join(&m.entry).to_string_lossy().into_owned()
            } else {
                eprintln!("error: lint needs a .fer file (or a ferrite.toml)");
                return 2;
            }
        }
    };
    let src = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read {}: {}", path, e);
            return 3;
        }
    };
    let loader = FsLoader;
    match lint_with_loader(&src, &path, &loader) {
        Ok(warnings) => {
            if json_mode {
                let items: Vec<String> = warnings
                    .iter()
                    .map(|w| w.to_json(&path, Some(&src)))
                    .collect();
                println!("[{}]", items.join(", "));
            } else if warnings.is_empty() {
                println!("ok: {} has no lint warnings", path);
            } else {
                for w in &warnings {
                    eprintln!("{}\n", w.render(&path, &src));
                }
                eprintln!("{} warning(s) found", warnings.len());
            }
            if warnings.is_empty() {
                0
            } else {
                1
            }
        }
        Err(err) => {
            if json_mode {
                eprintln!("{}", err.to_json(&path, Some(&src)));
            } else {
                eprintln!("{}", err.render(&path, &src));
            }
            1
        }
    }
}

fn cmd_gbnf(args: &[String]) -> i32 {
    let mut out_path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if (args[i] == "-o" || args[i] == "--output") && i + 1 < args.len() {
            out_path = Some(args[i + 1].clone());
            i += 2;
        } else {
            eprintln!("error: unexpected argument {:?}", args[i]);
            return 2;
        }
    }
    let g = generate_gbnf();
    if let Some(p) = out_path {
        if let Err(e) = fs::write(&p, g) {
            eprintln!("error: cannot write {}: {}", p, e);
            return 3;
        }
        println!("wrote {}", p);
    } else {
        print!("{}", g);
    }
    0
}

fn cmd_fmt(args: &[String]) -> i32 {
    let mut check_only = false;
    let mut to_stdout = false;
    let mut file: Option<String> = None;
    for a in args {
        match a.as_str() {
            "--check" => check_only = true,
            "--stdout" => to_stdout = true,
            _ if !a.starts_with('-') && file.is_none() => file = Some(a.clone()),
            _ => {
                eprintln!("error: unexpected argument {:?}", a);
                return 2;
            }
        }
    }
    let Some(path) = file else {
        eprintln!("error: fmt needs a .fer file");
        return 2;
    };
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read {}: {}", path, e);
            return 3;
        }
    };
    let clean_raw = raw
        .strip_prefix('\u{feff}')
        .unwrap_or(&raw)
        .replace("\r\n", "\n");
    let formatted = format_source(&raw);
    if to_stdout {
        print!("{}", formatted);
        return 0;
    }
    if check_only {
        if formatted != clean_raw {
            eprintln!("needs formatting: {}", path);
            return 1;
        }
        println!("ok: {} is formatted", path);
        return 0;
    }
    if let Err(e) = fs::write(&path, formatted) {
        eprintln!("error: cannot write {}: {}", path, e);
        return 3;
    }
    println!("formatted {}", path);
    0
}

fn cmd_fix(args: &[String]) -> i32 {
    let mut check_only = false;
    let mut to_stdout = false;
    let mut json_mode = false;
    let mut file: Option<String> = None;
    for a in args {
        match a.as_str() {
            "--check" => check_only = true,
            "--stdout" => to_stdout = true,
            "--json" => json_mode = true,
            _ if !a.starts_with('-') && file.is_none() => file = Some(a.clone()),
            _ => {
                eprintln!("error: unexpected argument {:?}", a);
                return 2;
            }
        }
    }
    let Some(path) = file else {
        eprintln!("error: fix needs a .fer file");
        return 2;
    };
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read {}: {}", path, e);
            return 3;
        }
    };
    let loader = FsLoader;
    let outcome = autofix_source(&raw, &path, CompileMode::Program, &loader, 16);

    if to_stdout {
        print!("{}", outcome.source);
        if let Some(err) = &outcome.remaining_error {
            eprintln!(
                "{}",
                if json_mode {
                    err.to_json(&path, Some(&outcome.source))
                } else {
                    err.render(&path, &outcome.source)
                }
            );
            return 1;
        }
        return 0;
    }

    if check_only {
        if !outcome.applied.is_empty() || outcome.remaining_error.is_some() {
            for a in &outcome.applied {
                eprintln!("would fix: {}", a.description);
            }
            if let Some(err) = &outcome.remaining_error {
                eprintln!(
                    "{}",
                    if json_mode {
                        err.to_json(&path, Some(&outcome.source))
                    } else {
                        err.render(&path, &outcome.source)
                    }
                );
            }
            return 1;
        }
        println!("ok: {} needs no fixes", path);
        return 0;
    }

    if !outcome.applied.is_empty() {
        if let Err(e) = fs::write(&path, &outcome.source) {
            eprintln!("error: cannot write {}: {}", path, e);
            return 3;
        }
        for a in &outcome.applied {
            println!("fixed: {}", a.description);
        }
    }
    if let Some(err) = &outcome.remaining_error {
        eprintln!(
            "{}",
            if json_mode {
                err.to_json(&path, Some(&outcome.source))
            } else {
                err.render(&path, &outcome.source)
            }
        );
        return 1;
    }
    println!(
        "ok: {} checks clean ({} auto-fix(es) applied)",
        path,
        outcome.applied.len()
    );
    0
}

fn cmd_compile(args: &[String], action: Action) -> i32 {
    let mut json_mode = false;
    let mut output: Option<String> = None;
    let mut file: Option<String> = None;
    let mut prog_args: Vec<String> = Vec::new();
    let mut passthrough = false;
    let mut i = 0;

    while i < args.len() {
        let a = &args[i];
        if passthrough {
            prog_args.push(a.clone());
            i += 1;
            continue;
        }
        if a == "--" {
            passthrough = true;
            i += 1;
            continue;
        }
        if a == "--json" {
            json_mode = true;
            i += 1;
            continue;
        }
        if (a == "-o" || a == "--output") && i + 1 < args.len() {
            output = Some(args[i + 1].clone());
            i += 2;
            continue;
        }
        if file.is_none() && !a.starts_with('-') {
            file = Some(a.clone());
            i += 1;
            continue;
        }
        if action == Action::Run && file.is_some() {
            prog_args.push(a.clone());
            i += 1;
            continue;
        }
        eprintln!("error: unexpected argument {:?}", a);
        return 2;
    }

    let path = match file {
        Some(p) => {
            if action == Action::Test && Path::new(&p).is_dir() {
                return run_test_dir(Path::new(&p));
            }
            p
        }
        None => {
            let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            if action == Action::Test {
                let root = find_manifest(&cwd).map(|m| m.root).unwrap_or(cwd);
                return run_test_dir(&root);
            }
            if let Some(m) = find_manifest(&cwd) {
                m.root.join(&m.entry).to_string_lossy().into_owned()
            } else {
                eprintln!(
                    "error: command needs a .fer file (or a ferrite.toml in the current project)"
                );
                return 2;
            }
        }
    };
    let src = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read {}: {}", path, e);
            return 3;
        }
    };

    let mode = if action == Action::Test {
        CompileMode::TestRunner
    } else {
        CompileMode::Program
    };
    let loader = FsLoader;
    let rust = match compile_with_loader(&src, &path, mode, &loader) {
        Ok(r) => r,
        Err(err) => {
            let err_src = err
                .file
                .as_deref()
                .and_then(|f| {
                    load_program(&src, &path, &loader)
                        .ok()
                        .and_then(|lp| lp.sources.get(f).cloned())
                        .or_else(|| fs::read_to_string(f).ok())
                })
                .unwrap_or_else(|| src.clone());
            if json_mode {
                eprintln!("{}", err.to_json(&path, Some(&err_src)));
            } else {
                eprintln!("{}", err.render(&path, &err_src));
            }
            return 1;
        }
    };

    if action == Action::Check {
        println!("ok: {} checks clean", path);
        return 0;
    }

    if action == Action::Build {
        let out_rs = output.unwrap_or_else(|| {
            let p = Path::new(&path);
            let stem = p.with_extension("rs");
            stem.to_string_lossy().into_owned()
        });
        if let Err(e) = fs::write(&out_rs, &rust) {
            eprintln!("error: cannot write {}: {}", out_rs, e);
            return 3;
        }
        println!("wrote {}", out_rs);
        return 0;
    }

    // Run or Test via rustc
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let td: PathBuf = env::temp_dir().join(format!("ferrite-{}-{}", process::id(), nonce));
    if let Err(e) = fs::create_dir_all(&td) {
        eprintln!("error: cannot create temp dir: {}", e);
        return 3;
    }
    let rs_path = td.join("prog.rs");
    let exe_path = td.join(if cfg!(windows) { "prog.exe" } else { "prog" });
    if let Err(e) = fs::write(&rs_path, &rust) {
        let _ = fs::remove_dir_all(&td);
        eprintln!("error: cannot write temp rust file: {}", e);
        return 3;
    }

    let opt_flag = if action == Action::Test { "-C" } else { "-O" };
    let mut cmd = Command::new("rustc");
    cmd.args(["--edition", "2021"]);
    if action == Action::Test {
        cmd.args([opt_flag, "opt-level=0"]);
    } else {
        cmd.arg("-O");
    }
    cmd.args(["-A", "warnings", "-o"])
        .arg(&exe_path)
        .arg(&rs_path);

    let cc = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            let _ = fs::remove_dir_all(&td);
            eprintln!("error: failed to invoke rustc: {}", e);
            return 2;
        }
    };
    if !cc.status.success() {
        let stderr = String::from_utf8_lossy(&cc.stderr);
        eprintln!(
            "error: rustc rejected generated code (transpiler bug):\n{}",
            stderr
        );
        let _ = fs::remove_dir_all(&td);
        return 2;
    }

    let status = Command::new(&exe_path).args(&prog_args).status();
    let _ = fs::remove_dir_all(&td);
    match status {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("error: failed to execute compiled binary: {}", e);
            1
        }
    }
}

fn run_test_dir(dir: &Path) -> i32 {
    let files = discover_test_files(dir);
    if files.is_empty() {
        eprintln!("no Ferrite test files found under {}", dir.display());
        return 1;
    }
    let mut files_ok = 0usize;
    let mut files_fail = 0usize;
    for f in &files {
        println!("===> {}", f.display());
        let code = cmd_compile(&[f.to_string_lossy().into_owned()], Action::Test);
        if code == 0 {
            files_ok += 1;
        } else {
            files_fail += 1;
        }
    }
    println!(
        "\nworkspace tests: {} file(s) passed, {} failed",
        files_ok, files_fail
    );
    if files_fail > 0 {
        1
    } else {
        0
    }
}
