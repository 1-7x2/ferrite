from .diagnostics import FerriteError, suggest, VERSION
from .types import (INT, FLOAT, BOOL, STR, UNIT, LIST, MAYBE, MAP, USER, UNKNOWN,
                    BUILTIN_CTORS, Binding, tstr, rtype, is_copy,
                    comparable, rust_str, has_unknown)
from .checker_stmts import StmtMixin
from .checker_exprs import ExprMixin
from .checker_calls import CallMixin
from .checker_match import MatchMixin
from .checker_methods import MethodMixin


class Checker(StmtMixin, ExprMixin, CallMixin, MatchMixin, MethodMixin):
    def __init__(self, items):
        self.items = {}
        for it in items:
            if it.name in self.items or it.name in BUILTIN_CTORS or it.name in ("print", "range", "List", "Map", "Maybe"):
                raise FerriteError("E006", f"`{it.name}` is defined twice", it.line, it.col,
                                   why="every name is unique; shadowing is not allowed",
                                   fix=f"rename one of the `{it.name}` definitions", rule="§4")
            self.items[it.name] = it
        self.scopes = [{}]
        self.cur_ret = UNIT
        self.cur_throws = False
        self.allow_throws = False
        self.loop_depth = 0

    # ---- env helpers
    def visible(self):
        out = {}
        for sc in self.scopes:
            out.update(sc)
        return out

    def define(self, name, binding, line, col):
        if name.startswith("__"):
            raise FerriteError("E002", f"`{name}` is reserved", line, col,
                               why="names starting with `__` belong to the compiler",
                               fix="pick a name without a leading `__`", rule="§2")
        if name in self.visible() or name in self.items or name in BUILTIN_CTORS or name in ("print", "range", "List", "Map", "Maybe"):
            raise FerriteError("E006", f"`{name}` is already defined", line, col,
                               why="shadowing is not allowed; one name, one meaning",
                               fix=f"pick a different name, e.g. `{name}_2`", rule="§4")
        self.scopes[-1][name] = binding

    def lookup(self, name, node):
        for sc in reversed(self.scopes):
            if name in sc:
                return sc[name]
        cands = list(self.visible()) + list(self.items) + ["print", "range", "Maybe", "Map"]
        raise FerriteError("E011", f"unknown name `{name}`", node.line, node.col,
                           why="only names in scope, functions and built-ins can be used",
                           fix=(suggest(name, cands) or
                                f"define it first: `let {name} = ...`").strip(),
                           rule="§7")

    def push_scope(self): self.scopes.append({})
    def pop_scope(self): self.scopes.pop()

    def snapshot(self):
        return [(b, b.moved, b.moved_line) for b in self.visible().values()]

    def restore(self, snap):
        for b, m, ml in snap:
            b.moved, b.moved_line = m, ml

    def merge_branch(self, snap_then):
        for b, m, ml in snap_then:
            if m and not b.moved:
                b.moved, b.moved_line = True, ml

    def root_binding(self, node):
        while node.kind in ("field", "index"):
            node = node.base
        if node.kind == "ident":
            return self.visible().get(node.name)
        return None

    def use_check(self, binding, name, node):
        if binding.moved:
            raise FerriteError("E003", f"`{name}` was moved and is used again",
                               node.line, node.col,
                               why=f"every value has one owner; line {binding.moved_line} gave ownership away",
                               fix=f"clone at the site that takes ownership (line {binding.moved_line}): `{name}.clone()`",
                               rule="§5 ownership")

    def consume(self, node, ty):
        if is_copy(ty):
            return
        if node.kind == "index":
            raise FerriteError("E027", "cannot move a value out of a list by index",
                               node.line, node.col,
                               why="lists keep ownership of their elements",
                               fix="copy the element: add `.clone()` after the index, or use `.pop()` for the last element",
                               rule="§5 rule 7")
        b = self.root_binding(node)
        if b is not None:
            name = self.root_name(node)
            self.use_check(b, name, node)
            b.moved, b.moved_line = True, node.line

    def root_name(self, node):
        while node.kind in ("field", "index"):
            node = node.base
        return node.name if node.kind == "ident" else "?"

    def mut_check(self, node, what):
        b = self.root_binding(node)
        if b is None:
            raise FerriteError("E004", f"cannot mutate a temporary value ({what})",
                               node.line, node.col,
                               fix="store it in a `let mut` binding first", rule="§5 rule 5")
        name = self.root_name(node)
        self.use_check(b, name, node)
        if not b.mut:
            fix = (f"make the parameter mutable: `mut {name}: {tstr(b.ty)}` in the signature"
                   if b.is_param else
                   f"change line {b.line} to `let mut {name} = ...`")
            raise FerriteError("E004", f"`{name}` is not mutable ({what})",
                               node.line, node.col,
                               why="bindings are immutable unless declared `mut`",
                               fix=fix, rule="§5 rule 5")

    def validate_type(self, t, node):
        if t[0] in ("List", "Maybe"):
            self.validate_type(t[1], node)
        elif t[0] == "Map":
            self.validate_type(t[1], node)
            self.validate_type(t[2], node)
            if t[1] not in (INT, STR, BOOL):
                hint = ("convert it with `.to_str()` and use Str keys" if t[1] == FLOAT
                        else "use Int, Str or Bool as the key type")
                raise FerriteError("E032", f"Map key type must be Int, Str or Bool, got {tstr(t[1])}",
                                   node.line, node.col,
                                   why="map keys must be ordered scalar values so iteration is deterministic",
                                   fix=hint, rule="§3")
        elif t[0] == "User":
            if t[1] not in self.items or self.items[t[1]].kind == "fn":
                raise FerriteError("E022", f"unknown type `{t[1]}`", node.line, node.col,
                                   fix=(suggest(t[1], [k for k, v in self.items.items() if v.kind != "fn"])
                                        or "define it with `struct` or `enum`, or use Int/Float/Bool/Str/List<T>/Map<K, V>/Maybe<T>").strip(),
                                   rule="§3")

    # ---- program
    def run(self):
        main = self.items.get("main")
        if main is None or main.kind != "fn":
            raise FerriteError("E019", "no `main` function", 1, 1,
                               why="every program starts at main",
                               fix="add: fn main() { ... }", rule="§4")
        if main.params:
            raise FerriteError("E019", "`main` must take no arguments", main.line, main.col,
                               fix="fn main() { ... }", rule="§4")
        if main.ret != UNIT:
            raise FerriteError("E019", "`main` must not return a value", main.line, main.col,
                               fix="remove the `-> ...` from main (it may still `throws`)", rule="§4")
        out = []
        for it in self.items.values():
            if it.kind == "struct":
                for _, t in it.fields:
                    self.validate_type(t, it)
                body = "\n".join(f"    {f}: {rtype(t)}," for f, t in it.fields)
                out.append(f"#[derive(Clone)]\nstruct {it.name} {{\n{body}\n}}")
            elif it.kind == "enum":
                for _, ps in it.variants:
                    for t in ps:
                        self.validate_type(t, it)
                vs = []
                for v, ps in it.variants:
                    vs.append(f"    {v}({', '.join(rtype(t) for t in ps)})," if ps else f"    {v},")
                out.append(f"#[derive(Clone)]\nenum {it.name} {{\n" + "\n".join(vs) + "\n}")
        for it in self.items.values():
            if it.kind == "fn":
                out.append(self.check_fn(it))
        header = (f"// Generated by Ferrite v{VERSION} from the .fer source. Do not edit.\n"
                  "#![allow(warnings)]\n")
        return header + "\n\n".join(out) + "\n"

    def check_fn(self, fn):
        self.scopes = [{}]
        self.cur_ret, self.cur_throws = fn.ret, fn.throws
        self.allow_throws = False
        self.loop_depth = 0
        self.validate_type(fn.ret, fn)
        params_r = []
        for name, ty, mut, line, col in fn.params:
            self.validate_type(ty, fn)
            self.define(name, Binding(ty, mut, line, is_param=True), line, col)
            params_r.append(f"{'mut ' if mut else ''}{name}: {rtype(ty)}")
        body = self.stmts(fn.body, indent=1)
        if fn.throws and fn.ret == UNIT and not self.always_returns(fn.body):
            body += "\n    return Ok(());"
        if fn.ret != UNIT and not self.always_returns(fn.body):
            raise FerriteError("E015", f"`{fn.name}` can finish without returning a value",
                               fn.line, fn.col,
                               why=f"it promises `-> {tstr(fn.ret)}` but some path has no return",
                               fix="end every path with `return <value>` (an if/else must return in both branches)",
                               rule="§4")
        ret_r = rtype(fn.ret)
        if fn.throws:
            ret_r = f"Result<{ret_r}, String>"
        ret_s = "" if fn.ret == UNIT and not fn.throws else f" -> {ret_r}"
        return f"fn {fn.name}({', '.join(params_r)}){ret_s} {{\n{body}\n}}"

    def always_returns(self, stmts):
        if not stmts:
            return False
        last = stmts[-1]
        if last.kind in ("return", "throw"):
            return True
        if last.kind == "if" and last.els is not None:
            return self.always_returns(last.then) and self.always_returns(last.els)
        return False

