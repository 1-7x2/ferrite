# Contributing to Ferrite

Thanks for helping. Ferrite is designed to be written correctly by small local LLMs (4B–35B) while compiling to 100% safe, it's native Rust, so every change should keep the language small, unambiguous, and mechanically repairable.

## Issues

Open an issue with one of the forms:

- **Bug report**: what happened, the smallest `.fer` snippet that reproduces it, your OS, and `ferrite --version` (or commit hash).
- **Feature request**: the problem small models or users hit first, then the proposed design.

Maintainer-only labels (`release/minor`, `release/major`, `spam`, `needs info`, `contributor`) are guarded by the Triage workflow. Security issues go through the private advisory form instead: see [SECURITY.md](SECURITY.md).

## Pull requests

1. Create a branch with a short kebab-case name describing the change (`fix-spawn-capture`, not `patch-1`).
2. Keep the diff focused on the issue. Avoid unrelated reformatting or renames.
3. Run the checks below before opening or updating a pull request.
4. Fill in the pull request template. CI runs Rust formatting/Clippy, cross-platform tests on **Linux, Windows, and macOS**, WebAssembly verification, and installer syntax checks.

### Local checks

```bash
# Rust formatting, Clippy (native + wasm32), and compiler unit tests
cd compiler
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --lib --target wasm32-unknown-unknown -- -D warnings
cargo test
cargo build --release --bin ferrite
cd ..

# Full integration suite (examples, diagnostics, modules, test runner, fix, lint, fmt, LSP, REPL, WASM)
python tests/run_tests.py

# WebAssembly & JS syntax checks (if playground/, tools/, or compiler/ changed)
node tests/test_wasm.mjs
node --check playground/app.js
node --check tools/benchmark.mjs
```

If you changed `compiler/src/`, also rebuild the checked-in WebAssembly playground bundle and GBNF grammar so `playground/` and `grammar/ferrite.gbnf` stay in sync:

```bash
cargo build --manifest-path compiler/Cargo.toml --lib --target wasm32-unknown-unknown --profile wasm-release
cp compiler/target/wasm32-unknown-unknown/wasm-release/ferrite_core.wasm playground/ferrite_wasm.wasm
./compiler/target/release/ferrite gbnf -o grammar/ferrite.gbnf
```

### Rules that always apply

- **Zero `unsafe` in emitted Rust.** Accepted `.fer` programs must always compile cleanly with `rustc --edition 2021` with zero `unsafe` blocks and zero lifetime annotations. If `rustc` ever rejects a program that Ferrite accepted, that is a compiler bug.
- **Zero external crates in `compiler/`.** The compiler builds offline using Rust `std` only. Keep it dependency-free.
- **Small-model ergonomics first.** Every new error must emit a stable `E###` code, `why`, concrete `fix`, `SPEC.md` rule reference, and `auto_fix` when a mechanical repair is unambiguous.
- **Keep `MODEL_CARD.md` compact.** It goes directly into 4B–35B model system prompts; update `SPEC.md`, `MODEL_CARD.md`, and `grammar/ferrite.gbnf` whenever syntax or stdlib changes.
- **Existing tests only grow.** Add regression cases in `tests/cases/` or error demos in `errors/`; never weaken or delete existing checks.
- **Windows, macOS, and Linux.** Path handling, temp files, line endings, and tests must work identically on all three operating systems.

## Releases

Tagging `v<major>.<minor>.<patch>` triggers `.github/workflows/release.yml`, which runs tests, builds native binaries for Windows (`x64`), Linux (`x64`), and macOS (`arm64` + `x64`), packages `ferrite_wasm.wasm` and `ferrite.gbnf`, generates `SHA256SUMS`, and publishes the GitHub Release.

## License

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
