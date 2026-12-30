from .diagnostics import FerriteError, suggest
from .types import (INT, FLOAT, BOOL, STR, UNIT, LIST, MAYBE, MAP, USER, UNKNOWN,
                    BUILTIN_CTORS, Binding, tstr, rtype, is_copy,
                    comparable, rust_str, has_unknown)


class CallMixin:
    def ex_call(self, e):
        callee = e.callee
        if callee.kind == "ident":
            name = callee.name
            if name == "print":
                if len(e.args) != 1:
                    raise FerriteError("E013", "print takes exactly 1 argument", e.line, e.col,
                                       fix="print(one value)", rule="§8")
                t, c = self.expr(e.args[0])
                if t not in (INT, FLOAT, BOOL, STR):
                    if t == LIST(STR):
                        fix = "join it into one Str: `xs.join(\", \")`"
                    elif t[0] == "Maybe":
                        fix = "unwrap it first: `match x { Maybe.Some(v) => print(v), Maybe.None => print(\"none\") }` or use `x.unwrap_or(default)`"
                    elif t[0] == "Map":
                        fix = "print entries in a loop: `for k in m.keys() { print(k) }` and `m.get(k)`"
                    else:
                        fix = "print elements one by one with a for loop"
                    raise FerriteError("E010", f"print cannot show {tstr(t)}", e.line, e.col,
                                       why="print accepts Int, Float, Bool, Str",
                                       fix=fix, rule="§8")
                return UNIT, f'println!("{{}}", ({c}))'
            if name == "range":
                raise FerriteError("E026", "`range` is only allowed in a for header", e.line, e.col,
                                   fix="write `for i in range(a, b) { ... }`", rule="§7")
            if name in BUILTIN_CTORS:
                if e.args:
                    raise FerriteError("E013", f"`{name}()` takes no arguments", e.line, e.col,
                                       fix=f"`{name}()` gives the empty/zero {name}", rule="§3")
                return BUILTIN_CTORS[name]
            if name == "List":
                raise FerriteError("E010", "List needs an element type", e.line, e.col,
                                   fix="write `List<Int>()` (or the element type you need)", rule="§3")
            it = self.items.get(name)
            if it is None:
                cands = [k for k, v in self.items.items() if v.kind == "fn"] + ["print", "range"]
                raise FerriteError("E011", f"unknown function `{name}`", e.line, e.col,
                                   fix=(suggest(name, cands) or "define it with `fn` first").strip(),
                                   rule="§4")
            if it.kind == "struct":
                raise FerriteError("E010", f"`{name}` is a struct, not a function", e.line, e.col,
                                   fix=f"build it with a literal: `{name} {{ field: value, ... }}`", rule="§4")
            if it.kind == "enum":
                raise FerriteError("E010", f"`{name}` is an enum type", e.line, e.col,
                                   fix=f"build a variant: `{name}.{it.variants[0][0]}(...)`", rule="§4")
            sig = f"fn {name}(" + ", ".join(f"{p}: {tstr(t)}" for p, t, _, _, _ in it.params) + f") -> {tstr(it.ret)}" + (" throws" if it.throws else "")
            if len(e.args) != len(it.params):
                raise FerriteError("E013", f"`{name}` takes {len(it.params)} argument(s), got {len(e.args)}",
                                   e.line, e.col, why=sig, fix=f"match the signature: {sig}", rule="§4")
            codes = []
            for arg, (pname, pty, _, _, _) in zip(e.args, it.params):
                t, c = self.expr(arg)
                t = self.expect_type(t, pty, arg, f"parameter `{pname}` of {name}")
                self.consume(arg, t)
                codes.append(c)
            if it.throws and not self.allow_throws:
                fix = (f"propagate: `try {name}(...)`" if self.cur_throws else
                       f"handle it: `catch {name}(...) {{ e => <fallback> }}`, or add `throws` to this function and use `try`")
                raise FerriteError("E007", f"`{name}` can fail but the error is not handled",
                                   e.line, e.col,
                                   why=f"`{name}` is declared `throws`; ignoring failure is not allowed",
                                   fix=fix, rule="§6")
            return it.ret, f"{name}({', '.join(codes)})"
        if callee.kind == "field" and callee.base.kind == "ident":
            ename, vname = callee.base.name, callee.name
            it = self.items.get(ename)
            if it is not None and it.kind == "enum":
                return self.variant_value(it, vname, e.args, e)
        raise FerriteError("E010", "this is not callable", e.line, e.col,
                           fix="call functions `f(...)` or build enum variants `Enum.Variant(...)`",
                           rule="§4")

    def variant_value(self, it, vname, arg_nodes, e):
        vdef = dict(it.variants)
        if vname not in vdef:
            raise FerriteError("E011", f"`{it.name}` has no variant `{vname}`", e.line, e.col,
                               fix=(suggest(vname, vdef) or f"variants: {', '.join(vdef)}").strip(),
                               rule="§4")
        payloads = vdef[vname]
        if len(arg_nodes) != len(payloads):
            raise FerriteError("E013", f"`{it.name}.{vname}` takes {len(payloads)} value(s), got {len(arg_nodes)}",
                               e.line, e.col,
                               fix=f"{it.name}.{vname}({', '.join(tstr(t) for t in payloads)})", rule="§4")
        codes = []
        for arg, pty in zip(arg_nodes, payloads):
            t, c = self.expr(arg)
            t = self.expect_type(t, pty, arg, f"payload of {it.name}.{vname}")
            self.consume(arg, t)
            codes.append(c)
        code = f"{it.name}::{vname}" + (f"({', '.join(codes)})" if codes else "")
        return USER(it.name), code

    def ex_field(self, e):
        if e.base.kind == "ident":
            if e.base.name == "Maybe":
                if e.name == "None":
                    return MAYBE(UNKNOWN), "None"
                if e.name == "Some":
                    raise FerriteError("E013", "`Maybe.Some` needs 1 value", e.line, e.col,
                                       fix="write `Maybe.Some(value)`", rule="§3")
                raise FerriteError("E011", f"`Maybe` has no variant `{e.name}`", e.line, e.col,
                                   fix=(suggest(e.name, ["Some", "None"]) or "use `Maybe.Some(value)` or `Maybe.None`").strip(),
                                   rule="§3")
            it = self.items.get(e.base.name)
            if it is not None and it.kind == "enum":
                return self.variant_value(it, e.name, [], e)
        ty, code = self.expr(e.base)
        self.concrete(ty, e.base)
        if ty[0] != "User" or ty[1] not in self.items or self.items[ty[1]].kind != "struct":
            if ty[0] == "Maybe":
                fix = "use `match` or methods: `.is_some()`, `.is_none()`, `.unwrap_or(default)`"
            elif ty[0] == "Map":
                fix = "use `.get(key)` (returns Maybe<V>) or `.keys()`"
            elif ty[0] == "List":
                fix = "use `xs[i]` or methods like `.first()`, `.last()`, `.len()`"
            else:
                fix = "field access `.name` works on structs only"
            raise FerriteError("E010", f"{tstr(ty)} has no fields", e.line, e.col,
                               fix=fix, rule="§4")
        fields = dict(self.items[ty[1]].fields)
        if e.name not in fields:
            raise FerriteError("E011", f"`{ty[1]}` has no field `{e.name}`", e.line, e.col,
                               fix=(suggest(e.name, fields) or f"fields: {', '.join(fields)}").strip(),
                               rule="§4")
        return fields[e.name], f"({code}).{e.name}"

    def ex_index(self, e):
        ty, code = self.expr(e.base)
        self.concrete(ty, e.base)
        if ty[0] != "List":
            fix = ("use `m.get(key)` which returns Maybe<V>" if ty[0] == "Map"
                   else "indexing `xs[i]` works on List<T> only")
            raise FerriteError("E010", f"cannot index {tstr(ty)}", e.line, e.col,
                               fix=fix, rule="§8")
        it, ic = self.expr(e.index)
        if it != INT:
            raise self.type_err(it, INT, e.index, "list index must be Int")
        return ty[1], f"({code})[({ic}) as usize]"

    def ex_bin(self, e):
        lt, lc = self.expr(e.l)
        rt, rc = self.expr(e.r)
        op = e.op
        if op in ("and", "or"):
            if lt != BOOL or rt != BOOL:
                raise FerriteError("E016", f"`{op}` needs Bool on both sides", e.line, e.col,
                                   fix="compare explicitly, e.g. `n > 0 and n < 10`", rule="§7")
            return BOOL, f"(({lc}) {'&&' if op == 'and' else '||'} ({rc}))"
        if lt != rt:
            if lt[0] == "Maybe" and rt[0] == "Maybe" and (lt[1] == UNKNOWN or rt[1] == UNKNOWN):
                common = rt if lt[1] == UNKNOWN else lt
                lt = rt = common
            else:
                hint = ""
                if op == "+" and STR in (lt, rt) and (lt in (INT, FLOAT, BOOL) or rt in (INT, FLOAT, BOOL)):
                    hint = " — convert the non-Str side with `.to_str()`"
                raise FerriteError("E010", f"`{op}` got {tstr(lt)} and {tstr(rt)}", e.line, e.col,
                                   why="operands must have the same type; no implicit conversions",
                                   fix=f"make both sides the same type{hint}", rule="§3")
        if op in ("==", "!="):
            if has_unknown(lt):
                self.concrete(lt, e)
            if not comparable(lt):
                if lt[0] == "Map":
                    fix = "compare lengths or entries instead: `m1.len() == m2.len()`, `m1.get(k) == m2.get(k)`"
                elif lt[0] == "User":
                    fix = "compare fields instead, e.g. `p.x == q.x`"
                else:
                    fix = "compare fields or elements one at a time"
                raise FerriteError("E010", f"{tstr(lt)} cannot be compared", e.line, e.col,
                                   fix=fix, rule="§7")
            return BOOL, f"(({lc}) {op} ({rc}))"
        if op in ("<", "<=", ">", ">="):
            if lt not in (INT, FLOAT, STR):
                raise FerriteError("E010", f"{tstr(lt)} cannot be ordered", e.line, e.col,
                                   fix="only Int, Float and Str support < <= > >=", rule="§7")
            return BOOL, f"(({lc}) {op} ({rc}))"
        if op == "+":
            if lt == STR:
                self.consume(e.l, lt)
                self.consume(e.r, rt)
                return STR, f"(({lc}) + &({rc}))"
            if lt in (INT, FLOAT):
                return lt, f"(({lc}) + ({rc}))"
            raise FerriteError("E010", f"`+` does not work on {tstr(lt)}", e.line, e.col,
                               fix="+ works on Int, Float and Str (concatenation)", rule="§7")
        if op in ("-", "*", "/"):
            if lt not in (INT, FLOAT):
                raise FerriteError("E010", f"`{op}` does not work on {tstr(lt)}", e.line, e.col,
                                   fix=f"`{op}` works on Int and Float only", rule="§7")
            return lt, f"(({lc}) {op} ({rc}))"
        if op == "%":
            if lt != INT:
                raise FerriteError("E010", f"`%` does not work on {tstr(lt)}", e.line, e.col,
                                   fix="% (remainder) works on Int only", rule="§7")
            return INT, f"(({lc}) % ({rc}))"
        raise FerriteError("E001", f"unknown operator {op}", e.line, e.col)

    def ex_un(self, e):
        t, c = self.expr(e.e)
        if e.op == "not":
            if t != BOOL:
                raise self.type_err(t, BOOL, e, "`not` needs a Bool")
            return BOOL, f"(!({c}))"
        if t not in (INT, FLOAT):
            raise self.type_err(t, INT, e, "unary `-` needs Int or Float")
        return t, f"(-({c}))"

    def ex_try(self, e):
        if not self.cur_throws:
            raise FerriteError("E008", "`try` outside a `throws` function", e.line, e.col,
                               why="propagating an error makes this function fallible too",
                               fix="add `throws` to this function's signature, or handle it: `catch f(...) { e => <fallback> }`",
                               rule="§6")
        prev = self.allow_throws
        self.allow_throws = True
        t, c = self.expr(e.e)
        self.allow_throws = prev
        if not self.call_throws(e.e):
            raise FerriteError("E030", "`try` on a call that cannot fail", e.line, e.col,
                               fix="remove `try` — this call never throws", rule="§6")
        return t, f"(({c})?)"

    def ex_catch(self, e):
        prev = self.allow_throws
        self.allow_throws = True
        t, c = self.expr(e.e)
        self.allow_throws = prev
        if not self.call_throws(e.e):
            raise FerriteError("E030", "`catch` on a call that cannot fail", e.line, e.col,
                               fix="remove `catch` — this call never throws", rule="§6")
        self.push_scope()
        self.define(e.errname, Binding(STR, False, e.err_line), e.err_line, e.err_col)
        ft, fc = self.expr(e.fallback)
        ft = self.expect_type(ft, t, e.fallback, "the catch fallback must match the success type")
        self.consume(e.fallback, ft)
        self.pop_scope()
        return t, f"match ({c}) {{ Ok(__ferrite_ok) => __ferrite_ok, Err({e.errname}) => ({fc}) }}"

    def call_throws(self, e):
        if e.kind == "method":
            return e.name in ("parse_int", "parse_float", "pop")
        if e.kind == "call" and e.callee.kind == "ident":
            it = self.items.get(e.callee.name)
            return bool(it is not None and it.kind == "fn" and it.throws)
        return False

