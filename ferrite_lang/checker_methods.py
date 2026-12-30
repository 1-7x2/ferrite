from .diagnostics import FerriteError, suggest
from .types import (INT, FLOAT, BOOL, STR, UNIT, LIST, MAYBE, MAP, USER, UNKNOWN,
                    BUILTIN_CTORS, Binding, tstr, rtype, is_copy,
                    comparable, rust_str, has_unknown)


class MethodMixin:
    # ---- methods (the entire stdlib surface)
    def ex_method(self, e):
        if e.recv.kind == "ident":
            if e.recv.name == "Maybe":
                return self.maybe_variant(e)
            it = self.items.get(e.recv.name)
            if it is not None and it.kind == "enum":
                return self.variant_value(it, e.name, e.args, e)
        rt, rc = self.expr(e.recv)
        self.concrete(rt, e.recv)
        name, args = e.name, e.args
        if rt[0] == "User" and rt[1] in self.items and self.items[rt[1]].kind == "enum":
            if name == "clone" and not args:
                return rt, f"({rc}).clone()"
            raise FerriteError("E012", f"enums have no methods except clone; read `{rt[1]}` with `match`",
                               e.line, e.col,
                               fix=f"match value {{ {rt[1]}.{self.items[rt[1]].variants[0][0]} => ..., ... }}",
                               rule="§7")
        table = self.method_table(rt, e)
        if name not in table:
            if is_copy(rt) and name == "clone":
                raise FerriteError("E012", f"{tstr(rt)} copies automatically; `.clone()` is unnecessary",
                                   e.line, e.col, fix="remove `.clone()`", rule="§5 rule 2")
            raise FerriteError("E012", f"`{tstr(rt)}` has no method `{name}`", e.line, e.col,
                               why=f"available: {', '.join(sorted(table))}",
                               fix=(suggest(name, table) or f"use one of: {', '.join(sorted(table))}").strip(),
                               rule="§8")
        spec = table[name]
        arity, atypes, ret, needs_mut, throws, gen = spec
        if len(args) != arity:
            sig = f".{name}(" + ", ".join(tstr(t) for t in atypes) + f") -> {tstr(ret) if not callable(ret) else 'T'}"
            raise FerriteError("E013", f"`{name}` takes {arity} argument(s), got {len(args)}",
                               e.line, e.col, fix=sig, rule="§8")
        if needs_mut:
            self.mut_check(e.recv, f".{name}() needs a mutable value")
        acodes = []
        for arg, want in zip(args, atypes):
            t, c = self.expr(arg)
            t = self.expect_type(t, want, arg, f"argument of .{name}()")
            acodes.append(c)
        if name in ("push", "insert"):
            for arg, want in zip(args, atypes):
                self.consume(arg, want)
        if throws and not self.allow_throws:
            fix = (f"propagate: `try x.{name}(...)`" if self.cur_throws else
                   f"handle it: `catch x.{name}(...) {{ e => <fallback> }}`, or add `throws` to this function and use `try`")
            raise FerriteError("E007", f"`.{name}()` can fail but the error is not handled",
                               e.line, e.col, why=f".{name}() is declared `throws`",
                               fix=fix, rule="§6")
        return ret, gen(rc, acodes)

    def maybe_variant(self, e):
        if e.name == "Some":
            if len(e.args) != 1:
                raise FerriteError("E013", "`Maybe.Some` takes 1 value", e.line, e.col,
                                   fix="write `Maybe.Some(value)`", rule="§3")
            t, c = self.expr(e.args[0])
            self.concrete(t, e.args[0])
            self.consume(e.args[0], t)
            return MAYBE(t), f"Some(({c}))"
        if e.name == "None":
            if e.args:
                raise FerriteError("E013", "`Maybe.None` takes no values", e.line, e.col,
                                   fix="write `Maybe.None` (or `Maybe<Int>()` when the type is unknown)", rule="§3")
            return MAYBE(UNKNOWN), "None"
        raise FerriteError("E011", f"`Maybe` has no variant `{e.name}`", e.line, e.col,
                           fix=(suggest(e.name, ["Some", "None"]) or "use `Maybe.Some(value)` or `Maybe.None`").strip(),
                           rule="§3")

    def method_table(self, rt, e):
        clone = (0, [], rt, False, False, lambda r, a: f"({r}).clone()")
        if rt == STR:
            return {
                "len": (0, [], INT, False, False, lambda r, a: f"({r}).len() as i64"),
                "clone": clone,
                "to_upper": (0, [], STR, False, False, lambda r, a: f"({r}).to_uppercase()"),
                "to_lower": (0, [], STR, False, False, lambda r, a: f"({r}).to_lowercase()"),
                "trim": (0, [], STR, False, False, lambda r, a: f"({r}).trim().to_string()"),
                "replace": (2, [STR, STR], STR, False, False,
                            lambda r, a: f"({r}).replace(({a[0]}).as_str(), ({a[1]}).as_str())"),
                "contains": (1, [STR], BOOL, False, False, lambda r, a: f"({r}).contains(({a[0]}).as_str())"),
                "starts_with": (1, [STR], BOOL, False, False, lambda r, a: f"({r}).starts_with(({a[0]}).as_str())"),
                "ends_with": (1, [STR], BOOL, False, False, lambda r, a: f"({r}).ends_with(({a[0]}).as_str())"),
                "split": (1, [STR], LIST(STR), False, False,
                          lambda r, a: f"({r}).split(({a[0]}).as_str()).map(|__p| __p.to_string()).collect::<Vec<String>>()"),
                "chars": (0, [], LIST(STR), False, False,
                          lambda r, a: f"({r}).chars().map(|__c| __c.to_string()).collect::<Vec<String>>()"),
                "parse_int": (0, [], INT, False, True,
                              lambda r, a: f'(|__s: &String| __s.parse::<i64>().map_err(|_| format!("cannot parse {{:?}} as Int", __s)))(&({r}))'),
                "parse_float": (0, [], FLOAT, False, True,
                                lambda r, a: f'(|__s: &String| __s.parse::<f64>().map_err(|_| format!("cannot parse {{:?}} as Float", __s)))(&({r}))'),
            }
        if rt == INT:
            return {
                "to_str": (0, [], STR, False, False, lambda r, a: f"({r}).to_string()"),
                "to_float": (0, [], FLOAT, False, False, lambda r, a: f"(({r}) as f64)"),
                "abs": (0, [], INT, False, False, lambda r, a: f"({r}).abs()"),
            }
        if rt == FLOAT:
            return {
                "to_str": (0, [], STR, False, False, lambda r, a: f"({r}).to_string()"),
                "abs": (0, [], FLOAT, False, False, lambda r, a: f"({r}).abs()"),
                "sqrt": (0, [], FLOAT, False, False, lambda r, a: f"({r}).sqrt()"),
                "floor": (0, [], INT, False, False, lambda r, a: f"(({r}).floor() as i64)"),
                "round": (0, [], INT, False, False, lambda r, a: f"(({r}).round() as i64)"),
            }
        if rt == BOOL:
            return {"to_str": (0, [], STR, False, False, lambda r, a: f"({r}).to_string()")}
        if rt[0] == "List":
            T = rt[1]
            tab = {
                "len": (0, [], INT, False, False, lambda r, a: f"({r}).len() as i64"),
                "is_empty": (0, [], BOOL, False, False, lambda r, a: f"({r}).is_empty()"),
                "push": (1, [T], UNIT, True, False, lambda r, a: f"({r}).push({a[0]})"),
                "pop": (0, [], T, True, True,
                        lambda r, a: f'({r}).pop().ok_or_else(|| "pop from empty list".to_string())'),
                "clone": clone,
                "first": (0, [], MAYBE(T), False, False, lambda r, a: f"({r}).first().cloned()"),
                "last": (0, [], MAYBE(T), False, False, lambda r, a: f"({r}).last().cloned()"),
                "reverse": (0, [], UNIT, True, False, lambda r, a: f"{{ ({r}).reverse(); }}"),
            }
            if comparable(T):
                tab["contains"] = (1, [T], BOOL, False, False, lambda r, a: f"({r}).contains(&({a[0]}))")
            if T == STR:
                tab["join"] = (1, [STR], STR, False, False, lambda r, a: f"({r}).join(({a[0]}).as_str())")
            if T in (INT, FLOAT, STR, BOOL):
                if T == FLOAT:
                    tab["sort"] = (0, [], UNIT, True, False,
                                   lambda r, a: f"{{ ({r}).sort_by(|__a, __b| __a.partial_cmp(__b).unwrap_or(std::cmp::Ordering::Equal)); }}")
                else:
                    tab["sort"] = (0, [], UNIT, True, False, lambda r, a: f"{{ ({r}).sort(); }}")
            return tab
        if rt[0] == "Maybe":
            T = rt[1]
            return {
                "is_some": (0, [], BOOL, False, False, lambda r, a: f"({r}).is_some()"),
                "is_none": (0, [], BOOL, False, False, lambda r, a: f"({r}).is_none()"),
                "unwrap_or": (1, [T], T, False, False,
                              lambda r, a: f"({r}).clone().unwrap_or(({a[0]}).clone())"),
                "clone": clone,
            }
        if rt[0] == "Map":
            K, V = rt[1], rt[2]
            return {
                "len": (0, [], INT, False, False, lambda r, a: f"({r}).len() as i64"),
                "is_empty": (0, [], BOOL, False, False, lambda r, a: f"({r}).is_empty()"),
                "insert": (2, [K, V], UNIT, True, False,
                           lambda r, a: f"{{ ({r}).insert(({a[0]}), ({a[1]})); }}"),
                "get": (1, [K], MAYBE(V), False, False,
                        lambda r, a: f"({r}).get(&({a[0]})).cloned()"),
                "remove": (1, [K], MAYBE(V), True, False,
                           lambda r, a: f"({r}).remove(&({a[0]}))"),
                "contains_key": (1, [K], BOOL, False, False,
                                 lambda r, a: f"({r}).contains_key(&({a[0]}))"),
                "keys": (0, [], LIST(K), False, False,
                         lambda r, a: f"({r}).keys().cloned().collect::<Vec<{rtype(K)}>>()"),
                "values": (0, [], LIST(V), False, False,
                           lambda r, a: f"({r}).values().cloned().collect::<Vec<{rtype(V)}>>()"),
                "clear": (0, [], UNIT, True, False, lambda r, a: f"{{ ({r}).clear(); }}"),
                "clone": clone,
            }
        if rt[0] == "User" and rt[1] in self.items and self.items[rt[1]].kind == "struct":
            return {"clone": clone}
        return {}
