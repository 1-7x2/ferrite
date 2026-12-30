//! Zero-dependency WebAssembly C-ABI bridge for the browser Ferrite Playground.
//! Compiles with `cargo build --lib --target wasm32-unknown-unknown --release`.

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::slice;

use crate::autofix::autofix_source;
use crate::checker::CompileMode;
use crate::compile_with_loader;
use crate::diagnostics::{json_str, VERSION};
use crate::formatter::format_source;
use crate::gbnf::generate_gbnf;
use crate::lint_with_loader;
use crate::modules::MemoryLoader;

thread_local! {
    static RESULT_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn wasm_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::with_capacity(len);
    let ptr = v.as_mut_ptr();
    std::mem::forget(v);
    ptr
}

#[no_mangle]
pub extern "C" fn wasm_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() && len > 0 {
        unsafe {
            let _ = Vec::from_raw_parts(ptr, 0, len);
        }
    }
}

#[no_mangle]
pub extern "C" fn wasm_result_ptr() -> *const u8 {
    RESULT_BUF.with(|b| b.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn wasm_result_len() -> usize {
    RESULT_BUF.with(|b| b.borrow().len())
}

fn store_result(s: String) -> usize {
    RESULT_BUF.with(|b| {
        let mut buf = b.borrow_mut();
        *buf = s.into_bytes();
        buf.len()
    })
}

fn read_str(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

#[no_mangle]
pub extern "C" fn wasm_version() -> usize {
    store_result(VERSION.to_string())
}

/// Compiles Ferrite source and returns a JSON payload:
/// `{"ok": true, "rust": "..."}` or `{"ok": false, "error": {...}, "rendered": "..."}`
#[no_mangle]
pub extern "C" fn wasm_compile(ptr: *const u8, len: usize, test_mode: u32) -> usize {
    let src = read_str(ptr, len);
    let loader = MemoryLoader {
        files: HashMap::new(),
    };
    let mode = if test_mode != 0 {
        CompileMode::TestRunner
    } else {
        CompileMode::Program
    };
    let out = match compile_with_loader(&src, "playground.fer", mode, &loader) {
        Ok(rust) => format!("{{\"ok\": true, \"rust\": {}}}", json_str(&rust)),
        Err(err) => format!(
            "{{\"ok\": false, \"error\": {}, \"rendered\": {}}}",
            err.to_json("playground.fer", Some(&src)),
            json_str(&err.render("playground.fer", &src))
        ),
    };
    store_result(out)
}

#[no_mangle]
pub extern "C" fn wasm_format(ptr: *const u8, len: usize) -> usize {
    let src = read_str(ptr, len);
    store_result(format_source(&src))
}

/// Auto-fixes Ferrite source and returns JSON:
/// `{"source": "...", "applied": ["..."], "clean": true/false, "error": ...}`
#[no_mangle]
pub extern "C" fn wasm_autofix(ptr: *const u8, len: usize) -> usize {
    let src = read_str(ptr, len);
    let loader = MemoryLoader {
        files: HashMap::new(),
    };
    let outcome = autofix_source(&src, "playground.fer", CompileMode::Program, &loader, 16);
    let applied_json: Vec<String> = outcome
        .applied
        .iter()
        .map(|a| json_str(&a.description))
        .collect();
    let err_part = match &outcome.remaining_error {
        Some(e) => e.to_json("playground.fer", Some(&outcome.source)),
        None => "null".into(),
    };
    let out = format!(
        "{{\"source\": {}, \"applied\": [{}], \"clean\": {}, \"error\": {}}}",
        json_str(&outcome.source),
        applied_json.join(", "),
        if outcome.remaining_error.is_none() {
            "true"
        } else {
            "false"
        },
        err_part
    );
    store_result(out)
}

#[no_mangle]
pub extern "C" fn wasm_lint(ptr: *const u8, len: usize) -> usize {
    let src = read_str(ptr, len);
    let loader = MemoryLoader {
        files: HashMap::new(),
    };
    let out = match lint_with_loader(&src, "playground.fer", &loader) {
        Ok(warns) => {
            let items: Vec<String> = warns
                .iter()
                .map(|w| w.to_json("playground.fer", Some(&src)))
                .collect();
            format!("[{}]", items.join(", "))
        }
        Err(_) => "[]".into(),
    };
    store_result(out)
}

#[no_mangle]
pub extern "C" fn wasm_gbnf() -> usize {
    store_result(generate_gbnf())
}
