# Changelog

## v0.2.0 — prototype update

### Language
- Added built-in `Maybe<T>` (`Maybe.Some(x)`, `Maybe.None`, `Maybe<T>()`),
  compiling to Rust `Option<T>`. Supports `match` with exhaustiveness checks,
  `==`/`!=`, and methods `is_some()`, `is_none()`, `unwrap_or(default)`, `clone()`.
- Added built-in ordered `Map<K, V>` compiling to `BTreeMap<K, V>` (deterministic
  key order). Keys must be `Int`, `Str` or `Bool` (`E032`). Methods: `len`,
  `is_empty`, `insert`, `get -> Maybe<V>`, `remove -> Maybe<V>`, `contains_key`,
  `keys`, `values`, `clear`, `clone`.
- Added `List.first()`, `List.last()` (return `Maybe<T>`), `List.sort()` (Int,
  Float, Str, Bool), `List.reverse()`, and `Str.chars()`.
- Contextual unification for `Maybe.None` in returns, arguments, struct fields,
  list elements, variant payloads, match arms, and `catch` fallbacks; no-context
  use reports `E031`.
- Fixed loop move checking: moves in a `while` condition now report `E005`
  instead of generating Rust that fails to compile.
- Better type-mismatch hints for wrapping/unwrapping `Maybe` and printing
  `Maybe`/`Map`; BOM-prefixed source files are accepted.

### Tooling
- `ferrite.py fmt [--check|--stdout] file.fer`: canonical, idempotent formatter
  preserving comments and line structure.
- `ferrite.py lsp`: stdio Language Server with diagnostics on open/change and
  document formatting.
- `ferrite.py --version`, `python -m ferrite_lang`.
- `tools/agent_loop.py`: drives any OpenAI-compatible local model endpoint
  through the JSON-diagnostic compile→fix loop.
- `pyproject.toml` for `pip install -e .` (`ferrite` console script).
- GitHub Actions CI workflow running the integration suite.

### Tests & docs
- New examples `wordfreq.fer` and `grades.fer`; new error demos for E031, E032,
  E005 (while condition), and Maybe exhaustiveness; new regression cases for
  maps, Maybe contexts, and list/Maybe methods.
- Formatter, LSP, and mocked agent-loop tests; suite now 41 checks.
- Updated `SPEC.md` (v0.2, tooling section, new error codes), `MODEL_CARD.md`,
  and `README.md`.

## v0.1.0 — initial prototype
- Ferrite → safe Rust transpiler with move/type/exhaustiveness/effect checking,
  one-error diagnostics (text + JSON), 5 examples, 14 diagnostic demos, and
  25 integration tests.
