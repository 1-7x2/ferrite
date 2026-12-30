# Ferrite Language Specification — v0.2 (prototype)

Ferrite is a programming language designed to be written **correctly on the first
try by small local language models (4B–35B parameters)**, while inheriting Rust's
memory safety and speed by compiling to safe Rust.

Ferrite is not a general-purpose Rust replacement. It is a deliberately small
surface language: every feature that small models statistically fail at
(lifetimes, trait resolution, closures, macro DSLs, async) is either removed or
replaced by a simpler rule that keeps the safety guarantee.

---

## 1. Design principles

| # | Principle | Consequence |
|---|-----------|-------------|
| P1 | **One obvious way** to do each thing | No iterator/loop duality, no string interpolation *and* concat, no shadowing, no operator overloading |
| P2 | **Local reasoning only** | Full signatures on functions, effects (`throws`) visible, no global inference the model must simulate |
| P3 | **Explicit delimiters** | Braces, not indentation (small models miscount whitespace). No semicolons (one less token to forget) |
| P4 | **Ownership without lifetimes** | Move-by-default, explicit `.clone()`, no references in v0. The compiler checks moves *before* rustc, with teaching errors |
| P5 | **Errors are repair instructions** | Every diagnostic has: stable code, exact location, one-line cause, a concrete `fix:` line, and a spec rule reference. One error at a time — fix, recompile, repeat |
| P6 | **Tiny fixed stdlib** | ~30 methods total, uniform names. Unknown names get did-you-mean suggestions from the real API, so hallucinated methods are corrected mechanically |

## 2. Lexical rules

- Comments: `#` to end of line. One comment style.
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`, convention `snake_case`. Names starting
  with `__` are reserved for the compiler.
- Keywords: `fn let mut return if else while for in break continue struct enum
  match throws throw try catch and or not true false`.
- Literals: integers `42`, floats `3.14` (decimal point required), strings
  `"text"` with escapes `\" \\ \n \r \t`, booleans `true false`.
- No significant whitespace. Statements end at newline or block boundary;
  semicolons do not exist.

## 3. Types

| Ferrite | Rust | Semantics |
|---------|------|-----------|
| `Int` | `i64` | copy |
| `Float` | `f64` | copy |
| `Bool` | `bool` | copy |
| `Str` | `String` | **move**, owned UTF-8 |
| `List<T>` | `Vec<T>` | **move** |
| `Maybe<T>` | `Option<T>` | **move**; `Maybe.Some(x)` / `Maybe.None` |
| `Map<K, V>` | `BTreeMap<K, V>` | **move**; keys `Int`, `Str` or `Bool`; sorted key order |
| user `struct` | struct + `Clone` | **move** |
| user `enum` | enum + `Clone` | **move** |
| (no return type) | `()` | unit |

- **Copy types** (`Int`, `Float`, `Bool`) are duplicated automatically on
  assignment and passing. All other types are **move types** (§5).
- Empty/zero values: `Int()`, `Float()`, `Bool()`, `Str()`, `List<T>()`,
  `Maybe<T>()` (same as `Maybe.None` with an explicit type), `Map<K, V>()`.
  One rule: *calling a built-in type name with no arguments gives its empty
  value.* (`[]` is only valid when element type is inferable from elements.)
- `Map` is ordered, not hashed: `keys()` and `values()` are always sorted by
  key, so program output is deterministic. Map keys are restricted to `Int`,
  `Str`, `Bool` (`E032`).
- `Maybe.None` carries no value, so its element type comes from context
  (`let x = Maybe.None` is `E031`; write `Maybe<Int>()` or use it as a return
  value, argument, struct field, list element, or match arm of a known type).
- No user generics, no type aliases, no references, no `Result` type
  (errors use `throws`, §6; optional values use `Maybe<T>`).

## 4. Items

A program is a list of top-level items: `fn`, `struct`, `enum`. Order does not
matter. A zero-argument `fn main()` is required.

```
fn add(a: Int, b: Int) -> Int {
    return a + b
}

struct Point { x: Int, y: Int }

enum Shape {
    Circle(Float),
    Rect(Float, Float),
    Dot,
}

fn main() {
    let p = Point { x: 1, y: 2 }
    print(add(p.x, p.y))
}
```

- Function parameters are fully typed; return type after `->` (omitted = unit).
- `mut` parameter: `fn fill(mut xs: List<Int>) -> List<Int>` — takes ownership,
  may mutate locally. **There are no reference parameters in v0.** To update a
  collection in a function: take it, return it. One pattern, always.
- No nested functions, no closures, no methods on user types (use free
  functions), no shadowing of any visible name, no recursion limits beyond the
  stack.
- Struct literals name every field exactly once: `Point { x: 1, y: 2 }`.
- Enum variants are always **qualified**: `Shape.Circle(2.0)`, `Shape.Dot`.
  No bare variant names, no ambiguity.

## 5. Ownership (checked by Ferrite, not by rustc)

1. Every value has exactly one owner (a `let` binding or a parameter).
2. Copy types copy silently. Move types **move** when they are:
   assigned to a new binding, passed to a **function**, returned, thrown,
   pushed into a list, stored in a struct/enum, iterated by `for`, or matched.
3. Using a moved value is compile error `E003`. The fix is always the same:
   `.clone()` at the site that took ownership.
4. **Methods look, functions take.** Method receivers and method arguments are
   read-only borrows — methods never consume anything, *except* `push`, which
   stores (moves) its argument, and `Map.insert`, which stores (moves) both key
   and value. Methods that return a stored move-typed value (`Map.get`,
   `List.first`, `List.last`, `Maybe.unwrap_or`) return a clone, so the
   receiver stays usable. Operators `== != < <= > >=` also only look;
   `+` on `Str` consumes both operands (it builds a new string).
5. Bindings are immutable by default. `let mut` (or a `mut` parameter) is
   required for assignment, field/index writes, `push`, `pop`.
6. Reading a move-typed **field** in an owning context (let/arg/return/push)
   moves the whole struct. Reading it in a looking context (method receiver,
   comparison, `print`) borrows it.
7. You cannot move an element out of a list by index (`let s = xs[0]` where
   elements are move-typed) — use `xs[0].clone()` or `.pop()` (`E027`).
8. A move inside a loop (its condition or its body) of a variable declared
   outside the loop is an error (`E005`): it would be gone on the next
   iteration. Clone it.
9. Moves in `if`/`match` branches are merged conservatively: moved in *any*
   branch ⇒ moved after.

These rules are strictly more conservative than Rust's borrow checker, so any
program Ferrite accepts compiles as **safe Rust with no lifetime annotations
and no `unsafe`**.

## 6. Effects: `throws`, `try`, `catch`, `throw`

Errors are `Str` values. One error channel, no error type taxonomy in v0.

```
fn parse_age(s: Str) -> Int throws {
    let n = try s.parse_int()      # propagate to caller
    if n < 0 {
        throw "age must be >= 0"   # raise an error
    }
    return n
}

fn main() {
    let age = catch parse_age("42") { e => 0 }   # handle: fallback value
    print(age)
}
```

- A function that can fail declares `throws` in its signature. Callers **must**
  either `try` it (only legal inside a `throws` function) or `catch` it.
  Ignoring failure is a compile error (`E007`).
- `catch <call> { e => <expr> }` is an expression: on success its value is the
  call's value; on error `e` (a `Str`) is bound and the fallback expression is
  the value. Fallback type must equal success type.
- `throw <Str expr>` exits the function with an error; only inside `throws`.
- `main` may be `throws`; an uncaught error then exits with a message.

## 7. Statements and expressions

Statements: `let`, `let mut`, assignment (`x = e`, `x[i] = e`, `p.f = e`),
`if / else if / else`, `while`, `for x in <list or range(a,b)>`, `break`,
`continue`, `return`, `throw`, and expression statements (calls and `match`).

- `for` **consumes** the list (rule 5.2). Need it afterwards? `for x in xs.clone()`.
- `range(a, b)` is only legal as a `for` iterable; `a..b`, end-exclusive.
- Conditions must be `Bool`. No truthiness. `and`, `or`, `not` (short-circuit).
- `match` is an **expression**; arms are `Enum.Variant(a, b) => expr`, comma
  separated; must be exhaustive (or end with `_ => expr`). All arms must have
  the same type. Payload bindings are immutable. `Maybe<T>` is matched like an
  enum with two variants: `Maybe.Some(v) => expr` and `Maybe.None => expr`.
  Matching consumes the subject, like every other owning context.
- Operators, low to high precedence: `or` · `and` · comparisons
  (non-associative — no `a < b < c`) · `+ -` · `* / %` · unary `not -` ·
  postfix `.field .method() [i] ()`.
- `+` works on `Int+Int`, `Float+Float`, `Str+Str` (concat). No implicit
  conversions anywhere; use `.to_str()`, `.to_float()`.
- `print(x)` prints one line; accepts `Int`, `Float`, `Bool`, `Str` only.
- Struct literals in `if`/`while`/`for`/`match` headers need parentheses
  (same rule as Rust: `if (Point { x: 1, y: 2 }) == ...` — but note structs
  are not comparable; this matters mainly for `match (make_point()) { ... }`
  style headers, which are calls and need no parentheses).

## 8. Standard library (complete v0.2 surface)

**Str**: `len() -> Int`, `clone() -> Str`, `to_upper()`, `to_lower()`, `trim()`,
`replace(old: Str, new: Str)` → `Str`; `contains(s: Str)`, `starts_with(s: Str)`,
`ends_with(s: Str)` → `Bool`; `split(sep: Str) -> List<Str>`,
`chars() -> List<Str>`; `parse_int() -> Int throws`,
`parse_float() -> Float throws`.

**Int**: `to_str() -> Str`, `to_float() -> Float`, `abs() -> Int`.
**Float**: `to_str() -> Str`, `abs()`, `sqrt() -> Float`, `floor() -> Int`,
`round() -> Int`.
**Bool**: `to_str() -> Str`.

**List<T>**: `len() -> Int`, `is_empty() -> Bool`, `push(x: T)` *(mut, moves x)*,
`pop() -> T throws` *(mut)*, `clone() -> List<T>`, `contains(x: T) -> Bool`,
`join(sep: Str) -> Str` *(List<Str> only)*, `first() -> Maybe<T>`,
`last() -> Maybe<T>`, `sort()` *(mut; Int, Float, Str, Bool elements)*,
`reverse()` *(mut)*. Indexing `xs[i]` reads (panics out of bounds, exactly like
safe Rust); `xs[i] = v` writes *(mut)*.

**Maybe<T>**: `is_some() -> Bool`, `is_none() -> Bool`,
`unwrap_or(default: T) -> T` *(returns a clone of the value or default)*,
`clone() -> Maybe<T>`. Construct with `Maybe.Some(value)` or `Maybe.None`
(or `Maybe<T>()` for an empty `Maybe<T>`). Pattern-match with
`Maybe.Some(v)` / `Maybe.None`.

**Map<K, V>**: `len() -> Int`, `is_empty() -> Bool`, `insert(k: K, v: V)`
*(mut, moves both)*, `get(k: K) -> Maybe<V>` *(returns a clone)*,
`remove(k: K) -> Maybe<V>` *(mut)*, `contains_key(k: K) -> Bool`,
`keys() -> List<K>`, `values() -> List<V>` *(both sorted by key)*,
`clear()` *(mut)*, `clone() -> Map<K, V>`. There is no `m[k]` syntax: use
`get`, `insert`, `remove`. `K` must be `Int`, `Str` or `Bool`.

**Built-ins**: `print(x)`, `range(a, b)` (for-loop only), type constructors
`Int() Float() Bool() Str() List<T>() Maybe<T>() Map<K, V>()`,
and the variants `Maybe.Some(value)` / `Maybe.None`.

That is the entire API. Anything else is a compile error with a suggestion.

## 9. Diagnostics (the core feature)

Format — human:

```
error[E003]: `s` was moved and is used again
 --> demo.fer:7:11
  |
7 |     print(s)
  |           ^ used here; it was moved on line 5
  |
  = why: every value has one owner; line 5 gave ownership away
  = fix: clone at the site that takes ownership (line 5): `s.clone()`
  = rule: SPEC.md §5 ownership
```

Format — machine (`--json`), one JSON object per error, designed to be pasted
back into a small model's context:

```json
{"code": "E003", "file": "demo.fer", "line": 7, "col": 11,
 "message": "`s` was moved and is used again",
 "why": "every value has one owner; line 5 gave ownership away",
 "fix": "clone at the site that takes ownership (line 5): `s.clone()`",
 "rule": "SPEC.md §5"}
```

Error catalog:

| Code | Meaning |
|------|---------|
| E001 | syntax error (expected vs found, with location) |
| E002 | reserved name (`__` prefix) |
| E003 | use after move |
| E004 | mutation of a non-`mut` binding |
| E005 | outer value moved inside a loop body |
| E006 | duplicate definition / shadowing |
| E007 | calling a `throws` function without `try` or `catch` |
| E008 | `try` outside a `throws` function |
| E009 | `throw` outside a `throws` function |
| E010 | type mismatch (with concrete conversion hint) |
| E011 | unknown name (did-you-mean from real names in scope) |
| E012 | unknown method (did-you-mean from that type's real methods) |
| E013 | wrong number of arguments (shows the signature) |
| E014 | non-exhaustive match (lists the missing arms, ready to paste) |
| E015 | function can finish without returning a value |
| E016 | condition is not `Bool` |
| E019 | missing or invalid `main` |
| E020 | struct literal field mismatch (missing/unknown field) |
| E022 | unknown type name |
| E023 | unused value as a statement |
| E024 | empty `[]` with no inferable element type |
| E025 | `match` on a non-enum value |
| E026 | `range` outside a `for` header |
| E027 | move out of a list index |
| E028 | duplicate / unreachable match arm |
| E029 | `break`/`continue` outside a loop |
| E030 | `try`/`catch` on a call that cannot fail |
| E031 | cannot infer the element type of `Maybe.None` (no context) |
| E032 | invalid `Map` key type (must be `Int`, `Str` or `Bool`) |

Ferrite reports **one error per run**: the first, most actionable one. This is
deliberate — small models repair best in a tight single-error loop.

## 10. Compilation model

`ferrite.py build prog.fer` → `prog.rs` (safe Rust, edition 2021, no `unsafe`,
no lifetime annotations, `#[derive(Clone)]` on user types). `ferrite.py run`
additionally invokes `rustc -O`. All §5–§7 checks run *inside Ferrite*, so the
model never sees a rustc borrow-checker error. If rustc ever fails on accepted
Ferrite code, that is a transpiler bug.

Mapping highlights: `throws fn` → `Result<T, String>`; `try` → `?`;
`catch f() { e => x }` → `match f() { Ok(v) => v, Err(e) => x }`;
`throw s` → `return Err(s)`; `and/or/not` → `&&/||/!`; `Maybe<T>` →
`Option<T>`; `Map<K, V>` → `std::collections::BTreeMap<K, V>`;
`Maybe.Some(x)` / `Maybe.None` → `Some(x)` / `None`; `Maybe<T>()` →
`None::<T>`.

## 11. Tooling

- `ferrite.py check [--json] file.fer` — parse + all checks, no rustc; emits
  the single §9 diagnostic in human or JSON form.
- `ferrite.py build file.fer [-o out.rs]` — write generated safe Rust.
- `ferrite.py run file.fer` — transpile, `rustc -O`, execute.
- `ferrite.py fmt [--check|--stdout] file.fer` — canonical formatter:
  4-space indentation, normalized token spacing, preserved comments and line
  structure, collapsed blank lines. Deterministic and idempotent.
- `ferrite.py lsp` — stdio Language Server (JSON-RPC): full-document sync,
  publishes the single §9 diagnostic on open/change, and implements
  `textDocument/formatting` using the same formatter.
- `tools/agent_loop.py` — drives an OpenAI-compatible local model (Ollama,
  llama.cpp, LM Studio, vLLM) through the compile→fix loop: the model gets
  `MODEL_CARD.md`, its output is checked with `--json`, and the single JSON
  diagnostic is fed back until clean or `--max-iters` is reached.

## 12. Non-goals and roadmap

Not in v0.2 (each is a documented small-model failure mode): references and
lifetimes, closures, user generics, traits, async, macros, operator
overloading, modules/packages, string interpolation, shadowing.

Done in v0.2: `Map<K,V>` + `Maybe<T>` (with `BTreeMap` deterministic key
order), formatter (`fmt`), LSP diagnostics + formatting, agent-loop driver,
loop-condition move checking (`E005`).

Roadmap: multi-file modules/packages, handle/ID-based graphs (`Handle<T>` =
Int index into an arena list) to replace reference graphs, `Set<T>`, a REPL.
Read-only iteration stays one obvious pattern: `for x in xs.clone()` (there is
no separate `.view()` method, by P1).

**Honest tradeoff:** Ferrite programs clone more than idiomatic hand-written
Rust and cannot express zero-copy borrowing APIs. In exchange, the language
has no non-local constraints, and every rejection comes with a mechanical fix.
For code written by 4B–35B models, that trade is the whole point.
