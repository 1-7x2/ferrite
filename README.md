# Ferrite

**A programming language designed to be written correctly by small local LLMs
(4B–35B), with Rust's memory safety and speed — because it compiles to safe Rust.**

Status: **v0.1 prototype.** The full pipeline works end-to-end:
`.fer` source → Ferrite checker (types, moves, exhaustiveness, effects) → safe
Rust → `rustc -O` → native binary. 25/25 integration tests pass, including
exact-output checks of compiled programs and 15 diagnostic checks.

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
- **Tiny fixed stdlib (~30 methods).** Hallucinated method names get
  did-you-mean suggestions from the real API (`s.lenght()` → "did you mean:
  len?").

The honest tradeoff: Ferrite programs clone more than idiomatic Rust and can't
express zero-copy borrowing APIs. In exchange there are no non-local
constraints, and every rejection comes with a mechanical fix. See `SPEC.md` §11.

## Quickstart

Requires Python 3.10+ and `rustc` (edition 2021) on PATH.

```sh
python3 ferrite.py run examples/hello.fer      # transpile + rustc -O + execute
python3 ferrite.py build examples/stats.fer    # emits examples/stats.rs
python3 ferrite.py check examples/shapes.fer   # parse + all checks, no rustc
python3 ferrite.py check --json bad.fer        # machine-readable diagnostic
python3 tests/run_tests.py                     # full integration suite
```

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

Paste `MODEL_CARD.md` (≈70 lines) into the system prompt, ask for Ferrite
code, then run the compile→fix loop:

```
python3 ferrite.py check --json prog.fer
```

Feed the single JSON error back to the model; the `fix` field is a concrete
instruction. Repeat until clean, then `build`/`run`. The loop is designed so a
4B model never needs to reason about anything non-local.

## Repository layout

```
SPEC.md            full language spec: grammar, ownership rules, error catalog
MODEL_CARD.md      compact grammar card for small-model system prompts
ferrite.py         CLI entry point
ferrite_lang/      the transpiler: lexer, parser, move/type/exhaustiveness
                   checker, Rust codegen (stdlib-only Python, ~1460 lines)
examples/          5 runnable programs (hello, fizzbuzz, shapes, wordcount, stats)
errors/            14 programs, each triggering one documented diagnostic
tests/run_tests.py integration suite: rustc + exact output + diagnostic codes
tests/cases/       6 regression cases (match-arm moves, mut params, throws main…)
```

## What's verified

- Every example transpiles, compiles with `rustc -O`, and prints byte-exact
  expected output.
- Every diagnostic fires with the right code, location, and `fix`, in both
  text and JSON modes.
- Generated code is safe Rust: no `unsafe`, no lifetime annotations, no
  `unwrap` on user data. If rustc ever rejects accepted Ferrite code, that is
  a transpiler bug (the test suite exists to catch exactly that).

## Limitations (v0)

No modules/packages, no Map/Maybe yet, no closures or user generics, no
formatter/LSP, `Int` arithmetic has Rust's debug overflow behavior in `run`
(release `-O` wraps), indexing panics out of bounds exactly like safe Rust.
Roadmap in `SPEC.md` §11: `Map`, `Maybe`, arena handles for graphs, an LSP that
streams JSON diagnostics into agent loops.
