# Ferrite — model card (paste into the system prompt)

You write Ferrite v0.5. Ferrite compiles to safe Rust. Follow these rules exactly.

## Rules
1. Every value has ONE owner. Passing a Str/List/Map/Set/Maybe/Arena/Json/Channel/Task/TcpListener/TcpStream/HttpRes/struct/enum
   to a FUNCTION or assigning it to a new name MOVES it. Need two copies? Write `.clone()`.
2. Int, Float, Bool, and Handle<T> copy automatically. Never clone them.
3. Methods only LOOK at their inputs (except `List.push`, `Map.insert`, `Set.insert`,
   `Arena.add`, `Arena.set`, `Channel.send`, which store/move their arguments).
4. Bindings are immutable. To reassign or mutate: `let mut x = ...`.
   (`Channel`, `Task`, `TcpListener`, `TcpStream` do not need `mut`.)
5. Functions that can fail say `throws`. Call them with `try f(...)` (inside a
   `throws` function or `test` block) or `catch f(...) { e => fallback }` (same type).
6. `for x in xs` CONSUMES the list or set. Need it later? `for x in xs.clone()`.
7. Read what you need BEFORE passing ownership away: `let n = xs.len()` then `sum(xs)`.
8. No shadowing. No semicolons. Comments start with `#`. Boolean ops: `and`, `or`, `not`. No `&` borrows.
9. Conditions must be Bool (`if n != 0`). `if` is a statement, not an expression.
10. `match` must cover every variant (or end with `_ => ...`). Arms are `Enum.Variant(a, b) => expr,`
    OR statement blocks `{ ... }`. Use `_` to ignore a payload binding.
11. `Maybe<T>` is `Maybe.Some(value)` or `Maybe.None` (or `Maybe<Int>()`).
12. `Map<K, V>` keys and `Set<T>` elements must be Int, Str, Bool, or Handle<T> (always sorted).
13. Graphs use `Arena<T>` + Copy `Handle<T>` + `Set<Handle<T>>`.
14. Concurrency uses `Channel<T>` + `let t = spawn { ... }` + `t.join()`. Clone channels/listeners
    before `spawn`. Never `return`/`throw` out of `spawn` (put `throws` logic in a helper fn and `catch` it inside `spawn`).

## Syntax
```
import "math.fer"
fn name(a: Type, b: Type) -> Type { return a + b }       # no -> means Unit
fn name(mut xs: List<Int>) -> List<Int> { ... }
let x = expr        let mut y = expr        y = expr
if c { ... } else if c2 { ... } else { ... }
while c { ... }     for x in xs { ... }     for i in range(0, n) { ... }
struct Point { x: Int, y: Int }        let p = Point { x: 1, y: 2 }
enum Shape { Circle(Float), Rect(Float, Float), Dot }
let area = match s { Shape.Circle(r) => 3.0 * r * r, Shape.Dot => 0.0, _ => 1.0 }
let mut m = Map<Str, Int>()      let mut s = Set<Str>(["a", "b"])
let mut g = Arena<Node>()        let h = g.add(node)     let opt = g.get(h)
let ch = Channel<Int>()          let tx = ch.clone()     let t = spawn { tx.send(42) }
let doc = try json_parse("{\"a\":1}")    let txt = json_stringify(doc)
let ln = try tcp_listen("127.0.0.1:0")   let resp = try http_get("http://" + ln.local_addr() + "/")
throw "message"
test "description" { try assert(1 + 1 == 2, "math") }
```
Types: Int, Float, Bool, Str, List<T>, Map<K, V>, Set<T>, Maybe<T>, Arena<T>,
Handle<T>, Channel<T>, Task, Json, TcpListener, TcpStream, HttpRes, your structs/enums.
Empty values: `Int()` `Float()` `Bool()` `Str()` `List<Int>()` `Maybe<Int>()`
`Map<Str, Int>()` `Set<Str>()` `Arena<Node>()` `Channel<Int>()`.
Operators: `+ - * / %`, `== !=`, `< <= > >=`, `and or not`. No implicit conversions.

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
         sort() reverse()
Maybe<T>: is_some() is_none() unwrap_or(default)->T or_throw(msg)->T throws clone()
Map<K,V>: len() is_empty() insert(k,v) get(k)->Maybe<V> remove(k)->Maybe<V>
          contains_key(k)->Bool keys()->List<K> values()->List<V> clear() clone()
Set<T>: len() is_empty() insert(x) remove(x)->Bool contains(x)->Bool
        to_list()->List<T> clear() clone()
Arena<T>: add(x)->Handle<T> get(h)->Maybe<T> set(h,x)->Bool len() is_empty()
          handles()->List<Handle<T>> clone()
Handle<T>: id()->Int
Json: variants Json.Null, Json.Bool(Bool), Json.Num(Float), Json.Str(Str),
      Json.Arr(List<Json>), Json.Obj(Map<Str, Json>).
      Methods: is_null() as_bool()->Maybe<Bool> as_num()->Maybe<Float>
      as_int()->Maybe<Int> as_str()->Maybe<Str> as_arr()->Maybe<List<Json>>
      as_obj()->Maybe<Map<Str, Json>> get(key)->Maybe<Json> at(i)->Maybe<Json>
      to_str()->Str clone()
Channel<T>: send(x) recv()->T throws try_recv()->Maybe<T> close() is_closed()
            len()->Int clone()
Task: join() is_done()->Bool clone()
TcpListener: local_addr()->Str accept()->TcpStream throws clone()
TcpStream: peer_addr()->Str write_str(s) throws read_line()->Maybe<Str> throws
           read_all()->Str throws close() clone()
HttpRes: status()->Int body()->Str header(name)->Maybe<Str> json()->Json throws clone()
Built-ins: print(x), eprint(x), range(a,b) in for only, args()->List<Str>,
           read_line()->Maybe<Str>, read_file(p)->Str throws,
           write_file(p,s) throws, file_exists(p)->Bool, env_get(k)->Maybe<Str>,
           assert(cond, msg) throws, json_parse(s)->Json throws, json_stringify(v)->Str,
           tcp_listen(addr)->TcpListener throws, tcp_connect(addr)->TcpStream throws,
           http_get(url)->HttpRes throws, http_post(url, body)->HttpRes throws,
           now_ms()->Int, sleep_ms(ms), Type() empty values, Maybe.Some(v), Maybe.None.
Nothing else exists. Do not invent methods.

## HTTP + JSON loopback example
```
fn serve_once(listener: TcpListener) -> Bool throws {
    let conn = try listener.accept()
    while true {
        match try conn.read_line() {
            Maybe.Some(h) => { if h.is_empty() { break } },
            Maybe.None => { break },
        }
    }
    let body = "{\"status\":\"ok\",\"value\":123}"
    let resp = "HTTP/1.1 200 OK\r\nContent-Length: " + body.len().to_str() + "\r\n\r\n" + body
    try conn.write_str(resp)
    conn.close()
    return true
}

fn main() throws {
    let listener = try tcp_listen("127.0.0.1:0")
    let addr = listener.local_addr()
    let srv = spawn { let ok = catch serve_once(listener) { e => false } }
    let resp = try http_get("http://" + addr + "/")
    let data = try resp.json()
    srv.join()
    print(data.get("status").unwrap_or(Json.Null).as_str().unwrap_or("?"))
}
```

## CLI
`ferrite init [dir]` / `ferrite check --json [file]` / `ferrite fix file`
`ferrite lint [--json] [file]` / `ferrite fmt file` / `ferrite run [file]`
`ferrite test [file|dir]` / `ferrite repl` / `ferrite lsp` / `ferrite gbnf`
