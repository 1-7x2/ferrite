# Changelog

## v0.5.0 — zero-crate TCP & HTTP/1.1 networking, static concurrency/clone linter & release CI

### Language & Runtime (zero `unsafe`, zero external Rust crates)
- **Built-in TCP networking (`TcpListener`, `TcpStream`)**: `tcp_listen(addr)`
  (`local_addr()`, `accept()`, `clone()`) and `tcp_connect(addr)` (`peer_addr()`,
  `write_str(s)`, `read_line()`, `read_all()`, `close()`, `clone()`). Thread-safe
  `Arc`-backed handles work seamlessly with `spawn { ... }`.
- **Built-in HTTP/1.1 client (`HttpRes`, `http_get`, `http_post`)**: parses
  `http://` responses including `Transfer-Encoding: chunked`, exposes `status()`,
  `body()`, case-insensitive `header(name)`, and `json() -> Json throws`.
- **Time built-ins**: `now_ms() -> Int` and `sleep_ms(ms: Int)`.

### Static Linter (`ferrite lint`), LSP, Playground & Release CI
- **Static concurrency & performance linter (`compiler/src/lint.rs`)**:
  - `W001`: guaranteed blocking `ch.recv()` deadlock on an unshared channel
  - `W002`: detached `spawn { ... }` discarding `Task` with no `Channel` sync
  - `W003`: redundant `.clone()` on a local variable's final use outside loops
  - `W004`: `while true` loop with no `break`/`return`/`throw`/`.accept()`
  - Exposed via `ferrite lint [--json]`, LSP `DiagnosticSeverity::Warning`
    squiggles, and WASM `wasm_lint` in the offline browser playground.
- **Cross-platform Release workflow (`.github/workflows/release.yml`)**: builds
  native binaries for Linux x86_64, Windows x86_64, and macOS arm64 plus
  `ferrite_wasm.wasm` and `ferrite.gbnf` on `v*` tags.
- Updated Playground (364.6 KB WASM core, live lint badge, HTTP+JSON server
  example), VS Code extension (`0.5.0`, new types/built-ins, `Ferrite: Run
  Static Linter` command), and `grammar/ferrite.gbnf`.

### Tests & Live 4B/7B Benchmarks
- Expanded suite to 11 Rust unit tests + **63 integration checks** (including
  real loopback TCP echo & HTTP/1.1 GET+POST+JSON server/client tests).
- Live `http_json_roundtrip` benchmark (Ollama, `max-iters=4`, zero Ferrite pretraining):
  - **`qwen2.5-coder:7b`**: Ferrite **PASS** (2 iters, 35.7s) vs Raw Rust **FAIL** (4 iters, 47.9s) → **7/8 (87.5%) vs Rust 5/8 (62.5%)** across all tasks!
  - **`gemma4:e4b` (4B)**: Ferrite **PASS@1** (1 iter, 48.5s) vs Raw Rust (2 iters, 49.9s) → **4/5 (80%)** on a 4B model!

## v0.4.0 — built-in Json, Channel/spawn concurrency, ferrite.toml projects & 4B/7B benchmarks
- Added zero-crate RFC 8259 `Json`, OS-threaded `Channel<T>` + `spawn` + `Task`
  with pre-`rustc` move tracking (`E003`/`E036`), `ferrite.toml` manifests +
  `ferrite init` + directory `ferrite test`, and 60 integration checks.

## v0.3.0 — native Rust compiler, modules, Arena/Set, Auto-Fix, WASM Playground & VS Code
- Rewrote core compiler in zero-dependency Rust (`compiler/`) + WebAssembly target.
- Added multi-file `import`, `Set<T>`, `Arena<T>`/`Handle<T>`, `test` blocks,
  file/CLI I/O, deterministic `ferrite fix`, GBNF export, upgraded LSP, REPL,
  offline WASM playground, VS Code extension, and benchmark harness.

## v0.2.0 — prototype update
- Added `Maybe<T>`, ordered `Map<K, V>`, `fmt`, stdio LSP, `agent_loop.py`, CI.

## v0.1.0 — initial prototype
- Initial Python Ferrite → safe Rust transpiler and 25 integration tests.
