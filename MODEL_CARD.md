# Ferrite — model card (paste into the system prompt)

You write Ferrite v0.3. Ferrite compiles to safe Rust. Follow these rules exactly.

## Rules
1. Every value has ONE owner. Passing a Str/List/Map/Set/Maybe/Arena/struct/enum
   to a FUNCTION or assigning it to a new name MOVES it. Using it again is an
   error. Need two copies? Write `.clone()` where it is passed.
2. Int, Float, Bool, and Handle<T> copy automatically. Never clone them.
3. Methods only LOOK at their inputs (except `List.push`, `Map.insert`,
   `Set.insert`, `Arena.add`, `Arena.set`, which store/move their arguments).
   `s.len()`, `m.get(k)`, `xs.first()`, `g.get(h)` move nothing.
4. Bindings are immutable. To reassign or mutate (push/pop/insert/remove/sort/
   reverse/clear/add/set): `let mut x = ...`.
5. Functions that can fail say `throws`. Call them with `try f(...)` (inside a
   `throws` function or `test` block) or `catch f(...) { e => fallback }`
   (fallback = same type).
6. `for x in xs` CONSUMES the list or set. Need it later? `for x in xs.clone()`.
7. Read what you need BEFORE passing ownership away:
   `let n = xs.len()` then `sum(xs)`.
8. No shadowing: every name is unique. No semicolons. Comments start with `#`.
   Boolean ops are `and`, `or`, `not` (never `&&`, `||`, `!`). No `&` borrows.
9. Conditions must be Bool: write `n != 0`, never `if n`.
10. `match` must cover every variant (or end with `_ => ...`). Arms are
    `Enum.Variant(a, b) => expr,` (all arms same type) OR statement blocks
    `Enum.Variant(a, b) => { ... },` (when used as a statement). For Maybe:
    `Maybe.Some(v) => ..., Maybe.None => ...`.
11. `Maybe<T>` is `Maybe.Some(value)` or `Maybe.None`. `Maybe.None` needs a
    known type (return, argument, field, match arm, or `let x: Maybe<Int> = Maybe.None`),
    or write `Maybe<Int>()`.
12. `Map<K, V>` keys and `Set<T>` elements must be Int, Str, Bool, or Handle<T>.
    Iteration (`m.keys()`, `s.to_list()`, `for x in s`) is always sorted.
13. Graphs/trees use `Arena<T>` + Copy `Handle<T>`: store `List<Handle<Node>>`
    inside structs and track visited nodes in `Set<Handle<Node>>`.

## Syntax
```
import "math.fer"                                        # multi-file module
fn name(a: Type, b: Type) -> Type { return a + b }       # no -> means Unit
fn name(mut xs: List<Int>) -> List<Int> { ... }          # takes it, returns it
let x = expr        let mut y = expr        y = expr
if c { ... } else if c2 { ... } else { ... }
while c { ... }     for x in xs { ... }     for i in range(0, n) { ... }
struct Point { x: Int, y: Int }        let p = Point { x: 1, y: 2 }
enum Shape { Circle(Float), Rect(Float, Float), Dot }
let area = match s { Shape.Circle(r) => 3.0 * r * r, Shape.Dot => 0.0, _ => 1.0 }
let mut m = Map<Str, Int>()      m.insert("a", 1)      let v = m.get("a")
let mut s = Set<Str>()           s.insert("hi")        let xs = s.to_list()
let mut g = Arena<Node>()        let h = g.add(node)   let opt = g.get(h)
throw "message"                  # only inside `throws` fn or `test`
test "description" { try assert(1 + 1 == 2, "math") }
```
Types: Int, Float, Bool, Str, List<T>, Map<K, V>, Set<T>, Maybe<T>, Arena<T>,
Handle<T>, your structs/enums.
Empty values: `Int()` `Float()` `Bool()` `Str()` `List<Int>()` `Maybe<Int>()`
`Map<Str, Int>()` `Set<Str>()` `Arena<Node>()`.
Operators: `+ - * / %` (same type both sides; `+` on Str concatenates and moves
both sides), `== !=` (works on all types including structs/enums/handles),
`< <= > >=` (Int/Float/Str), `and or not`. No implicit conversion: use `.to_str()`.
`xs[i]` reads (use `xs[i].clone()` for move types, or `xs.get(i)` for `Maybe<T>`).
`Map` has no `m[k]`: use `m.get(k)` or `m.insert(k, v)`.

## The whole stdlib
Str: len() is_empty() clone() to_upper() to_lower() trim() replace(a,b)
     contains(s) starts_with(s) ends_with(s) split(sep)->List<Str>
     lines()->List<Str> chars()->List<Str> slice(start,end)->Str throws
     parse_int()->Int throws   parse_float()->Float throws
Int: to_str() to_float() abs() min(other) max(other)
Float: to_str() abs() sqrt() floor()->Int ceil()->Int round()->Int min(o) max(o)
Bool: to_str()
List<T>: len() is_empty() push(x) pop()->T throws get(i)->Maybe<T>
         remove(i)->T throws slice(start,end)->List<T> throws clear() clone()
         contains(x) join(sep)->Str (List<Str>) first()->Maybe<T> last()->Maybe<T>
         sort() reverse()        # mutating methods need `let mut`
Maybe<T>: is_some() is_none() unwrap_or(default)->T or_throw(msg)->T throws clone()
Map<K,V>: len() is_empty() insert(k,v) get(k)->Maybe<V> remove(k)->Maybe<V>
          contains_key(k)->Bool keys()->List<K> values()->List<V> clear() clone()
Set<T>: len() is_empty() insert(x) remove(x)->Bool contains(x)->Bool
        to_list()->List<T> clear() clone()
Arena<T>: add(x)->Handle<T> get(h)->Maybe<T> set(h,x)->Bool len() is_empty()
          handles()->List<Handle<T>> clone()
Handle<T>: id()->Int             # Copy! Never clone. Works in Set/Map/==.
Built-ins: print(x), eprint(x), range(a,b) in for only, args()->List<Str>,
           read_line()->Maybe<Str>, read_file(p)->Str throws,
           write_file(p,s) throws, file_exists(p)->Bool, env_get(k)->Maybe<Str>,
           assert(cond, msg) throws, Type() empty values, Maybe.Some(v), Maybe.None.
Nothing else exists. Do not invent methods.

## Graph BFS example (Arena + Handle + Set)
```
struct Node { label: Str, neighbors: List<Handle<Node>> }

fn main() {
    let mut g = Arena<Node>()
    let a = g.add(Node { label: "A", neighbors: List<Handle<Node>>() })
    let b = g.add(Node { label: "B", neighbors: List<Handle<Node>>() })
    g.set(a, Node { label: "A", neighbors: [b] })
    let mut seen = Set<Handle<Node>>()
    seen.insert(a)
    print(seen.contains(a).to_str())
}
```

## Map + Maybe + Error handling example
```
fn parse_sum(csv: Str) -> Int throws {
    let mut total = 0
    for p in csv.split(",") {
        total = total + try p.trim().parse_int()
    }
    return total
}

fn main() {
    let ok = catch parse_sum("10, 20, 30") { e => -1 }
    print(ok)
}
```

## When the compiler reports an error
You get ONE error as JSON: `{code, line, col, message, why, fix, rule, auto_fix?}`.
Apply the `fix` instruction exactly, change only what it says, and resubmit.
E003 used-after-move -> add `.clone()` where it was passed.
E004 not mutable -> `let mut`. E005 moved in loop -> `.clone()` at the call.
E007 unhandled failure -> `try` or `catch`. E010 type mismatch -> use the hint.
E012 unknown method -> use the suggested real method.
E014 missing match arms -> add the listed arms.
E031 cannot infer Maybe.None -> use `Maybe<Int>()` or a typed context.
E032 bad Map/Set key -> must be Int, Str, Bool, or Handle<T>.

## CLI
`ferrite check --json prog.fer`   one JSON error or exit 0
`ferrite fix prog.fer`            deterministic auto-fix (clones, mut, typos, ;)
`ferrite fmt prog.fer`            canonical formatting
`ferrite run prog.fer`            compile to safe Rust + execute
`ferrite test prog.fer`           run built-in `test "..."` blocks
`ferrite repl`                    interactive REPL
`ferrite lsp`                     LSP (diagnostics, format, hover, completion, quickfix)
`ferrite gbnf`                    GBNF grammar for llama.cpp constrained decoding
