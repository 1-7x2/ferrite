# Ferrite

**A programming language designed to be written correctly by small local LLMs
(4B–35B), with Rust's memory safety and native speed — because it compiles to
100% safe Rust.**

Status: **v0.4 prototype.** Zero-dependency native Rust compiler (`compiler/`)
targeting both a native CLI binary (`ferrite`) and **WebAssembly**
(`playground/ferrite_wasm.wasm`, ~327 KB) — with built-in zero-crate **JSON**,
**structured OS concurrency (`Channel<T>` + `spawn` + `Task`)**, **`Arena<T>` +
`Handle<T>` graphs**, **multi-file modules**, **`ferrite.toml` projects**,
deterministic **auto-fixer (`ferrite fix`)**, **GBNF grammar**, upgraded **LSP**,
**REPL**, offline **WASM playground**, **VS Code extension**, and a live
Ferrite-vs-Rust **local-LLM benchmark suite**.

**Verification:** 9/9 Rust compiler unit tests + **60/60 integration checks**
pass across Windows and Ubuntu CI.

## Why this exists

Small local models fail at Rust in predictable ways: lifetime annotations,
borrow-checker fights on graphs (`Rc<RefCell<_>>`), async/`Arc<Mutex<_>>`
concurrency boilerplate, missing stdlib JSON without Cargo/`serde`, and
multi-error compiler dumps. Ferrite eliminates those failure modes structurally:

- **No lifetimes, no `&` references.** Move-by-default + explicit `.clone()`.
  Ferrite checks ownership *before* `rustc`, so the model never sees a
  borrow-checker error.
- **Graphs without borrow-checker pain.** Built-in `Arena<T>` + Copy `Handle<T>`
  + ordered `Set<Handle<T>>` compile to zero-`unsafe` safe Rust.
- **Concurrency without `async`/`Arc<Mutex<_>>`/lifetimes.** Owned message
  passing via `Channel<T>` + `let t = spawn { ... }` + `t.join()`. Real OS
  threads, zero data races, move-checked before `rustc` (`E003`/`E036`).
- **Built-in safe `Json` (zero external crates).** RFC 8259 `json_parse` /
  `json_stringify`, exhaustive `match`, and ergonomic `.get()` / `.at()` /
  `.as_str()` / `.as_int()` accessors.
- **Errors are repair instructions — plus deterministic `ferrite fix`.** Every
  diagnostic has a stable code, location, offending `source_line`, `why`, `fix`,
  spec rule, and (when safe) a structured `auto_fix` edit repairing mechanical
  ownership, mutability, and cross-language muscle-memory mistakes in `<1ms`
  and 0 LLM tokens.
- **Project workflow (`ferrite.toml`).** `ferrite init`, manifest-driven
  `ferrite run`/`build`/`check`, and workspace directory `ferrite test`.
- **Best language for each component:**
  - **Rust** (`compiler/`): zero-crate native compiler, formatter, auto-fixer,
    project runner, LSP, REPL, GBNF generator, and `wasm32` core.
  - **HTML + CSS + JS/TS** (`playground/`): zero-server offline playground
    powered by `ferrite_wasm.wasm`.
  - **TypeScript + TextMate JSON** (`editors/vscode/`): VS Code extension.
  - **JavaScript (Node ESM)** (`tools/benchmark.mjs`): local-LLM benchmark suite.
  - **Python** (`ferrite.py`, `tools/agent_loop.py`, `tests/run_tests.py`):
    CLI shim, local agent loop driver, and integration test suite.

## Quickstart

Requires `rustc` + `cargo` (edition 2021). Optional: Python 3.10+ (test runner
and `agent_loop.py`), Node.js 20+ (`benchmark.mjs` and WASM check).

```sh
# 1. Build the native Rust compiler binary (zero external crates, builds offline)
cargo build --manifest-path compiler/Cargo.toml --release --bin ferrite

# 2. Scaffold and run a project (ferrite.toml)
./compiler/target/release/ferrite init my_app
cd my_app
../compiler/target/release/ferrite run
../compiler/target/release/ferrite test

# 3. Run examples directly
./compiler/target/release/ferrite run examples/parallel_workers.fer
./compiler/target/release/ferrite run examples/json_config.fer
./compiler/target/release/ferrite run examples/graph_bfs.fer
./compiler/target/release/ferrite run examples/modules_demo/main.fer
./compiler/target/release/ferrite test examples/unit_tests.fer
./compiler/target/release/ferrite fix broken.fer
./compiler/target/release/ferrite fmt examples/grades.fer
./compiler/target/release/ferrite repl
./compiler/target/release/ferrite lsp
./compiler/target/release/ferrite gbnf -o grammar/ferrite.gbnf

# 4. Run Rust unit tests + 60 integration checks
cargo test --manifest-path compiler/Cargo.toml
python tests/run_tests.py
```

Open `playground/index.html` directly in any browser (works offline via
`file://` with zero server) to test the real Rust compiler in WebAssembly!

## A taste of Ferrite v0.4

Parallel OS threads + safe zero-crate JSON:

```ferrite
fn main() throws {
    let doc = try json_parse("{\"app\":\"ferrite\",\"ports\":[8080,8443]}")
    let app = doc.get("app").unwrap_or(Json.Null).as_str().unwrap_or("?")
    let port = doc.get("ports").unwrap_or(Json.Null).at(0).unwrap_or(Json.Null).as_int().unwrap_or(0)
    print(app + ":" + port.to_str())

    let ch = Channel<Int>()
    let mut tasks = List<Task>()
    for i in range(1, 5) {
        let tx = ch.clone()
        tasks.push(spawn { tx.send(i * i) })
    }
    for t in tasks { t.join() }
    ch.close()

    let mut sum = 0
    while true {
        match ch.try_recv() {
            Maybe.Some(v) => { sum = sum + v },
            Maybe.None => { break },
        }
    }
    print("sum = " + sum.to_str())
}
```

## Live local-model benchmarks (4B & 7B via Ollama)

Using `tools/benchmark.mjs` against real local Ollama models (`max-iters=4`,
**zero tokens of Ferrite in pretraining** vs billions of tokens of Rust):

### `qwen2.5-coder:7b` (all 7 tasks — Ferrite beats pretrained raw Rust!)

| Task | Raw Rust (pretrained) | Ferrite v0.4 | Notes |
|---|---|---|---|
| `wordfreq` | PASS (1 iter) | **PASS** (3 iters) | Ordered `Map<Str, Int>` + `Maybe<T>` |
| `csv_stats` | PASS (2 iters, 9.0s) | **PASS** (2 iters, 7.7s) | `source_line` in `--json` fixed line miscounting |
| `shapes_enum` | PASS (1 iter, 6.6s) | **PASS@1** (1 iter, 6.6s) | 6 deterministic `ferrite fix` saves |
| `dedup_sort` | PASS (3 iters, 8.5s) | **PASS** (2 iters, 10.4s) | Fewer iterations than Rust (3 auto-fixes) |
| `json_config` | **FAIL** (4 iters, 29.9s) | **PASS** (2 iters, 25.8s) | Built-in `Json` vs raw `rustc` without crates |
| `parallel_sum` | PASS (1 iter, 5.0s) | **PASS@1** (1 iter, 5.7s) | 4 OS threads + `Channel<Int>` on the first try! |
| `graph_bfs` | FAIL (wrong algo) | FAIL (compiled, wrong algo) | Both compiled; same 7B DFS/BFS slip |
| **Total** | **5/7 (71.4%)** | **6/7 (85.7%)** | **Ferrite beats raw Rust on 7B despite 0 pretraining** |

### `gemma4:e4b` (4B local model, 4 tasks)

- `parallel_sum`: **PASS@1 in 7.5s** (faster than Rust's 9.1s — 4B model wrote safe 4-thread Ferrite on the first try!)
- `shapes_enum`: **PASS** (2 iters, 5 auto-fixes), `json_config`: **PASS** (4 iters, 3 auto-fixes), `wordfreq`: FAIL → **3/4 (75%)** on a 4B model.

See [benchmarks/README.md](benchmarks/README.md) for full details and CLI usage.

## Repository layout

```
compiler/          Zero-dependency Rust compiler crate (native binary + wasm32 core):
                   lexer, parser, modules, project (ferrite.toml), type/move/effect/spawn
                   checker, safe Rust codegen, Json & Channel/Task runtimes, formatter,
                   deterministic auto-fixer, LSP, REPL, GBNF
playground/        Offline HTML/CSS/JS interactive playground + compiled ferrite_wasm.wasm
editors/vscode/    TypeScript VS Code extension, TextMate grammar, snippets, LSP client
grammar/           Generated GBNF grammar (ferrite.gbnf) for llama.cpp / Ollama
tools/             benchmark.mjs (Node Ferrite-vs-Rust harness) + agent_loop.py
benchmarks/        Recorded 4B & 7B local-LLM benchmark reports
examples/          13 runnable/testable programs (including parallel_workers, json_config,
                   graph_bfs, sets_and_slices, modules_demo/, unit_tests, file_io)
errors/            24 diagnostic demo files (E001–E036)
tests/             run_tests.py (60 checks), test_wasm.mjs, regression cases
ferrite.py         CLI shim (auto-dispatches to native Rust binary; --python for v0.2 fallback)
ferrite_lang/      Legacy v0.2 stdlib-only Python prototype reference
SPEC.md            Full v0.4 language specification
MODEL_CARD.md      Compact grammar card for 4B–35B model system prompts
```
