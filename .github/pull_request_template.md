### Issue

Closes #

### What changed and why

<!-- Describe what the change does, why it is needed, and any tradeoffs. -->

### Type of change

- [ ] Bug fix
- [ ] Language / stdlib feature
- [ ] Auto-fix / linter / diagnostic improvement
- [ ] Tooling (LSP, REPL, Playground, VS Code, Benchmarks)
- [ ] Documentation or CI

### How it was checked

- [ ] `cargo fmt --check` & `cargo clippy --all-targets -- -D warnings` (in `compiler/`)
- [ ] `cargo test` (in `compiler/`)
- [ ] `python tests/run_tests.py`
- [ ] `node tests/test_wasm.mjs`

### Checklist

- [ ] Emitted Rust remains 100% safe (zero `unsafe`, zero lifetime annotations)
- [ ] `compiler/` remains zero-dependency (Rust `std` only)
- [ ] Existing tests are unchanged; new tests cover the change
- [ ] `SPEC.md`, `MODEL_CARD.md`, and `grammar/ferrite.gbnf` updated if language syntax or stdlib changed
- [ ] Windows, macOS, and Linux behave the same
