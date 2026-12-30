from .diagnostics import FerriteError
from .types import (INT, FLOAT, BOOL, STR, UNIT, LIST, USER,
                    BUILTIN_CTORS, Binding, tstr, rtype, is_copy,
                    comparable, rust_str)


class StmtMixin:
    # ---- statements
    def stmts(self, stmts, indent):
        return "\n".join(self.stmt(s, indent) for s in stmts)

    def stmt(self, s, indent):
        pad = "    " * indent
        m = getattr(self, "st_" + s.kind, None)
        if m is None:
            raise FerriteError("E001", f"unsupported statement {s.kind}", s.line, s.col)
        return m(s, indent, pad)

    def st_let(self, s, indent, pad):
        ty, code = self.expr(s.expr)
        self.consume(s.expr, ty)
        self.define(s.name, Binding(ty, s.mut, s.name_line), s.name_line, s.name_col)
        return f"{pad}let {'mut ' if s.mut else ''}{s.name}: {rtype(ty)} = ({code});"

    def st_assign(self, s, indent, pad):
        ty, code = self.expr(s.expr)
        self.consume(s.expr, ty)
        tgt = s.target
        if tgt.kind == "ident":
            b = self.lookup(tgt.name, tgt)
            if not b.mut:
                fix = (f"make the parameter mutable: `mut {tgt.name}: {tstr(b.ty)}`"
                       if b.is_param else f"change line {b.line} to `let mut {tgt.name} = ...`")
                raise FerriteError("E004", f"`{tgt.name}` is not mutable", tgt.line, tgt.col,
                                   why="bindings are immutable unless declared `mut`",
                                   fix=fix, rule="§5 rule 5")
            if b.ty != ty:
                raise self.type_err(ty, b.ty, tgt, f"`{tgt.name}` holds {tstr(b.ty)}")
            b.moved, b.moved_line = False, None
            return f"{pad}{tgt.name} = ({code});"
        if tgt.kind == "field":
            tty, tcode = self.expr(tgt)
            self.mut_check(tgt, "field assignment")
            if tty != ty:
                raise self.type_err(ty, tty, tgt, f"field `{tgt.name}` holds {tstr(tty)}")
            return f"{pad}{tcode} = ({code});"
        if tgt.kind == "index":
            tty, tcode = self.expr(tgt)
            self.mut_check(tgt, "index assignment")
            if tty != ty:
                raise self.type_err(ty, tty, tgt, "the list elements are " + tstr(tty))
            return f"{pad}{tcode} = ({code});"
        raise FerriteError("E001", "invalid assignment target", tgt.line, tgt.col,
                           fix="assign to a name, a field `p.f`, or an index `xs[i]`")

    def st_exprstmt(self, s, indent, pad):
        _, code = self.expr(s.expr)
        return f"{pad}{code};"

    def st_if(self, s, indent, pad):
        cty, ccode = self.expr(s.cond)
        if cty != BOOL:
            raise FerriteError("E016", f"condition is {tstr(cty)}, not Bool", s.cond.line, s.cond.col,
                               why="there is no truthiness; conditions must be Bool",
                               fix="compare explicitly, e.g. `n != 0` or `s.len() > 0`", rule="§7")
        snap = self.snapshot()
        self.push_scope()
        then = self.stmts(s.then, indent + 1)
        self.pop_scope()
        then_moves = self.snapshot()
        self.restore(snap)
        els_code = ""
        if s.els is not None:
            self.push_scope()
            if len(s.els) == 1 and s.els[0].kind == "if":
                els_code = " else " + self.stmt(s.els[0], indent).lstrip()
            else:
                els_code = f" else {{\n{self.stmts(s.els, indent + 1)}\n{pad}}}"
            self.pop_scope()
        self.merge_branch(then_moves)
        return f"{pad}if ({ccode}) {{\n{then}\n{pad}}}{els_code}"

    def loop_move_check(self, snap_before, body_node):
        for b, was_moved, _ in snap_before:
            if b.moved and not was_moved:
                name = next((n for n, bb in self.visible().items() if bb is b), "?")
                raise FerriteError("E005", f"`{name}` is moved inside the loop body",
                                   b.moved_line or body_node.line, body_node.col,
                                   why="it would be gone on the next iteration",
                                   fix=f"clone it where it is taken: `{name}.clone()`",
                                   rule="§5 rule 8")

    def st_while(self, s, indent, pad):
        cty, ccode = self.expr(s.cond)
        if cty != BOOL:
            raise FerriteError("E016", f"condition is {tstr(cty)}, not Bool", s.cond.line, s.cond.col,
                               why="there is no truthiness; conditions must be Bool",
                               fix="compare explicitly, e.g. `n != 0`", rule="§7")
        snap = self.snapshot()
        self.loop_depth += 1
        self.push_scope()
        body = self.stmts(s.body, indent + 1)
        self.pop_scope()
        self.loop_depth -= 1
        self.loop_move_check(snap, s)
        self.restore(snap)
        return f"{pad}while ({ccode}) {{\n{body}\n{pad}}}"

    def st_for(self, s, indent, pad):
        if s.iter.kind == "call" and s.iter.callee.kind == "ident" and s.iter.callee.name == "range":
            if len(s.iter.args) != 2:
                raise FerriteError("E013", "range takes 2 arguments", s.iter.line, s.iter.col,
                                   fix="range(start, end) — end is excluded", rule="§8")
            codes = []
            for a in s.iter.args:
                t, c = self.expr(a)
                if t != INT:
                    raise self.type_err(t, INT, a, "range bounds must be Int")
                codes.append(c)
            var_ty, iter_code = INT, f"({codes[0]}..{codes[1]})"
        else:
            t, c = self.expr(s.iter)
            if t[0] != "List":
                raise FerriteError("E010", f"cannot iterate over {tstr(t)}", s.iter.line, s.iter.col,
                                   why="for needs a List<T> or range(a, b)",
                                   fix="iterate a list, or use `for i in range(0, n)`", rule="§7")
            self.consume(s.iter, t)
            var_ty, iter_code = t[1], c
        snap = self.snapshot()
        self.loop_depth += 1
        self.push_scope()
        self.define(s.var, Binding(var_ty, False, s.var_line), s.var_line, s.var_col)
        body = self.stmts(s.body, indent + 1)
        self.pop_scope()
        self.loop_depth -= 1
        self.loop_move_check(snap, s)
        self.restore(snap)
        return f"{pad}for {s.var} in {iter_code} {{\n{body}\n{pad}}}"

    def st_return(self, s, indent, pad):
        if s.expr is None:
            if self.cur_ret != UNIT:
                raise FerriteError("E010", f"must return a {tstr(self.cur_ret)} value", s.line, s.col,
                                   fix=f"return a value of type {tstr(self.cur_ret)}", rule="§4")
            return f"{pad}return Ok(());" if self.cur_throws else f"{pad}return;"
        ty, code = self.expr(s.expr)
        if ty != self.cur_ret:
            raise self.type_err(ty, self.cur_ret, s.expr, "this function returns " + tstr(self.cur_ret))
        self.consume(s.expr, ty)
        return f"{pad}return Ok(({code}));" if self.cur_throws else f"{pad}return ({code});"

    def st_throw(self, s, indent, pad):
        if not self.cur_throws:
            raise FerriteError("E009", "`throw` outside a `throws` function", s.line, s.col,
                               why="failure must be visible in the signature",
                               fix="add `throws` after the return type: `fn f(...) -> T throws`",
                               rule="§6")
        ty, code = self.expr(s.expr)
        if ty != STR:
            raise self.type_err(ty, STR, s.expr, "throw needs a Str message")
        self.consume(s.expr, ty)
        return f"{pad}return Err(({code}));"

    def st_break(self, s, indent, pad):
        if self.loop_depth == 0:
            raise FerriteError("E029", "`break` outside a loop", s.line, s.col,
                               fix="use break only inside while/for", rule="§7")
        return f"{pad}break;"

    def st_continue(self, s, indent, pad):
        if self.loop_depth == 0:
            raise FerriteError("E029", "`continue` outside a loop", s.line, s.col,
                               fix="use continue only inside while/for", rule="§7")
        return f"{pad}continue;"

