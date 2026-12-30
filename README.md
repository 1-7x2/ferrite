# Ferrite

**A programming language designed to be written correctly by small local LLMs
(4B–35B), with Rust's memory safety and speed — because it compiles to safe Rust.**

Status: **v0.2 prototype.** The full pipeline works end-to-end:
`.fer` source → Ferrite checker (types, moves, exhaustiveness, effects) → safe
Rust → `rustc -O` → native binary. 41/41 integration checks pass, including
exact-output checks of compiled programs, 18 diagnostic checks, formatter and
LSP checks, and a mocked local-model repair loop.

## Why this exists

Small models fail at Rust in predictable ways: lifetime annotations, borrow
checker fights, trait resolution, too many ways to say the same thing, and
cryptic errors that stall the compile→fix loop. Ferrite removes those failure
modes by design:

- **No lifetimes, no references.** Move-by-default + explicit `.clone()`.
  Ferrite runs its own conservative move checker *before* rustc, so the model
  never sees a borrow-checker error.
- **One obvious way per task.** No shadowing, no closures, no generics, no
  macros, no iterator/loop duality, no string interpolation. Braces, no
  semicolons, no significant whitespace.
- **Effects in signatures.** `throws` / `try` / `catch` — ignoring a possible
  failure is a compile error.
- **Errors are repair instructions.** Every diagnostic has a stable code,
  exact location, a one-line cause, a concrete `fix:` line, and a spec
  reference — in human format or `--json` for agent loops. One error per run:
  fix, recompile, repeat.
- **Small fixed stdlib (under 50 methods).** Includes `Maybe<T>` and an ordered
  `Map<K, V>` (deterministic output), plus `List` sorting/`first`/`last` and
  `Str.chars()`. Hallucinated method names get did-you-mean suggestions from
  the real API (`s.lenght()` → "did you mean: len?").
- **Tooling for agent loops.** `fmt` (canonical formatter), `lsp` (diagnostics
  + formatting over stdio), and `tools/agent_loop.py` (drives a local
  OpenAI-compatible model through the compile→fix loop).

The honest tradeoff: Ferrite programs clone more than idiomatic Rust and can't
express zero-copy borrowing APIs. In exchange there are no non-local
constraints, and every rejection comes with a mechanical fix. See `SPEC.md` §12.

## Quickstart

Requires Python 3.10+ and `rustc` (edition 2021) on PATH.

```sh
python3 ferrite.py run examples/hello.fer      # transpile + rustc -O + execute
python3 ferrite.py build examples/stats.fer    # emits examples/stats.rs
python3 ferrite.py check examples/shapes.fer   # parse + all checks, no rustc
python3 ferrite.py check --json bad.fer        # machine-readable diagnostic
python3 ferrite.py fmt examples/grades.fer     # format in place (--check, --stdout)
python3 ferrite.py lsp                         # stdio language server
python3 tests/run_tests.py                     # full integration suite
```

Optional: `pip install -e .` installs a `ferrite` console command
(`python -m ferrite_lang` works without installing).

A taste of the language:

```
fn mean(xs: List<Int>) -> Float throws {
    if xs.is_empty() {
        throw "mean of empty list"
    }
    let n = xs.len()          # read before `sum` takes ownership
    return sum(xs).to_float() / n.to_float()
}

fn main() {
    let avg = catch mean([10, 20, 30]) { e => 0.0 }
    print(avg)
}
```

Maps are ordered and `get` returns a `Maybe`:

```
fn main() {
    let mut counts = Map<Str, Int>()
    for w in "a b a".split(" ") {
        let n = counts.get(w).unwrap_or(0)
        counts.insert(w, n + 1)
    }
    for k in counts.keys() {
        let v = counts.get(k).unwrap_or(0)
        print(k + ": " + v.to_str())
    }
}
```

And the diagnostic style (this is the core feature):

```
error[E012]: `Str` has no method `lenght`
 --> errors/e_method.fer:3:13
  |
3 |     print(s.lenght())
  |             ^
  = why: available: clone, contains, ends_with, len, parse_float, parse_int, ...
  = fix: did you mean: len?
  = rule: SPEC.md §8
```

## Using it with a small local model

Paste `MODEL_CARD.md` (≈110 lines) into the system prompt, ask for Ferrite
code, then run the compile→fix loop:

```
python3 ferrite.py check --json prog.fer
```

Feed the single JSON error back to the model; the `fix` field is a concrete
instruction. Repeat until clean, then `build`/`run`. The loop is designed so a
4B model never needs to reason about anything non-local.

Or let the bundled driver do it against any OpenAI-compatible endpoint
(Ollama, llama.cpp server, LM Studio, vLLM):

```sh
python3 tools/agent_loop.py --model qwen2.5-coder:7b \
    --prompt "Read numbers from a comma-separated string and print their mean" \
    --out mean.fer
```

It injects `MODEL_CARD.md`, extracts the code block, checks with `--json`,
feeds the single diagnostic back, and runs the program once clean. Configure
with `--endpoint` (default `http://localhost:11434/v1/chat/completions`),
`--max-iters`, `--temperature`, `--no-run`.

Editors can talk to `python3 ferrite.py lsp` for live diagnostics and
format-on-save; `python3 ferrite.py fmt` gives the same canonical formatting
from the CLI.

## Repository layout

```
SPEC.md            full language spec: grammar, ownership rules, error catalog
MODEL_CARD.md      compact grammar card for small-model system prompts
ferrite.py         CLI entry point
ferrite_lang/      the transpiler + tools (stdlib-only Python):
                   lexer, parser, move/type/exhaustiveness checker, Rust codegen,
                   formatter, LSP server, CLI
tools/agent_loop.py  local-model compile->fix driver (OpenAI-compatible API)
examples/          7 runnable programs (hello, fizzbuzz, shapes, wordcount,
                   stats, wordfreq, grades)
errors/            18 programs, each triggering one documented diagnostic
tests/run_tests.py integration suite: rustc + exact output + diagnostics +
                   formatter + LSP + agent loop
tests/cases/       10 regression/feature cases (9 valid + 1 error case)
pyproject.toml     optional `pip install -e .` packaging (`ferrite` command)
.github/workflows/ CI: runs the integration suite on Ubuntu with Rust stable
```

## What's verified

- Every example transpiles, compiles with `rustc -O`, and prints byte-exact
  expected output.
- Every diagnostic fires with the right code, location, and `fix`, in both
  text and JSON modes.
- `fmt` is idempotent, and formatting every example/case keeps it valid.
- The LSP server answers `initialize`, publishes diagnostics on open/change,
  formats documents, and shuts down cleanly.
- The agent loop feeds a real `--json` diagnostic back to a mock model and
  succeeds on the second attempt.
- Generated code is safe Rust: no `unsafe`, no lifetime annotations, no
  `unwrap` on user data. If rustc ever rejects accepted Ferrite code, that is
  a transpiler bug (the test suite exists to catch exactly that).

## Limitations (v0.2)

No modules/packages, no closures or user generics, no `Set`/arena handles yet,
no REPL. `Int` arithmetic has Rust's debug overflow behavior in `run`
(release `-O` wraps), indexing panics out of bounds exactly like safe Rust.
`Map` is a `BTreeMap` (sorted keys, no hashing). `Maybe.None` needs a known
type from context (`let x = Maybe.None` is `E031`; use `Maybe<Int>()`).
Roadmap in `SPEC.md` §12: multi-file modules, `Set<T>`, arena handles for
graphs, a REPL.
