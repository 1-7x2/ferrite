from .diagnostics import FerriteError, suggest
from .types import (INT, FLOAT, BOOL, STR, UNIT, LIST, MAYBE, MAP, USER, UNKNOWN,
                    BUILTIN_CTORS, Binding, tstr, rtype, is_copy,
                    comparable, rust_str, has_unknown)


class ExprMixin:
    # ---- expressions
    def type_err(self, got, want, node, context=""):
        fix = f"expected {tstr(want)}, got {tstr(got)}"
        if want == STR and got in (INT, FLOAT, BOOL):
            fix = f"convert it: add `.to_str()` to the {tstr(got)} value"
        if want == FLOAT and got == INT:
            fix = "convert it: add `.to_float()` to the Int value"
        if want == INT and got == FLOAT:
            fix = "convert it: use `.floor()` or `.round()` on the Float value"
        if want[0] == "Maybe" and got[0] != "Maybe":
            fix = f"wrap it: `Maybe.Some(value)` (expected {tstr(want)})"
        if got[0] == "Maybe" and want[0] != "Maybe":
            fix = "unwrap the Maybe first: `match x { Maybe.Some(v) => ..., Maybe.None => ... }` or `x.unwrap_or(default)`"
        return FerriteError("E010", f"type mismatch: {context}".rstrip(": "), node.line, node.col,
                            why=f"expected {tstr(want)}, got {tstr(got)}; no implicit conversions",
                            fix=fix, rule="§3")

    def expect_type(self, got, want, node, context=""):
        if got == want:
            return got
        if got[0] == "Maybe" and want[0] == "Maybe":
            if got[1] == UNKNOWN:
                return want
            if want[1] == UNKNOWN:
                return got
        raise self.type_err(got, want, node, context)

    def concrete(self, ty, node):
        if has_unknown(ty):
            raise FerriteError("E031", "cannot infer the type of `Maybe.None` here", node.line, node.col,
                               why="`Maybe.None` carries no value, so Ferrite cannot tell which `Maybe<T>` it is",
                               fix="use `Maybe<Int>()` for an empty Maybe (any element type), or `Maybe.Some(value)`, or use it where a `Maybe<T>` is expected",
                               rule="§3")
        return ty

    def expr(self, e):
        return getattr(self, "ex_" + e.kind)(e)

    def ex_int(self, e): return INT, f"{e.val}i64"
    def ex_float(self, e): return FLOAT, f"{e.val}f64"
    def ex_str(self, e): return STR, f"String::from({rust_str(e.val)})"
    def ex_bool(self, e): return BOOL, "true" if e.val else "false"

    def ex_ident(self, e):
        if e.name in self.items and self.items[e.name].kind == "enum":
            raise FerriteError("E010", f"`{e.name}` is an enum type, not a value", e.line, e.col,
                               fix=f"build a variant: `{e.name}.{self.items[e.name].variants[0][0]}(...)`",
                               rule="§4")
        b = self.lookup(e.name, e)
        self.use_check(b, e.name, e)
        return b.ty, e.name

    def ex_listlit(self, e):
        if not e.elems:
            raise FerriteError("E024", "cannot infer the element type of `[]`", e.line, e.col,
                               why="an empty list literal carries no type information",
                               fix="write `List<Int>()` (or the element type you need)", rule="§3")
        codes, ty = [], None
        for el in e.elems:
            t, c = self.expr(el)
            if ty is None:
                ty = t
            else:
                ty = self.expect_type(t, ty, el, "list elements must all have the same type")
            self.consume(el, t)
            codes.append(c)
        self.concrete(ty, e)
        return LIST(ty), "vec![" + ", ".join(codes) + "]"

    def ex_ctor(self, e):
        self.validate_type(e.ty, e)
        if e.ty[0] == "List":
            return e.ty, f"Vec::<{rtype(e.ty[1])}>::new()"
        if e.ty[0] == "Maybe":
            return e.ty, f"None::<{rtype(e.ty[1])}>"
        return e.ty, f"std::collections::BTreeMap::<{rtype(e.ty[1])}, {rtype(e.ty[2])}>::new()"

