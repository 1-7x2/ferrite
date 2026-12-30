# Security policy

## Reporting a problem

Please don't report security problems in a public issue, pull request, or discussion.

Report them privately instead: open the repository's **Security** tab and click **Report a vulnerability**, or go directly to [the private report form](https://github.com/1-7x2/ferrite/security/advisories/new). Only the maintainer sees the report.

Please include:

- what the problem is and what impact it has
- the smallest `.fer` file, command, or steps needed to reproduce it
- `ferrite --version` (or commit hash) and your operating system

Ferrite is a small prototype project, so responses are best effort. You will receive a reply once the report is reviewed, and credit in the advisory if it leads to a fix.

## What counts

Because Ferrite compiles source code to native binaries, exposes networking and file I/O built-ins, runs an LSP server, and provides one-line installer scripts, these areas matter most:

- **Compiler soundness / memory safety**: accepted `.fer` code that emits `unsafe` Rust, triggers undefined behavior, or bypasses Ferrite's ownership/thread-safety checks
- **Code generation injection**: string, identifier, or filename escaping bugs in `compiler/src/` that inject arbitrary Rust code into generated `.rs` output
- **Module loader traversal**: `import "..."` paths escaping intended workspace boundaries unexpectedly or causing uncontrolled resource exhaustion
- **Auto-fixer / formatter / LSP**: `ferrite fix` or `ferrite lsp` modifying files outside the target document or executing unintended commands
- **Playground / WASM**: XSS or script injection in `playground/` when rendering compiler diagnostics or source code
- **Installers & releases**: integrity or checksum verification bypasses in `install.ps1`, `install.sh`, or `.github/workflows/release.yml`
- **Built-in HTTP / TCP / JSON runtime**: denial-of-service panics, unbounded memory allocation on malformed inputs, or request-splitting bugs in `compiler/src/runtime.rs`

Issues in downstream tools (`rustc`, Ollama, llama.cpp, or third-party LLMs) belong with those projects. Note also that built-in `http_get` / `http_post` supports plain `http://` only (no TLS) by design so generated programs remain zero-crate; do not send secrets over unencrypted `http://` connections.

## Supported versions

Fixes land on `main` and are included in the next release. Only the latest release is supported.
