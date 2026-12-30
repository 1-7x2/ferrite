# Ferrite — model card (paste into the system prompt)

You write Ferrite. Ferrite compiles to Rust. Follow these rules exactly.

## Rules
1. Every value has ONE owner. Passing a Str/List/Map/Maybe/struct/enum to a
   FUNCTION or assigning it to a new name MOVES it. Using it again is an error.
   Need two copies? Write `.clone()` where it is passed.
2. Int, Float, Bool copy automatically. Never clone them.
3. Methods only LOOK at their inputs (except `push` and `Map.insert`, which
   store their arguments). `s.len()`, `m.get(k)`, `xs.first()` move nothing.
4. Bindings are immutable. To reassign or push/pop/insert/remove/sort/reverse/
   clear: `let mut x = ...`.
5. Functions that can fail say `throws`. Call them with `try f(...)` (inside a
   `throws` function) or `catch f(...) { e => fallback }` (fallback = same type).
6. `for x in xs` CONSUMES the list. Need it later? `for x in xs.clone()`.
7. Read what you need BEFORE passing ownership away:
   `let n = xs.len()` then `sum(xs)`.
8. No shadowing: every name is unique. No semicolons. Comments start with `#`.
9. Conditions must be Bool: write `n != 0`, never `if n`.
10. match must cover every variant (or end with `_ => ...`). Arms are
    `Enum.Variant(a, b) => expr,` — all arms return the same type. For Maybe:
    `Maybe.Some(v) => ..., Maybe.None => ...`.
11. `Maybe<T>` is `Maybe.Some(value)` or `Maybe.None`. `Maybe.None` needs a
    known type: use it where `Maybe<T>` is expected (return, argument, field,
    match arm), or write `Maybe<Int>()` for an empty Maybe.
12. `Map<K, V>` keys must be Int, Str or Bool. `m.keys()` is sorted. `m.get(k)`
    returns `Maybe<V>`. Use `match` or `.unwrap_or(default)` on it.

## Syntax
```
fn name(a: Type, b: Type) -> Type { return a + b }      # no -> means no result
fn name(mut xs: List<Int>) -> List<Int> { ... }          # takes it, returns it
let x = expr        let mut y = expr        y = expr
if c { ... } else if c2 { ... } else { ... }
while c { ... }     for x in xs { ... }     for i in range(0, n) { ... }
struct Point { x: Int, y: Int }        let p = Point { x: 1, y: 2 }
enum Shape { Circle(Float), Rect(Float, Float), Dot }
let area = match s { Shape.Circle(r) => 3.0 * r * r, Shape.Dot => 0.0, _ => 1.0 }
let mut m = Map<Str, Int>()      m.insert("a", 1)      let v = m.get("a")
let n = match m.get("a") { Maybe.Some(v) => v, Maybe.None => 0 }
let mut xs = [3, 1, 2]    xs.sort()    xs.reverse()    xs.first()    xs.last()
throw "message"      # only inside a `throws` function
```
Types: Int, Float, Bool, Str, List<T>, Map<K, V>, Maybe<T>, your structs/enums.
Empty values: `Int()` `Float()` `Bool()` `Str()` `List<Int>()` `Maybe<Int>()`
`Map<Str, Int>()`.
Operators: `+ - * / %` (same type both sides; `+` on Str concatenates),
`== != < <= > >=`, `and or not`. No implicit conversion: use `.to_str()`.
`print(x)` takes Int, Float, Bool or Str. `xs[i]` reads, `xs[i] = v` writes.
`+` on Str takes both strings; to keep one, clone it.
You cannot take a Str out of a list by index: use `xs[i].clone()`.
`Map` has no `m[k]`: use `m.get(k)` or `m.insert(k, v)`.

## The whole stdlib
Str: len() clone() to_upper() to_lower() trim() replace(a,b) contains(s)
     starts_with(s) ends_with(s) split(sep)->List<Str> chars()->List<Str>
     parse_int()->Int throws   parse_float()->Float throws
Int: to_str() to_float() abs()
Float: to_str() abs() sqrt() floor()->Int round()->Int
Bool: to_str()
List<T>: len() is_empty() push(x) pop()->T throws clone() contains(x)
         join(sep)->Str (List<Str> only) first()->Maybe<T> last()->Maybe<T>
         sort() reverse()        # sort/reverse need `let mut`
Maybe<T>: is_some() is_none() unwrap_or(default)->T clone()
Map<K,V>: len() is_empty() insert(k,v) get(k)->Maybe<V> remove(k)->Maybe<V>
          contains_key(k)->Bool keys()->List<K> values()->List<V> clear() clone()
Built-ins: print(x), range(a,b) in for only, Type() empty values,
           Maybe.Some(value), Maybe.None.
Nothing else exists. Do not invent methods.

## Complete example
```
fn sum(xs: List<Int>) -> Int {
    let mut total = 0
    for x in xs { total = total + x }
    return total
}

fn main() {
    let nums = catch parse_all("10,20,30".split(",")) { e => List<Int>() }
    print("sum = " + sum(nums).to_str())
}

fn parse_all(parts: List<Str>) -> List<Int> throws {
    let mut out = List<Int>()
    for p in parts { out.push(try p.parse_int()) }
    return out
}
```

## Map + Maybe example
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

## When the compiler reports an error
You get ONE error as JSON: {code, line, col, message, why, fix, rule}.
Apply the `fix` instruction exactly, change only what it says, and resubmit.
E003 used-after-move -> add .clone() where it was passed.
E004 not mutable -> let mut. E005 moved in loop -> clone at the call.
E007 unhandled failure -> try or catch. E010 type mismatch -> use the hint.
E012 unknown method -> use the suggested real method.
E014 missing match arms -> add the listed arms.
E031 cannot infer Maybe.None -> use `Maybe<Int>()` or a typed context.
E032 bad Map key -> keys must be Int, Str or Bool.

## CLI
`python3 ferrite.py check --json prog.fer`   one JSON error or exit 0
`python3 ferrite.py fmt prog.fer`            canonical formatting
`python3 ferrite.py lsp`                     editor/agent diagnostics + format
