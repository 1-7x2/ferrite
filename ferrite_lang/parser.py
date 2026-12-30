from .diagnostics import FerriteError
from .types import N, INT, FLOAT, BOOL, STR, UNIT, LIST, MAYBE, MAP, USER
from .parser_expr import ExprParseMixin


EXPR_START = {"int", "float", "str", "true", "false", "ident", "(", "[",
              "not", "-", "try", "catch", "match"}

class Parser(ExprParseMixin):
    def __init__(self, toks):
        self.toks, self.i = toks, 0

    def peek(self, k=0):
        return self.toks[min(self.i + k, len(self.toks) - 1)]

    def at(self, kind):
        return self.peek().kind == kind

    def eat(self, kind):
        if self.at(kind):
            t = self.peek(); self.i += 1; return t
        return None

    def expect(self, kind, what):
        t = self.peek()
        if t.kind != kind:
            raise FerriteError("E001", f"expected {what}, found {t.val or t.kind!r}",
                               t.line, t.col,
                               fix=f"insert {what} here" if kind in ("{", "}", "(", ")", ",", ":") else "")
        self.i += 1
        return t

    def err(self, msg, tok=None, fix=""):
        t = tok or self.peek()
        return FerriteError("E001", msg, t.line, t.col, fix=fix)

    # ---- items
    def program(self):
        items = []
        while not self.at("eof"):
            if self.at("fn"): items.append(self.fn())
            elif self.at("struct"): items.append(self.struct())
            elif self.at("enum"): items.append(self.enum())
            else:
                raise self.err(f"expected fn, struct or enum at top level, found {self.peek().val!r}",
                               fix="a program is a list of fn/struct/enum items")
        return items

    def fn(self):
        kw = self.expect("fn", "fn")
        name = self.expect("ident", "function name")
        self.expect("(", "`(`")
        params = []
        if not self.at(")"):
            while True:
                mut = self.eat("mut") is not None
                pname = self.expect("ident", "parameter name")
                self.expect(":", "`:`")
                pty = self.type_()
                params.append((pname.val, pty, mut, pname.line, pname.col))
                if not self.eat(",") or self.at(")"): break
        self.expect(")", "`)`")
        ret = UNIT
        if self.eat("->"): ret = self.type_()
        throws = self.eat("throws") is not None
        body = self.block()
        return N("fn", kw.line, kw.col, name=name.val, params=params, ret=ret,
                 throws=throws, body=body)

    def struct(self):
        kw = self.expect("struct", "struct")
        name = self.expect("ident", "struct name")
        self.expect("{", "`{`")
        fields = []
        if not self.at("}"):
            while True:
                fname = self.expect("ident", "field name")
                self.expect(":", "`:`")
                fields.append((fname.val, self.type_()))
                if not self.eat(",") or self.at("}"): break
        self.expect("}", "`}`")
        return N("struct", kw.line, kw.col, name=name.val, fields=fields)

    def enum(self):
        kw = self.expect("enum", "enum")
        name = self.expect("ident", "enum name")
        self.expect("{", "`{`")
        variants = []
        if not self.at("}"):
            while True:
                vname = self.expect("ident", "variant name")
                payloads = []
                if self.eat("("):
                    if not self.at(")"):
                        while True:
                            payloads.append(self.type_())
                            if not self.eat(",") or self.at(")"): break
                    self.expect(")", "`)`")
                variants.append((vname.val, payloads))
                if not self.eat(",") or self.at("}"): break
        self.expect("}", "`}`")
        return N("enum", kw.line, kw.col, name=name.val, variants=variants)

    def type_(self):
        t = self.expect("ident", "type name")
        if t.val in ("List", "Maybe"):
            self.expect("<", "`<`")
            inner = self.type_()
            self.expect(">", "`>`")
            return LIST(inner) if t.val == "List" else MAYBE(inner)
        if t.val == "Map":
            self.expect("<", "`<`")
            k = self.type_()
            self.expect(",", "`,`")
            v = self.type_()
            self.expect(">", "`>`")
            return MAP(k, v)
        if self.at("<"):
            raise self.err(f"{t.val} takes no type arguments; only List<T>, Map<K, V> and Maybe<T> do")
        known = {"Int": INT, "Float": FLOAT, "Bool": BOOL, "Str": STR}
        return known.get(t.val, USER(t.val))

    # ---- statements
    def block(self):
        self.expect("{", "`{`")
        stmts = []
        while not self.at("}"):
            if self.at("eof"):
                raise self.err("unexpected end of file inside a block", fix="close the block with `}`")
            stmts.append(self.stmt())
        self.expect("}", "`}`")
        return stmts

    def looks_like_assign(self):
        if not self.at("ident"): return False
        k = 1
        while True:
            t = self.peek(k)
            if t.kind == ".":
                if self.peek(k + 1).kind != "ident": return False
                k += 2
            elif t.kind == "[":
                depth, k = 1, k + 1
                while depth:
                    t = self.peek(k)
                    if t.kind == "eof": return False
                    if t.kind == "[": depth += 1
                    if t.kind == "]": depth -= 1
                    k += 1
            else:
                return t.kind == "="

    def stmt(self):
        t = self.peek()
        if self.at("let"):
            self.i += 1
            mut = self.eat("mut") is not None
            name = self.expect("ident", "variable name")
            self.expect("=", "`=`")
            return N("let", t.line, t.col, name=name.val, mut=mut,
                     expr=self.expr(), name_line=name.line, name_col=name.col)
        if self.at("if"):
            return self.if_()
        if self.at("while"):
            self.i += 1
            cond = self.expr(no_struct=True)
            return N("while", t.line, t.col, cond=cond, body=self.block())
        if self.at("for"):
            self.i += 1
            var = self.expect("ident", "loop variable name")
            self.expect("in", "`in`")
            it = self.expr(no_struct=True)
            return N("for", t.line, t.col, var=var.val, iter=it, body=self.block(),
                     var_line=var.line, var_col=var.col)
        if self.at("return"):
            self.i += 1
            e = self.expr() if self.peek().kind in EXPR_START else None
            return N("return", t.line, t.col, expr=e)
        if self.at("throw"):
            self.i += 1
            return N("throw", t.line, t.col, expr=self.expr())
        if self.at("break"):
            self.i += 1
            return N("break", t.line, t.col)
        if self.at("continue"):
            self.i += 1
            return N("continue", t.line, t.col)
        if self.looks_like_assign():
            target = self.postfix()
            self.expect("=", "`=`")
            return N("assign", t.line, t.col, target=target, expr=self.expr())
        e = self.expr()
        if e.kind not in ("call", "method", "try", "catch", "match"):
            raise FerriteError("E023", "this value is unused", e.line, e.col,
                               why="a bare value does nothing as a statement",
                               fix="use it: `let x = ...`, `return ...`, or `print(...)`",
                               rule="§7")
        return N("exprstmt", t.line, t.col, expr=e)

    def if_(self):
        t = self.expect("if", "if")
        cond = self.expr(no_struct=True)
        then = self.block()
        els = None
        if self.eat("else"):
            els = [self.if_()] if self.at("if") else self.block()
        return N("if", t.line, t.col, cond=cond, then=then, els=els)

