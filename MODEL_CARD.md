# Ferrite — model card (paste into the system prompt)

You write Ferrite. Ferrite compiles to Rust. Follow these rules exactly.

## Rules
1. Every value has ONE owner. Passing a Str/List/struct/enum to a FUNCTION or
   assigning it to a new name MOVES it. Using it again is an error.
   Need two copies? Write `.clone()` where it is passed.
2. Int, Float, Bool copy automatically. Never clone them.
3. Methods only LOOK at their inputs (except `push`, which stores its value).
   `s.len()`, `s.contains(t)`, `xs.contains(x)` do not move anything.
4. Bindings are immutable. To reassign or push/pop: `let mut x = ...`.
5. Functions that can fail say `throws`. Call them with `try f(...)` (inside a
   `throws` function) or `catch f(...) { e => fallback }` (fallback = same type).
6. `for x in xs` CONSUMES the list. Need it later? `for x in xs.clone()`.
7. Read what you need BEFORE passing ownership away:
   `let n = xs.len()` then `sum(xs)`.
8. No shadowing: every name is unique. No semicolons. Comments start with `#`.
9. Conditions must be Bool: write `n != 0`, never `if n`.
10. match must cover every variant (or end with `_ => ...`). Arms are
    `Enum.Variant(a, b) => expr,` — all arms return the same type.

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
throw "message"      # only inside a `throws` function
```
Types: Int, Float, Bool, Str, List<T>, your structs/enums.
Empty values: `Int()` `Float()` `Bool()` `Str()` `List<Int>()`.
Operators: `+ - * / %` (same type both sides; `+` on Str concatenates),
`== != < <= > >=`, `and or not`. No implicit conversion: use `.to_str()`.
`print(x)` takes Int, Float, Bool or Str. `xs[i]` reads, `xs[i] = v` writes.
`+` on Str takes both strings; to keep one, clone it.
You cannot take a Str out of a list by index: use `xs[i].clone()`.

## The whole stdlib
Str: len() clone() to_upper() to_lower() trim() replace(a,b) contains(s)
     starts_with(s) ends_with(s) split(sep)->List<Str>
     parse_int()->Int throws   parse_float()->Float throws
Int: to_str() to_float() abs()
Float: to_str() abs() sqrt() floor()->Int round()->Int
Bool: to_str()
List<T>: len() is_empty() push(x) pop()->T throws clone() contains(x)
         join(sep)->Str  (only List<Str>)
Built-ins: print(x), range(a,b) in for only, Type() empty values.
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

## When the compiler reports an error
You get ONE error as JSON: {code, line, col, message, why, fix, rule}.
Apply the `fix` instruction exactly, change only what it says, and resubmit.
E003 used-after-move → add .clone() where it was passed.
E004 not mutable → let mut. E007 unhandled failure → try or catch.
E012 unknown method → use the suggested real method.
E014 missing match arms → add the listed arms.
