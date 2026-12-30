# Changelog

## v0.4.0 — built-in Json, Channel/spawn concurrency, ferrite.toml projects & 4B/7B benchmarks

### Language & Runtime (zero `unsafe`, zero external Rust crates)
- **Built-in safe `Json`**: RFC 8259 `json_parse(src: Str) -> Json throws` and
  deterministic sorted-key `json_stringify(val: Json) -> Str`, exhaustive `match`
  over `Json.Null`/`Bool`/`Num`/`Str`/`Arr`/`Obj`, and ergonomic accessors
  (`get`, `at`, `as_str`, `as_int`, `as_num`, `as_bool`, `as_arr`, `as_obj`,
  `is_null`, `to_str`, `clone`).
- **Structured OS concurrency (`Channel<T>`, `spawn { ... }`, `Task`)**: real OS
  threads (`std::thread::spawn`) communicating via owned messages over shared
  `Channel<T>` handles (`send`, `recv`, `try_recv`, `close`, `is_closed`, `len`,
  `clone`) and `Task` handles (`join`, `is_done`, `clone`). Move-checked by
  Ferrite before `rustc` (`E003`/`E005` on captured outer values, `E036` for
  `return`/`throw` inside `spawn`) — zero `async`, zero lifetimes, zero
  `Arc<Mutex<_>>` boilerplate.

### Project & Workspace Tooling
- **`ferrite.toml` manifests & `ferrite init [dir]`**: scaffolds `ferrite.toml`,
  `src/main.fer`, and `src/lib.fer`. `ferrite run`, `ferrite build`, and
  `ferrite check` auto-resolve `entry` from `ferrite.toml` when invoked with no
  file argument.
- **Workspace test discovery (`ferrite test [dir]`)**: recursively discovers and
  runs all `.fer` files containing `test "..."` blocks.
- Updated WASM compiler core (`326.9 KB`), offline Playground (added Parallel
  Workers and Safe Json examples), VS Code TextMate grammar & snippets, LSP
  completions (`Json.*`, `json_parse`, `json_stringify`), and `grammar/ferrite.gbnf`.

### Tests & Multi-Model Benchmarks
- Expanded suite to 9 Rust unit tests + **60 integration checks**.
- Live Ollama benchmarks (`max-iters=4`, zero Ferrite pretraining):
  - **`qwen2.5-coder:7b`**: Ferrite **6/7 (85.7%)** vs Raw Rust **5/7 (71.4%)** —
    Ferrite beat raw Rust on `json_config` (PASS in 2 iters vs Rust FAIL) and
    passed 4-thread `parallel_sum` on the **first try (`PASS@1`, 5.7s)**.
  - **`gemma4:e4b` (4B)**: passed 4-thread `parallel_sum` **PASS@1 in 7.5s**
    (faster than Rust's 9.1s), plus `shapes_enum` and `json_config` (**3/4**).

## v0.3.0 — native Rust compiler, modules, Arena/Set, Auto-Fix, WASM Playground & VS Code
- Rewrote core compiler in zero-dependency Rust (`compiler/`) + WebAssembly target.
- Added multi-file `import "path.fer"`, ordered `Set<T>`, `Arena<T>` + Copy
  `Handle<T>`, built-in `test` blocks, safe file/CLI I/O, deterministic
  `ferrite fix`, `source_line` in `--json`, GBNF export, upgraded LSP
  (quickfix/hover/dot-completion), REPL, offline WASM playground, VS Code
  extension, and Node.js benchmark harness.

## v0.2.0 — prototype update
- Added `Maybe<T>`, ordered `Map<K, V>`, `List` helpers, `Str.chars()`, `fmt`,
  stdio LSP (diagnostics + formatting), `tools/agent_loop.py`, CI, and 41 checks.

## v0.1.0 — initial prototype
- Python Ferrite → safe Rust transpiler with move/type/exhaustiveness/effect
  checking, one-error diagnostics (text + JSON), 5 examples, 14 error demos,
  and 25 integration tests.
