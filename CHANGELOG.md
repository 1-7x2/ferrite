# Changelog

## v0.3.0 — native Rust compiler, modules, Arena/Set, Auto-Fix, WASM Playground & VS Code

### Compiler & Multi-Language Architecture
- **Rewrote core compiler in zero-dependency Rust (`compiler/`)**: compiles to
  both a native single binary (`ferrite`) and a ~300 KB stripped WebAssembly
  module (`playground/ferrite_wasm.wasm`). Sub-millisecond checks, zero
  external Cargo dependencies, zero `unsafe` in emitted Rust.
- **Interactive Browser Playground (`playground/`)**: HTML + CSS + JS/TS UI
  powered by `ferrite_wasm.wasm` with offline `wasm_bundle.js` fallback (works
  directly over `file://` with zero server). Live Rust codegen, JSON diagnostic
  inspector, GBNF viewer, canonical formatting, and one-click Auto-Fix.
- **VS Code Language Extension (`editors/vscode/`)**: TypeScript LSP client,
  TextMate syntax grammar (`ferrite.tmLanguage.json`), snippets, and Run/Test/Fix
  commands.
- **Local-LLM Benchmark Harness (`tools/benchmark.mjs`)**: zero-dependency
  Node.js ESM suite evaluating Ferrite vs raw Rust on local Ollama/OpenAI
  models with exact runtime verification.

### Language v0.3
- **Multi-file modules (`import "path.fer"`)**: relative imports with diamond
  deduplication, missing-file (`E033`), circular-import (`E034`), and imported
  `main` (`E035`) diagnostics.
- **Ordered `Set<T>` (`BTreeSet<T>`)**: deterministic sorted iteration (`for x in s`,
  `to_list()`), `insert`, `remove`, `contains`, `len`, `is_empty`, `clear`,
  `clone`, plus `Set<T>([...])` / `List<T>([...])` initializers.
- **Handle-based graphs (`Arena<T>` + Copy `Handle<T>`)**: zero-lifetime,
  zero-`Rc<RefCell<_>>` graph/tree structures (`add`, `get`, `set`, `len`,
  `is_empty`, `handles`, `clone`; `Handle<T>` is `Copy` and works in `Set`/`Map`).
- **First-class unit tests (`test "desc" { ... }` + `ferrite test`)**: runs on
  both executables and library modules without `fn main()`, with `assert(cond, msg) throws`.
- **Safe systems/CLI I/O built-ins**: `args()`, `read_line()`, `read_file(path)`,
  `write_file(path, content)`, `file_exists(path)`, `env_get(name)`, `eprint(x)`.
- **Ergonomics for 4B–35B models**: statement block arms (`Variant(x) => { ... }`)
  and `_` payload wildcards in `match`, optional type annotations on `let`,
  `==`/`!=` (`PartialEq`) on structs and enums, UTF-8 char-safe `Str.slice()`,
  `Str.lines()`, `Str.is_empty()`, `List.get()`, `List.slice()`, `List.remove()`,
  `List.clear()`, `Maybe.or_throw()`, `Int/Float.min()/max()`, `Float.ceil()`.

### Small-Model Tooling
- **Deterministic Auto-Fixer (`ferrite fix`)**: repairs ownership (`E003`/`E005`/`E027`),
  mutability (`E004`), redundant `try` (`E030`), Copy `.clone()` (`E012`), typos,
  and cross-language muscle-memory bleed (`;`, `//`, `::`, `&&`/`||`/`!`, `vec![`,
  `println!(`, `List<T>{...}`, bare enum variants, `Some`/`None`, `.not()`,
  Rust/Python/JS method & type aliases like `.to_string()`, `.append()`, `i64`,
  `String`, `Vec`, `HashMap`) in <1ms and 0 tokens.
- **`source_line` in `--json` diagnostics**: embeds the exact offending source
  line so small models never miscount line numbers during repair loops.
- **GBNF grammar generator (`ferrite gbnf` → `grammar/ferrite.gbnf`)** for
  llama.cpp / Ollama constrained decoding.
- **Upgraded native LSP (`ferrite lsp`)**: added Quick Fix `codeAction`, `hover`
  types, and type-aware dot-`completion` alongside diagnostics and formatting.
- **Interactive REPL (`ferrite repl`)**: stateful session supporting `:show`,
  `:rust`, `:clear`, `:help`, `:quit`.
- **Upgraded `tools/agent_loop.py`**: supports `--autofix`, `--test`, `--gbnf`,
  and native binary dispatch.

### Tests & Benchmarks
- Expanded suite to 7 Rust unit tests + **55 integration checks** (including
  WASM verification).
- Live `qwen2.5-coder:7b` benchmark: tuning diagnostics + `ferrite fix` lifted
  Ferrite pass@4 from 1/5 (20%) to **4/5 (80%)**, matching pretrained raw Rust.

## v0.2.0 — prototype update
- Added `Maybe<T>`, ordered `Map<K, V>`, `List` helpers (`first`, `last`, `sort`,
  `reverse`), `Str.chars()`, `fmt`, stdio LSP (diagnostics + formatting),
  `tools/agent_loop.py`, CI, and 41 integration checks.

## v0.1.0 — initial prototype
- Python Ferrite → safe Rust transpiler with move/type/exhaustiveness/effect
  checking, one-error diagnostics (text + JSON), 5 examples, 14 error demos,
  and 25 integration tests.
