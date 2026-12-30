# Ferrite

**A programming language designed to be written correctly by small local LLMs
(4B–35B), with Rust's memory safety and native speed — because it compiles to
100% safe Rust.**

Status: **v0.3 prototype.** Rewritten from Python into a **zero-dependency
native Rust compiler** (`compiler/`) that targets both a native CLI binary
(`ferrite`) and **WebAssembly** (`playground/ferrite_wasm.wasm`, ~300 KB) —
paired with a zero-server HTML/CSS/JS interactive playground, TypeScript VS
Code extension, GBNF constrained-decoding grammar, deterministic auto-fixer,
interactive REPL, and Node.js Ferrite-vs-Rust local-LLM benchmark suite.

**Verification:** 7/7 Rust compiler unit tests + **55/55 integration checks**
pass (exact output of compiled programs, 22 diagnostic checks, multi-file
modules, built-in `ferrite test`, file I/O, deterministic `ferrite fix`,
canonical `ferrite fmt`, native LSP quickfix/hover/dot-completion/formatting,
stateful REPL, GBNF export, mocked agent loop, and Node.js WASM verification).

## Why this exists

Small local models fail at Rust in predictable ways: lifetime annotations,
borrow-checker fights on graphs/trees (`Rc<RefCell<_>>`), trait resolution,
macro syntax, and multi-error compiler dumps that stall the compile→fix loop.
Ferrite eliminates those failure modes by design:

- **No lifetimes, no `&` references.** Move-by-default + explicit `.clone()`.
  Ferrite checks ownership *before* `rustc`, so the model never sees a
  borrow-checker error.
- **Graphs without borrow-checker pain.** Built-in `Arena<T>` + Copy
  `Handle<T>` + ordered `Set<Handle<T>>` compile to zero-`unsafe` safe Rust.
- **One obvious way per task.** No shadowing, no closures, no user generics, no
  macros, no semicolons, no string interpolation. Braces and `#` comments.
- **Effects in signatures.** `throws` / `try` / `catch` — ignoring a possible
  failure is a compile error (`E007`).
- **Errors are repair instructions — plus deterministic `ferrite fix`.** Every
  diagnostic has a stable code, exact location, offending `source_line`, `why`,
  `fix`, spec rule, and (when safe) a structured `auto_fix` edit. Mechanical
  ownership/mutability/muscle-memory slip-ups (`;`, `//`, `::`, `&&`/`||`/`!`,
  `vec![`, `println!(`, `List<T>{...}`, bare enum variants, `.to_string()`,
  `.append()`, `.not()`, missing `mut`, missing `.clone()`) are repaired in
  **<1ms and 0 LLM tokens**.
- **Constrained decoding ready.** `ferrite gbnf` exports a llama.cpp / Ollama
  GBNF grammar (`grammar/ferrite.gbnf`) so invalid syntax cannot be sampled.
- **Best language for each component:**
  - **Rust** (`compiler/`): zero-crate native compiler, formatter, auto-fixer,
    LSP (diagnostics + formatting + hover + dot-completion + quick fixes), REPL,
    test runner, GBNF exporter, and `wasm32` core.
  - **HTML + CSS + JS/TS** (`playground/`): zero-server offline playground
    powered by the real compiled Rust WASM core (`ferrite_wasm.wasm`).
  - **TypeScript + TextMate JSON** (`editors/vscode/`): VS Code extension with
    syntax highlighting, snippets, and native LSP client.
  - **JavaScript (Node ESM)** (`tools/benchmark.mjs`): Ferrite-vs-Rust local-LLM
    benchmark suite.
  - **Python** (`ferrite.py`, `tools/agent_loop.py`, `tests/run_tests.py`,
    `ferrite_lang/`): CLI shim (auto-dispatches to native Rust binary), local
    agent loop driver, integration test runner, and legacy v0.2 reference.

## Quickstart

Requires `rustc` + `cargo` (edition 2021). Optional: Python 3.10+ (for test
runner / `agent_loop.py`) and Node.js 20+ (for `benchmark.mjs` / WASM test).

```sh
# 1. Build the native Rust compiler binary (zero external crates, builds offline)
cargo build --manifest-path compiler/Cargo.toml --release --bin ferrite

# 2. Run Ferrite commands (or use `python ferrite.py ...`, which auto-uses the native binary)
./compiler/target/release/ferrite run examples/graph_bfs.fer
./compiler/target/release/ferrite run examples/modules_demo/main.fer
./compiler/target/release/ferrite test examples/unit_tests.fer
./compiler/target/release/ferrite build examples/stats.fer
./compiler/target/release/ferrite check --json errors/e_move.fer
./compiler/target/release/ferrite fix broken.fer
./compiler/target/release/ferrite fmt examples/grades.fer
./compiler/target/release/ferrite repl
./compiler/target/release/ferrite lsp
./compiler/target/release/ferrite gbnf -o grammar/ferrite.gbnf

# 3. Run all Rust unit tests + 55 integration checks
cargo test --manifest-path compiler/Cargo.toml
python tests/run_tests.py
```

Open `playground/index.html` directly in any browser (works offline via
`file://` with zero server) to test the real Rust compiler in WebAssembly!

## A taste of Ferrite v0.3

Graph BFS with `Arena<T>`, Copy `Handle<T>`, and ordered `Set<Handle<Node>>` —
zero lifetimes, zero `Rc<RefCell<_>>`, compiles to 100% safe Rust:

```ferrite
struct Node {
    label: Str,
    neighbors: List<Handle<Node>>,
}

fn main() {
    let mut graph = Arena<Node>()
    let a = graph.add(Node { label: "A", neighbors: List<Handle<Node>>() })
    let b = graph.add(Node { label: "B", neighbors: List<Handle<Node>>() })
    graph.set(a, Node { label: "A", neighbors: [b] })

    let mut visited = Set<Handle<Node>>()
    visited.insert(a)
    print("visited A: " + visited.contains(a).to_str())
}
```

Built-in unit tests (`ferrite test examples/unit_tests.fer`) and multi-file
modules (`import "math.fer"`):

```ferrite
import "math.fer"

test "vec_add works" {
    let c = vec_add(Vec2 { x: 2, y: 3 }, Vec2 { x: 4, y: 5 })
    try assert(c == Vec2 { x: 6, y: 8 }, "vec_add mismatch")
}
```

Deterministic diagnostics (`--json`) with offending `source_line` and machine
`auto_fix`:

```json
{
  "code": "E003",
  "file": "errors/e_move.fer",
  "line": 4,
  "col": 11,
  "source_line": "    print(a)",
  "message": "`a` was moved and is used again",
  "why": "every value has one owner; line 3 gave ownership away",
  "fix": "clone at the site that takes ownership (line 3): `a.clone()`",
  "rule": "§5 ownership",
  "auto_fix": {
    "kind": "insert_clone",
    "description": "Insert `.clone()` on line 3",
    "line": 3, "col": 14, "end_line": 3, "end_col": 14,
    "replacement": ".clone()"
  }
}
```

## Live local-model benchmark (`qwen2.5-coder:7b`)

Using `tools/benchmark.mjs` against a real local `qwen2.5-coder:7b` (Ollama,
`max-iters=4`, zero tokens of Ferrite in pretraining vs billions of tokens of
Rust):

| Task | Raw Rust (pretrained) | Ferrite v0.3 (before auto-fix tuning) | Ferrite v0.3 (with `source_line` + `ferrite fix`) |
|---|---|---|---|
| `wordfreq` | PASS (1 iter) | PASS (3 iters) | **PASS** (3 iters) |
| `csv_stats` | PASS (2 iters, 9.0s) | FAIL (4 iters) | **PASS** (2 iters, 7.7s) |
| `shapes_enum` | PASS (1 iter, 6.6s) | FAIL (4 iters) | **PASS@1** (1 iter, 6.6s, 6 auto-fixes) |
| `dedup_sort` | PASS (3 iters) | FAIL (4 iters) | **PASS** (2 iters, 3 auto-fixes) |
| `graph_bfs` | FAIL (compiled, wrong algo) | FAIL (compiled, wrong algo) | Compiled (9–13 auto-fixes; same 7B DFS/BFS slip) |
| **Total** | **4/5 (80%)** | **1/5 (20%)** | **4/5 (80%)** |

See [benchmarks/README.md](benchmarks/README.md) for full details and how to run
the benchmark on your own 4B–35B local models.

## Using Ferrite with a local model

```sh
# Run the agent compile -> autofix -> JSON diagnostic loop against Ollama / llama.cpp / LM Studio
python tools/agent_loop.py --model qwen2.5-coder:7b --autofix \
    --prompt "Parse a comma-separated list of integers and print their mean" \
    --out mean.fer

# Compare Ferrite vs Rust on your own local model
node tools/benchmark.mjs --model qwen2.5-coder:7b --max-iters 4
```

## Repository layout

```
compiler/          Zero-dependency Rust compiler crate (native binary + wasm32 core):
                   lexer, parser, modules, type/move/effect checker, safe Rust codegen,
                   canonical formatter, deterministic auto-fixer, LSP, REPL, GBNF
playground/        Offline HTML/CSS/JS interactive playground + compiled ferrite_wasm.wasm
editors/vscode/    TypeScript VS Code extension, TextMate grammar, snippets, LSP client
grammar/           Generated GBNF grammar (ferrite.gbnf) for llama.cpp / Ollama
tools/             benchmark.mjs (Node Ferrite-vs-Rust harness) + agent_loop.py
benchmarks/        Recorded local-LLM benchmark reports & methodology
examples/          11 runnable/testable programs (including graph_bfs, sets_and_slices,
                   modules_demo/, unit_tests, file_io)
errors/            22 diagnostic demo files (E001–E034)
tests/             run_tests.py (55 checks), test_wasm.mjs, regression cases
ferrite.py         CLI shim (auto-dispatches to native Rust binary; --python for v0.2 fallback)
ferrite_lang/      Legacy v0.2 stdlib-only Python prototype reference
SPEC.md            Full v0.3 language specification
MODEL_CARD.md      Compact grammar card for 4B–35B model system prompts
```
