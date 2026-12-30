# Ferrite Language Specification — v0.5 (prototype)

Ferrite is a programming language designed to be written **correctly on the first
try by small local language models (4B–35B parameters)**, while inheriting Rust's
memory safety and speed by compiling to safe Rust.

Ferrite is not a general-purpose Rust replacement. It is a deliberately small
surface language: every feature that small models statistically fail at
(lifetimes, trait resolution, closures, macro DSLs, async, borrow-checker
graphs) is either removed or replaced by a simpler rule that keeps the safety
guarantee.

---

## 1. Design principles

| # | Principle | Consequence |
|---|-----------|-------------|
| P1 | **One obvious way** to do each thing | No iterator/loop duality, no string interpolation *and* concat, no shadowing, no operator overloading |
| P2 | **Local reasoning only** | Full signatures on functions, effects (`throws`) visible, no global inference the model must simulate |
| P3 | **Explicit delimiters** | Braces, not indentation (small models miscount whitespace). No semicolons (one less token to forget) |
| P4 | **Ownership without lifetimes** | Move-by-default, explicit `.clone()`, `Arena<T>` + Copy `Handle<T>` for graphs, no `&` references. The compiler checks moves *before* rustc, with teaching errors and deterministic auto-fixes |
| P5 | **Errors are repair instructions** | Every diagnostic has: stable code, exact location, one-line cause, a concrete `fix:` line, a spec rule reference, and (when mechanically safe) a structured `auto_fix` edit. One error at a time — fix, recompile, repeat |
| P6 | **Tiny fixed stdlib** | Compact, uniform surface (~60 methods + 10 built-ins). Unknown names get did-you-mean suggestions from the real API, so hallucinated methods are corrected mechanically |

## 2. Lexical rules

- Comments: `#` to end of line. One comment style (`//` triggers `E001` with an
  auto-fix to `#`).
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`, convention `snake_case`. Names starting
  with `__` are reserved for the compiler (`E002`).
- Keywords: `fn let mut return if else while for in break continue struct enum
  match throws throw try catch and or not true false import test spawn`.
- Literals: integers `42`, floats `3.14` (decimal point required), strings
  `"text"` with escapes `\" \\ \n \r \t`, booleans `true false`.
- No significant whitespace. Statements end at newline or block boundary;
  semicolons do not exist (stray `;`, `&&`, `||`, `!` trigger `E001` with
  automatic fixes).

## 3. Types

| Ferrite | Rust | Semantics |
|---------|------|-----------|
| `Int` | `i64` | copy |
| `Float` | `f64` | copy |
| `Bool` | `bool` | copy |
| `Handle<T>` | `__FerriteHandle<T>` | **copy**, typed index into `Arena<T>` |
| `Str` | `String` | **move**, owned UTF-8 |
| `List<T>` | `Vec<T>` | **move** |
| `Maybe<T>` | `Option<T>` | **move**; `Maybe.Some(x)` / `Maybe.None` |
| `Map<K, V>` | `BTreeMap<K, V>` | **move**; keys `Int`, `Str`, `Bool`, or `Handle<T>`; sorted key order |
| `Set<T>` | `BTreeSet<T>` | **move**; elements `Int`, `Str`, `Bool`, or `Handle<T>`; sorted order |
| `Arena<T>` | `__FerriteArena<T>` | **move**; safe handle-indexed arena for graphs/trees |
| `Channel<T>` | `__FerriteChannel<T>` | **move**; thread-safe multi-producer/multi-consumer message queue (`Clone` shares handle) |
| `Task` | `__FerriteTask` | **move**; OS thread handle returned by `spawn { ... }` (`join()`, `is_done()`) |
| `Json` | `__FerriteJson` | **move**; built-in RFC 8259 JSON enum (`Null`, `Bool`, `Num`, `Str`, `Arr`, `Obj`) |
| `TcpListener` | `__FerriteTcpListener` | **move**; safe TCP server listener (`Clone` shares handle across threads) |
| `TcpStream` | `__FerriteTcpStream` | **move**; buffered TCP connection (`read_line`, `read_all`, `write_str`, `close`) |
| `HttpRes` | `__FerriteHttpRes` | **move**; HTTP/1.1 response (`status`, `body`, `header`, `json`) |
| user `struct` | struct + `Clone, PartialEq` | **move** |
| user `enum` | enum + `Clone, PartialEq` | **move** |
| (no return type) | `()` | unit |

- **Copy types** (`Int`, `Float`, `Bool`, `Handle<T>`) copy automatically on
  assignment and passing. Never call `.clone()` on them (`E012`, auto-fixable).
- Empty/zero values: `Int()`, `Float()`, `Bool()`, `Str()`, `List<T>()`,
  `Maybe<T>()`, `Map<K, V>()`, `Set<T>()`, `Arena<T>()`, `Channel<T>()`.
  `List<T>([...])` and `Set<T>([...])` also accept an initial `List<T>`.
  One rule: *calling a built-in type name with no arguments gives its empty
  value.* (`[]` is valid when elements exist or when `let xs: List<T> = []`
  provides an annotation.)
- `Map` and `Set` are ordered (`BTreeMap` / `BTreeSet`), never hashed: `keys()`,
  `values()`, `to_list()`, and `for x in set` are always deterministic and
  sorted. Map keys and Set elements are restricted to `Int`, `Str`, `Bool`, or
  `Handle<T>` (`E032`).
- `Maybe.None` carries no value, so its element type comes from context
  (`let x = Maybe.None` is `E031`; write `Maybe<Int>()`, annotate `let x: Maybe<Int> = Maybe.None`,
  or use it as a return value, argument, struct field, list element, or match arm
  of a known type).
- Optional type annotations are permitted on `let` bindings (`let x: Int = 5`,
  `let mut xs: List<Int> = []`, `let m: Maybe<Int> = Maybe.None`).
- No user generics, no type aliases, no references (`&`), no `Result` type
  (errors use `throws`, §6; optional values use `Maybe<T>`).

## 4. Items

A program is a list of top-level items: `import`, `fn`, `struct`, `enum`, `test`.
Order does not matter. A zero-argument `fn main()` is required for executable
programs (not required for imported library modules or `ferrite test` runs).

```
import "math.fer"

fn add(a: Int, b: Int) -> Int {
    return a + b
}

struct Point { x: Int, y: Int }

enum Shape {
    Circle(Float),
    Rect(Float, Float),
    Dot,
}

test "add works" {
    try assert(add(2, 3) == 5, "2 + 3 should be 5")
}

fn main() {
    let p = Point { x: 1, y: 2 }
    print(add(p.x, p.y))
}
```

- Function parameters are fully typed; return type after `->` (omitted = unit).
- `mut` parameter: `fn fill(mut xs: List<Int>) -> List<Int>` — takes ownership,
  may mutate locally. **There are no reference parameters.** To update a
  collection or arena in a function: take it, return it. One pattern, always.
- No nested functions, no closures, no methods on user types (use free
  functions), no shadowing of any visible name.
- Struct literals name every field exactly once: `Point { x: 1, y: 2 }`.
- Enum variants are always **qualified**: `Shape.Circle(2.0)`, `Shape.Dot`.
- `test "description" { ... }` blocks are type- and move-checked on every build,
  implicitly allow `try` (`throws` context), and are executed by `ferrite test`.

## 5. Ownership (checked by Ferrite, not by rustc)

1. Every value has exactly one owner (a `let` binding or a parameter).
2. Copy types (`Int`, `Float`, `Bool`, `Handle<T>`) copy silently. Move types
   **move** when they are: assigned to a new binding, passed to a **function**,
   returned, thrown, stored in a collection (`push`, `Map.insert`, `Set.insert`,
   `Arena.add`, `Arena.set`), stored in a struct/enum, iterated by `for`, or
   matched.
3. Using a moved value is compile error `E003`. The fix is always the same:
   `.clone()` at the site that took ownership (`ferrite fix` can insert this
   mechanically).
4. **Methods look, functions take.** Method receivers and method arguments are
   read-only borrows — methods never consume anything, *except* `List.push`,
   `Map.insert`, `Set.insert`, `Arena.add`, and `Arena.set`, which store (move)
   their arguments. Methods that return stored move-typed values (`Map.get`,
   `Arena.get`, `List.get`, `List.first`, `List.last`, `Maybe.unwrap_or`,
   `Maybe.or_throw`) return a clone, so the receiver stays usable.
   Operators `== != < <= > >=` and built-ins `print`/`eprint` only look;
   `+` on `Str` consumes both operands.
5. Bindings are immutable by default. `let mut` (or a `mut` parameter) is
   required for assignment, field/index writes, and mutating methods (`E004`,
   auto-fixable).
6. Reading a move-typed **field** in an owning context moves the whole struct.
   Reading it in a looking context borrows it.
7. You cannot move an element out of a list by index (`let s = xs[0]` where
   elements are move-typed) — use `xs[0].clone()`, `xs.get(0)`, or `.pop()`
   (`E027`, auto-fixable).
8. A move inside a loop (its condition or its body) of a variable declared
   outside the loop is an error (`E005`, auto-fixable): it would be gone on the
   next iteration.
9. Moves in `if`/`match` branches are merged conservatively: moved in *any*
   branch ⇒ moved after.

These rules are strictly more conservative than Rust's borrow checker, so any
program Ferrite accepts compiles as **safe Rust with no lifetime annotations
and zero `unsafe`**.

## 6. Effects: `throws`, `try`, `catch`, `throw`

Errors are `Str` values. One error channel, no error type taxonomy.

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
  either `try` it (only legal inside a `throws` function or `test` block) or
  `catch` it. Ignoring failure is a compile error (`E007`).
- `catch <call> { e => <expr> }` is an expression: on success its value is the
  call's value; on error `e` (a `Str`) is bound and the fallback expression is
  the value. Fallback type must equal success type.
- `throw <Str expr>` exits the function with an error; only inside `throws` or
  `test`.
- `main` may be `throws`; an uncaught error then exits with a message.

## 7. Statements and expressions

Statements: `let`, `let mut`, assignment (`x = e`, `x[i] = e`, `p.f = e`),
`if / else if / else`, `while`, `for x in <list | set | range(a, b)>`, `break`,
`continue`, `return`, `throw`, and expression statements (calls, methods, `try`,
`catch`, `match`).

- `for` **consumes** the `List<T>` or `Set<T>` (rule 5.2). Need it afterwards?
  `for x in xs.clone()`.
- `range(a, b)` is only legal as a `for` iterable; `a..b`, end-exclusive.
- Conditions must be `Bool`. No truthiness. `and`, `or`, `not` (short-circuit).
- `match` is an expression (when arms are `Enum.Variant(a, b) => expr`) OR a
  statement (when arms are statement blocks `Enum.Variant(a, b) => { ... }`).
  Must be exhaustive (or end with `_ => ...`). All arms must have the same type
  (`Unit` for block arms). Payload bindings are immutable. `Maybe<T>` is matched
  with `Maybe.Some(v)` and `Maybe.None`. Matching consumes the subject.
- Operators, low to high precedence: `or` · `and` · comparisons
  (non-associative — no `a < b < c`) · `+ -` · `* / %` · unary `not -` ·
  postfix `.field .method() [i] ()`.
- `==` and `!=` work on all concrete types (primitives, `Str`, `List`, `Maybe`,
  `Map`, `Set`, `Arena`, `Handle`, user `struct`, and user `enum`).
- `+` works on `Int+Int`, `Float+Float`, `Str+Str` (concat). No implicit
  conversions anywhere; use `.to_str()`, `.to_float()`.
- `print(x)` and `eprint(x)` print one line to stdout/stderr; accept `Int`,
  `Float`, `Bool`, `Str` only.

## 8. Standard library (complete v0.3 surface)

**Str**: `len() -> Int`, `is_empty() -> Bool`, `clone() -> Str`, `to_upper()`,
`to_lower()`, `trim()`, `replace(old: Str, new: Str)` → `Str`;
`contains(s: Str)`, `starts_with(s: Str)`, `ends_with(s: Str)` → `Bool`;
`split(sep: Str) -> List<Str>`, `lines() -> List<Str>`, `chars() -> List<Str>`;
`slice(start: Int, end: Int) -> Str throws` *(UTF-8 char-indexed, never panics)*;
`parse_int() -> Int throws`, `parse_float() -> Float throws`.

**Int**: `to_str() -> Str`, `to_float() -> Float`, `abs() -> Int`,
`min(other: Int) -> Int`, `max(other: Int) -> Int`.

**Float**: `to_str() -> Str`, `abs() -> Float`, `sqrt() -> Float`,
`floor() -> Int`, `ceil() -> Int`, `round() -> Int`,
`min(other: Float) -> Float`, `max(other: Float) -> Float`.

**Bool**: `to_str() -> Str`.

**List<T>**: `len() -> Int`, `is_empty() -> Bool`, `push(x: T)` *(mut, moves x)*,
`pop() -> T throws` *(mut)*, `get(idx: Int) -> Maybe<T>` *(bounds-safe clone)*,
`remove(idx: Int) -> T throws` *(mut)*, `slice(start: Int, end: Int) -> List<T> throws`,
`clear()` *(mut)*, `clone() -> List<T>`, `contains(x: T) -> Bool`,
`join(sep: Str) -> Str` *(List<Str> only)*, `first() -> Maybe<T>`,
`last() -> Maybe<T>`, `sort()` *(mut; Int, Float, Str, Bool)*, `reverse()` *(mut)*.
Indexing `xs[i]` reads (panics out of bounds like safe Rust); `xs[i] = v` writes *(mut)*.

**Maybe<T>**: `is_some() -> Bool`, `is_none() -> Bool`,
`unwrap_or(default: T) -> T`, `or_throw(msg: Str) -> T throws`, `clone() -> Maybe<T>`.

**Map<K, V>**: `len() -> Int`, `is_empty() -> Bool`, `insert(k: K, v: V)` *(mut, moves both)*,
`get(k: K) -> Maybe<V>`, `remove(k: K) -> Maybe<V>` *(mut)*, `contains_key(k: K) -> Bool`,
`keys() -> List<K>`, `values() -> List<V>` *(both sorted by key)*, `clear()` *(mut)*,
`clone() -> Map<K, V>`. `K` must be `Int`, `Str`, `Bool`, or `Handle<T>`.

**Set<T>**: `len() -> Int`, `is_empty() -> Bool`, `insert(x: T)` *(mut, moves x)*,
`remove(x: T) -> Bool` *(mut)*, `contains(x: T) -> Bool`, `to_list() -> List<T>`
*(sorted order)*, `clear()` *(mut)*, `clone() -> Set<T>`.
`T` must be `Int`, `Str`, `Bool`, or `Handle<T>`.

**Arena<T>**: `add(x: T) -> Handle<T>` *(mut, moves x)*, `get(h: Handle<T>) -> Maybe<T>`,
`set(h: Handle<T>, x: T) -> Bool` *(mut, moves x)*, `len() -> Int`,
`is_empty() -> Bool`, `handles() -> List<Handle<T>>`, `clone() -> Arena<T>`.

**Handle<T>**: `id() -> Int`. Copy type! Supports `==`, `!=`, and `Set`/`Map` keys.

**Json**: built-in enum with variants `Json.Null`, `Json.Bool(Bool)`, `Json.Num(Float)`,
`Json.Str(Str)`, `Json.Arr(List<Json>)`, `Json.Obj(Map<Str, Json>)` (exhaustive `match`
supported!). Methods: `is_null() -> Bool`, `as_bool() -> Maybe<Bool>`,
`as_num() -> Maybe<Float>`, `as_int() -> Maybe<Int>`, `as_str() -> Maybe<Str>`,
`as_arr() -> Maybe<List<Json>>`, `as_obj() -> Maybe<Map<Str, Json>>`,
`get(key: Str) -> Maybe<Json>`, `at(idx: Int) -> Maybe<Json>`,
`to_str() -> Str`, `clone() -> Json`.

**Channel<T>**: `send(x: T)` *(moves x; no `mut` required)*, `recv() -> T throws`,
`try_recv() -> Maybe<T>`, `close()`, `is_closed() -> Bool`, `len() -> Int`,
`clone() -> Channel<T>` *(clones share the same underlying channel)*.

**Task**: returned by `spawn { ... }`. Methods: `join()`, `is_done() -> Bool`,
`clone() -> Task`.

**TcpListener**: created by `tcp_listen(addr)`. Methods: `local_addr() -> Str`,
`accept() -> TcpStream throws`, `clone() -> TcpListener`.

**TcpStream**: created by `tcp_connect(addr)` or `listener.accept()`. Methods:
`peer_addr() -> Str`, `write_str(data: Str) throws`,
`read_line() -> Maybe<Str> throws`, `read_all() -> Str throws`, `close()`,
`clone() -> TcpStream`.

**HttpRes**: returned by `http_get(url)` / `http_post(url, body)`. Methods:
`status() -> Int`, `body() -> Str`, `header(name: Str) -> Maybe<Str>`
*(case-insensitive)*, `json() -> Json throws`, `clone() -> HttpRes`.

**Built-ins**:
- `print(x)`, `eprint(x)`
- `range(a, b)` *(for-loop only)*
- `args() -> List<Str>` *(CLI arguments after binary name)*
- `read_line() -> Maybe<Str>` *(one line from stdin, `Maybe.None` on EOF)*
- `read_file(path: Str) -> Str throws`
- `write_file(path: Str, content: Str) throws`
- `file_exists(path: Str) -> Bool`
- `env_get(name: Str) -> Maybe<Str>`
- `assert(cond: Bool, msg: Str) throws`
- `json_parse(src: Str) -> Json throws`
- `json_stringify(val: Json) -> Str` *(deterministic sorted object keys)*
- `tcp_listen(addr: Str) -> TcpListener throws`
- `tcp_connect(addr: Str) -> TcpStream throws`
- `http_get(url: Str) -> HttpRes throws` *(HTTP/1.1 plain `http://`, handles chunked responses)*
- `http_post(url: Str, body: Str) -> HttpRes throws` *(auto `application/json` when body starts with `{`/`[`)*
- `now_ms() -> Int`, `sleep_ms(ms: Int)`
- Type constructors: `Int() Float() Bool() Str() List<T>() Maybe<T>() Map<K, V>() Set<T>() Arena<T>() Channel<T>()`
- Variants: `Maybe.Some(value)`, `Maybe.None`, `Json.Null`, `Json.Bool(b)`, `Json.Num(f)`, `Json.Str(s)`, `Json.Arr(xs)`, `Json.Obj(m)`

## 9. Diagnostics & Deterministic Auto-Fix

Human format:

```
error[E003]: `s` was moved and is used again
 --> demo.fer:7:11
  |
7 |     print(s)
  |           ^
  = why: every value has one owner; line 5 gave ownership away
  = fix: clone at the site that takes ownership (line 5): `s.clone()`
  = rule: SPEC.md §5 ownership
```

Machine format (`--json`), including optional structured `auto_fix`:

```json
{"code": "E003", "file": "demo.fer", "line": 7, "col": 11,
 "message": "`s` was moved and is used again",
 "why": "every value has one owner; line 5 gave ownership away",
 "fix": "clone at the site that takes ownership (line 5): `s.clone()`",
 "rule": "§5 ownership",
 "auto_fix": {"kind": "insert_clone", "description": "Insert `.clone()` on line 5",
              "line": 5, "col": 14, "end_line": 5, "end_col": 14, "replacement": ".clone()"}}
```

Error catalog:

| Code | Meaning | Auto-fixable? |
|------|---------|---------------|
| E001 | syntax error (`;`, `//`, `&&`, `||`, `!`, `&`, unexpected token) | `;`, `//`, `&&`, `||`, `!` |
| E002 | reserved name (`__` prefix) | — |
| E003 | use after move | Yes (`.clone()` at move site) |
| E004 | mutation of a non-`mut` binding | Yes (`mut ` at declaration) |
| E005 | outer value moved inside a loop | Yes (`.clone()` at move site) |
| E006 | duplicate definition / shadowing | — |
| E007 | calling a `throws` function without `try` or `catch` | — |
| E008 | `try` outside a `throws` function | — |
| E009 | `throw` outside a `throws` function | — |
| E010 | type mismatch (with conversion hint) | — |
| E011 | unknown name (did-you-mean from real names in scope) | — |
| E012 | unknown method or `.clone()` on Copy type | Copy `.clone()` & unambiguous typo |
| E013 | wrong number of arguments (shows signature) | — |
| E014 | non-exhaustive match (lists missing arms ready to paste) | — |
| E015 | function can finish without returning a value | — |
| E016 | condition is not `Bool` | — |
| E019 | missing or invalid `main` | — |
| E020 | struct literal field mismatch | — |
| E022 | unknown type name | — |
| E023 | unused value as a statement | — |
| E024 | empty `[]` with no inferable element type | — |
| E025 | `match` on a non-enum / non-Maybe value | — |
| E026 | `range` outside a `for` header | — |
| E027 | move out of a list index | Yes (`.clone()` after index) |
| E028 | duplicate / unreachable match arm | — |
| E029 | `break`/`continue` outside a loop | — |
| E030 | `try`/`catch` on a call that cannot fail | Yes (remove redundant `try`) |
| E031 | cannot infer element type of `Maybe.None` | — |
| E032 | invalid `Map` key or `Set` element type | — |
| E033 | imported `.fer` file not found | — |
| E034 | circular module import cycle | — |
| E035 | imported library file defines `fn main()` | — |
| E036 | `return` or `throw` directly inside a `spawn` block | — |

## 10. Compilation model & Architecture

The Ferrite v0.3 compiler (`compiler/`) is written in **zero-dependency Rust**
and compiles to two targets from the same source:
1. Native binary (`ferrite` / `ferrite.exe`) — sub-millisecond `check`, `fmt`,
   `fix`, `build`, `run`, `test`, `lsp`, `repl`, `gbnf`.
2. WebAssembly (`ferrite_core.wasm`) — powers the zero-server browser playground
   (`playground/index.html`).

`ferrite build prog.fer` emits safe Rust (edition 2021, no `unsafe`, no lifetime
annotations, `#[derive(Clone, PartialEq)]` on user types). Runtime helpers
(`__FerriteArena`, `__FerriteHandle`, UTF-8 char-safe `slice`, etc.) are emitted
only when used, keeping generated Rust clean and readable.

## 11. Modules (`import "path.fer"`)

- `import "rel/path.fer"` loads another `.fer` file relative to the importing
  file's directory and brings its `struct`, `enum`, and `fn` items into scope.
- Diamond imports are deduplicated by canonical path.
- Missing files report `E033`; circular imports report `E034`.
- Imported files must not define `fn main()` (`E035`), though they may contain
  `test "..." { ... }` blocks and be tested standalone with `ferrite test`.
- Multi-file programs still compile to a single safe Rust file and single
  `rustc -O` invocation.

## 12. Concurrency (`Channel<T>`, `spawn`, `Task`) & Projects (`ferrite.toml`)

- **Structured OS concurrency without async/lifetimes**: `let t = spawn { ... }`
  launches a real OS thread (`std::thread::spawn(move || ...)`) returning a
  `Task` handle. Every non-Copy outer variable used inside `spawn` is moved into
  the thread (checked by Ferrite before `rustc` via `E003`/`E005`); clone a
  `Channel<T>` (`let tx = ch.clone()`) before `spawn` to share a message queue.
  `return` and `throw` directly inside `spawn` are rejected with `E036`.
- **Project manifests (`ferrite.toml`)**: `ferrite init [dir]` scaffolds
  `ferrite.toml`, `src/main.fer`, and `src/lib.fer`. Running `ferrite run`,
  `ferrite build`, or `ferrite check` without a file argument resolves `entry`
  from `ferrite.toml`; running `ferrite test` with no args or a directory
  recursively discovers and runs every `.fer` file containing `test` blocks.

## 13. Tooling & Ecosystem

- `ferrite init [dir]` — scaffold a project with `ferrite.toml` and `src/`.
- `ferrite check [--json] [file.fer]` — parse + all checks, no rustc.
- `ferrite fix [--check|--stdout|--json] file.fer` — deterministic auto-fixer.
- `ferrite lint [--json] [file.fer]` — static linter catching concurrency deadlocks (`W001`), detached `spawn` (`W002`), redundant last-use `.clone()` (`W003`), and exit-less `while true` loops (`W004`). Also surfaced as yellow warnings in LSP and Playground.
- `ferrite build [file.fer] [-o out.rs]` — emit safe Rust source.
- `ferrite run [file.fer] [-- args...]` — transpile, `rustc -O`, execute.
- `ferrite test [file.fer | dir]` — compile & run `test "..."` blocks (single file or workspace discovery).
- `ferrite fmt [--check|--stdout] file.fer` — canonical, idempotent formatter.
- `ferrite lsp` — native stdio Language Server (diagnostics, formatting, hover
  types, dot-completion, and Quick Fix code actions).
- `ferrite repl` — stateful interactive REPL.
- `ferrite gbnf [-o grammar/ferrite.gbnf]` — GBNF grammar for llama.cpp/Ollama
  constrained decoding.
- `playground/` — zero-server HTML/CSS/JS interactive playground powered by
  `ferrite_wasm.wasm`.
- `editors/vscode/` — TypeScript VS Code extension with TextMate grammar,
  snippets, and LSP integration.
- `tools/agent_loop.py` — local-model compile→autofix→fix driver.
- `tools/benchmark.mjs` — Node.js Ferrite-vs-Rust benchmark harness for local
  4B–35B models.

## 14. Non-goals and roadmap

Still deliberately excluded (each is a documented small-model failure mode):
references and lifetimes, closures, user generics, traits, async/await, macros,
operator overloading, string interpolation, shadowing.

Done in v0.5: zero-crate networking (`TcpListener`, `TcpStream`, `HttpRes`,
`http_get`, `http_post`, `tcp_listen`, `tcp_connect`) + `now_ms`/`sleep_ms`,
static concurrency/clone linter (`ferrite lint` + LSP/WASM warnings `W001`–`W004`),
cross-platform GitHub Release workflow (Linux/Windows/macOS + WASM + GBNF), and
live 4B/7B HTTP+JSON+TCP benchmarks where Ferrite reached **7/8 (87.5%) vs raw
Rust 5/8 (62.5%)** on `qwen2.5-coder:7b` and `PASS@1` on `gemma4:e4b` (4B).

Next roadmap ideas: binary bytes (`Bytes` / `read_bytes` / `write_bytes`),
SQLite/KV persistence or regex built-ins, optional TLS/HTTPS backend, and
GBNF-constrained vs unconstrained ablation benchmarks across 4B–26B models.
