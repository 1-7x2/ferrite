<p align="center">
  <img src="assets/logo.svg" width="112" alt="Ferrite logo">
</p>
<h1 align="center">Ferrite</h1>
<p align="center">A programming language designed for small local LLMs (4B–35B), with Rust's memory safety and native speed.<br>No lifetimes, no <code>&amp;</code> borrows, no <code>unsafe</code> — compiles directly to safe Rust.</p>
<p align="center">
  <a href="https://github.com/1-7x2/ferrite/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/1-7x2/ferrite?style=flat-square&label=release"></a>
  <a href="https://github.com/1-7x2/ferrite/actions/workflows/ci.yml"><img alt="CI status" src="https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/1-7x2/ferrite/badges/ci.json&style=flat-square"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-green?style=flat-square"></a>
  <a href="tests/run_tests.py"><img alt="Tests: 74 passing" src="https://img.shields.io/badge/tests-74_passing-f97316?style=flat-square"></a>
  <a href="https://1-7x2.github.io/ferrite/"><img alt="WASM Playground" src="https://img.shields.io/badge/playground-WASM-38bdf8?style=flat-square"></a>
</p>

---

### Installation

**Windows**, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/1-7x2/ferrite/main/install.ps1 | iex
```

**macOS** and **Linux**, in a terminal:

```bash
curl -fsSL https://raw.githubusercontent.com/1-7x2/ferrite/main/install.sh | sh
```

It downloads the newest release binary, verifies its SHA-256 checksum, and puts `ferrite` on your `PATH`. Run it again any time to update. Or download a file yourself from [Releases](https://github.com/1-7x2/ferrite/releases/latest):

| Platform | Download |
| --- | --- |
| Windows (x64) | `ferrite-<version>-windows-x64.exe` |
| macOS (Apple Silicon) | `ferrite-<version>-macos-arm64` |
| macOS (Intel) | `ferrite-<version>-macos-x64` |
| Linux (x64) | `ferrite-<version>-linux-x64` |
| Browser WASM core | `ferrite-<version>-wasm.wasm` |
| Constrained decoding grammar | `ferrite-<version>.gbnf` |

Binaries aren't code-signed yet, so Windows or macOS may warn you the first time. `SHA256SUMS` in each release lists every file's checksum.

To run compiled programs (`ferrite run`, `ferrite test`, `ferrite repl`), install Rust (`rustc` edition 2021) from [rustup.rs](https://rustup.rs). Static commands (`check`, `fix`, `lint`, `fmt`, `build`, `lsp`, `gbnf`, `init`) work without `rustc`.

Prefer building from source (zero external crates, builds offline)?

```bash
cargo build --manifest-path compiler/Cargo.toml --release --bin ferrite
```

No install needed to try it: open the live [WASM Playground](https://1-7x2.github.io/ferrite/) (or double-click `playground/index.html` offline over `file://`). More options and troubleshooting in [docs/install.md](docs/install.md).

### Why Ferrite

Small local models (4B–35B) fail at raw Rust in predictable ways: lifetime annotations, borrow-checker fights on graphs (`Rc<RefCell<_>>`), `async`/`Arc<Mutex<_>>` concurrency boilerplate, missing stdlib JSON/HTTP without Cargo crates, and multi-error compiler dumps that stall the compile-and-fix loop.

Ferrite removes those failure modes structurally while compiling to **100% safe, zero-`unsafe` native Rust**:

- **Ownership without lifetimes** — move-by-default plus explicit `.clone()`, checked *inside* Ferrite before `rustc` runs. Models never see a Rust borrow-checker error.
- **Errors are repair instructions** — one `--json` diagnostic per run with exact `source_line`, `why`, `fix`, spec reference, and (when mechanically safe) a structured `auto_fix` edit.
- **Deterministic `ferrite fix`** — mechanically repairs missing `.clone()`, missing `mut`, typos, redundant `try`, and cross-language muscle memory (`;`, `//`, `::`, `&&`/`||`/`!`, `vec![`, `println!(`, `List<T>{...}`, `.to_string()`, `.append()`, `.not()`, `i64`/`String`/`HashMap`) in `<1ms` and 0 LLM tokens.

### What it does

- **Safe data structures**: `List<T>`, `Maybe<T>`, deterministic sorted `Map<K, V>` and `Set<T>` (`BTreeMap`/`BTreeSet`), plus **`Arena<T>` + Copy `Handle<T>`** for lifetime-free graphs and trees (`examples/graph_bfs.fer`)
- **Zero-crate JSON & Networking**: built-in RFC 8259 `Json` (`json_parse`, `json_stringify`, exhaustive `match`, `.get()`, `.at()`), `TcpListener`, `TcpStream`, `HttpRes`, `http_get`, `http_post` (including chunked responses), `now_ms`, and `sleep_ms` (`examples/http_json_loopback.fer`)
- **Structured OS concurrency**: real OS threads via `Channel<T>` + `let t = spawn { ... }` + `t.join()`, move-checked before `rustc` (`E003`/`E036`) with zero `async`, zero lifetimes, and zero `Arc<Mutex<_>>` boilerplate (`examples/parallel_workers.fer`)
- **Static linter (`ferrite lint`)**: catches guaranteed channel `recv()` deadlocks (`W001`), detached `spawn` (`W002`), redundant last-use `.clone()` (`W003`), and exit-less `while true` loops (`W004`) in CLI, LSP, and Playground
- **Modules, tests & projects**: multi-file `import "path.fer"` (`E033`–`E035`), first-class `test "name" { ... }` blocks, `ferrite init`, `ferrite.toml` manifests, and recursive directory `ferrite test`
- **Complete local-LLM toolchain**: canonical `ferrite fmt`, interactive `ferrite repl`, native stdio `ferrite lsp` (diagnostics, lint warnings, formatting, hover types, dot-completion, Quick Fixes), `ferrite gbnf` for llama.cpp/Ollama constrained decoding, offline WASM Playground (`playground/`), VS Code extension (`editors/vscode/`), agent repair loop (`tools/agent_loop.py`), and Ferrite-vs-Rust benchmark harness (`tools/benchmark.mjs`)

### Quick taste

A self-contained multi-threaded HTTP/1.1 + JSON server & client — zero external crates, zero lifetimes, zero `unsafe`:

```ferrite
fn serve_once(listener: TcpListener) -> Bool throws {
    let conn = try listener.accept()
    while true {
        match try conn.read_line() {
            Maybe.Some(h) => { if h.is_empty() { break } },
            Maybe.None => { break },
        }
    }
    let body = "{\"status\":\"ok\",\"value\":123}"
    let resp = "HTTP/1.1 200 OK\r\nContent-Length: " + body.len().to_str() + "\r\n\r\n" + body
    try conn.write_str(resp)
    conn.close()
    return true
}

fn main() throws {
    let listener = try tcp_listen("127.0.0.1:0")
    let addr = listener.local_addr()
    let srv = spawn { let ok = catch serve_once(listener) { e => false } }
    let resp = try http_get("http://" + addr + "/")
    let data = try resp.json()
    srv.join()
    print("status = " + data.get("status").unwrap_or(Json.Null).as_str().unwrap_or("?"))
    print("value = " + data.get("value").unwrap_or(Json.Null).as_int().unwrap_or(0).to_str())
}
```

### Live local-model benchmarks (4B & 7B)

Measured with `tools/benchmark.mjs` on local Ollama models (`max-iters=4`, exact compiled stdout verification, **zero Ferrite pretraining** vs billions of tokens of Rust):

| Model | Scope | Raw Rust (pretrained) | Ferrite v0.5 | Highlights |
| --- | --- | --- | --- | --- |
| `qwen2.5-coder:7b` (7B) | 8 tasks | 5/8 (62.5%) | **7/8 (87.5%)** | Beat Rust on `json_config` and `http_json_roundtrip`; `PASS@1` on `shapes_enum` and `parallel_sum` |
| `gemma4:e4b` (4B) | 5 tasks | 5/5 (100%) | **4/5 (80%)** | **`PASS@1`** on both 4-thread `parallel_sum` (7.5s vs Rust 9.1s) and `http_json_roundtrip` (48.5s vs Rust 2 iters) |

Run it yourself against Ollama, llama.cpp, LM Studio, or vLLM:

```bash
node tools/benchmark.mjs --model qwen2.5-coder:7b --max-iters 4
python tools/agent_loop.py --model qwen2.5-coder:7b --autofix --prompt "Parse CSV ints and print their mean" --out mean.fer
```

### Documentation

| Page | What is in it |
| --- | --- |
| [Install guide](docs/install.md) | One-line installers, manual downloads, SHA-256 verification, building from source, VS Code setup, uninstall |
| [Language specification](SPEC.md) | Complete v0.5 grammar, types, ownership rules, effects, stdlib, concurrency, networking, and error catalog (`E001`–`E036`, `W001`–`W004`) |
| [Model card](MODEL_CARD.md) | Compact system-prompt grammar reference for 4B–35B local models |
| [Benchmarks](benchmarks/README.md) | Full 4B & 7B Ferrite-vs-Rust benchmark tables and methodology |
| [Playground](playground/index.html) | Zero-server browser compiler, Rust codegen inspector, linter, and one-click Auto-Fix powered by `ferrite_wasm.wasm` |
| [VS Code extension](editors/vscode/package.json) | `.fer` syntax highlighting, snippets, and native `ferrite lsp` integration |
| [GBNF grammar](grammar/ferrite.gbnf) | Grammar file for llama.cpp / Ollama constrained decoding |
| [Changelog](CHANGELOG.md) | Version history from v0.1 through v0.5 |

### Contributing

Bug reports and ideas are welcome in [Issues](https://github.com/1-7x2/ferrite/issues). Before opening a pull request, read the [contributing guide](CONTRIBUTING.md). To report a security problem, see the [security policy](SECURITY.md).

### License

Ferrite is [MIT licensed](LICENSE).
