from .types import N, LIST, MAYBE, MAP


class ExprParseMixin:
    # ---- expressions (precedence climbing)
    def expr(self, no_struct=False):
        return self.or_(no_struct)

    def or_(self, ns):
        left = self.and_(ns)
        while self.at("or"):
            t = self.peek(); self.i += 1
            left = N("bin", t.line, t.col, op="or", l=left, r=self.and_(ns))
        return left

    def and_(self, ns):
        left = self.cmp_(ns)
        while self.at("and"):
            t = self.peek(); self.i += 1
            left = N("bin", t.line, t.col, op="and", l=left, r=self.cmp_(ns))
        return left

    def cmp_(self, ns):
        left = self.add(ns)
        if self.peek().kind in ("==", "!=", "<", "<=", ">", ">="):
            t = self.peek(); self.i += 1
            right = self.add(ns)
            if self.peek().kind in ("==", "!=", "<", "<=", ">", ">="):
                raise self.err("chained comparison is not allowed",
                               fix="compare two values at a time, join with `and`")
            return N("bin", t.line, t.col, op=t.val, l=left, r=right)
        return left

    def add(self, ns):
        left = self.mul(ns)
        while self.peek().kind in ("+", "-"):
            t = self.peek(); self.i += 1
            left = N("bin", t.line, t.col, op=t.val, l=left, r=self.mul(ns))
        return left

    def mul(self, ns):
        left = self.unary(ns)
        while self.peek().kind in ("*", "/", "%"):
            t = self.peek(); self.i += 1
            left = N("bin", t.line, t.col, op=t.val, l=left, r=self.unary(ns))
        return left

    def unary(self, ns):
        t = self.peek()
        if t.kind in ("not", "-"):
            self.i += 1
            return N("un", t.line, t.col, op=t.kind, e=self.unary(ns))
        if t.kind == "try":
            self.i += 1
            e = self.postfix()
            if e.kind not in ("call", "method"):
                raise self.err("`try` must be followed by a call", t,
                               fix="write `try f(...)` or `try x.method(...)`")
            return N("try", t.line, t.col, e=e)
        if t.kind == "catch":
            self.i += 1
            e = self.postfix()
            if e.kind not in ("call", "method"):
                raise self.err("`catch` must be followed by a call", t,
                               fix="write `catch f(...) { e => fallback }`")
            self.expect("{", "`{`")
            name = self.expect("ident", "error variable name")
            self.expect("=>", "`=>`")
            fb = self.expr()
            self.expect("}", "`}`")
            return N("catch", t.line, t.col, e=e, errname=name.val, fallback=fb,
                     err_line=name.line, err_col=name.col)
        return self.postfix(ns)

    def postfix(self, ns=False):
        e = self.primary(ns)
        while True:
            t = self.peek()
            if t.kind == "(":
                self.i += 1
                args = []
                if not self.at(")"):
                    while True:
                        args.append(self.expr())
                        if not self.eat(",") or self.at(")"): break
                self.expect(")", "`)`")
                e = N("call", t.line, t.col, callee=e, args=args)
            elif t.kind == ".":
                self.i += 1
                name = self.expect("ident", "field or method name")
                if self.eat("("):
                    args = []
                    if not self.at(")"):
                        while True:
                            args.append(self.expr())
                            if not self.eat(",") or self.at(")"): break
                    self.expect(")", "`)`")
                    e = N("method", name.line, name.col, recv=e, name=name.val, args=args)
                else:
                    e = N("field", name.line, name.col, base=e, name=name.val)
            elif t.kind == "[":
                self.i += 1
                idx = self.expr()
                self.expect("]", "`]`")
                e = N("index", t.line, t.col, base=e, index=idx)
            else:
                return e

    def primary(self, ns):
        t = self.peek()
        if t.kind == "int":
            self.i += 1; return N("int", t.line, t.col, val=int(t.val))
        if t.kind == "float":
            self.i += 1; return N("float", t.line, t.col, val=t.val)
        if t.kind == "str":
            self.i += 1; return N("str", t.line, t.col, val=t.val)
        if t.kind in ("true", "false"):
            self.i += 1; return N("bool", t.line, t.col, val=t.kind == "true")
        if t.kind == "(":
            self.i += 1
            e = self.expr()
            self.expect(")", "`)`")
            return e
        if t.kind == "[":
            self.i += 1
            elems = []
            if not self.at("]"):
                while True:
                    elems.append(self.expr())
                    if not self.eat(",") or self.at("]"): break
            self.expect("]", "`]`")
            return N("listlit", t.line, t.col, elems=elems)
        if t.kind == "match":
            self.i += 1
            subject = self.expr(no_struct=True)
            self.expect("{", "`{`")
            arms = []
            if not self.at("}"):
                while True:
                    arms.append(self.arm())
                    if not self.eat(",") or self.at("}"): break
            self.expect("}", "`}`")
            return N("match", t.line, t.col, subject=subject, arms=arms)
        if t.kind == "ident":
            self.i += 1
            if t.val in ("List", "Maybe", "Map") and self.at("<"):
                self.i += 1
                if t.val == "Map":
                    k = self.type_()
                    self.expect(",", "`,`")
                    v = self.type_()
                    self.expect(">", "`>`")
                    ty = MAP(k, v)
                else:
                    inner = self.type_()
                    self.expect(">", "`>`")
                    ty = LIST(inner) if t.val == "List" else MAYBE(inner)
                self.expect("(", "`(`")
                self.expect(")", "`)`")
                return N("ctor", t.line, t.col, ty=ty)
            if self.at("{") and not ns:
                self.i += 1
                fields = []
                if not self.at("}"):
                    while True:
                        fname = self.expect("ident", "field name")
                        self.expect(":", "`:`")
                        fields.append((fname.val, self.expr(), fname.line, fname.col))
                        if not self.eat(",") or self.at("}"): break
                self.expect("}", "`}`")
                return N("structlit", t.line, t.col, name=t.val, fields=fields)
            return N("ident", t.line, t.col, name=t.val)
        raise self.err(f"expected a value, found {t.val or t.kind!r}",
                       fix="values: literals, names, calls, [lists], match, (expr)")

    def arm(self):
        t = self.peek()
        if t.kind == "ident" and t.val == "_":
            self.i += 1
            self.expect("=>", "`=>`")
            return (("_", [], t.line, t.col), self.expr())
        ename = self.expect("ident", "enum name (pattern is Enum.Variant)")
        self.expect(".", "`.`")
        vname = self.expect("ident", "variant name")
        binds = []
        if self.eat("("):
            if not self.at(")"):
                while True:
                    b = self.expect("ident", "payload binding name")
                    binds.append((b.val, b.line, b.col))
                    if not self.eat(",") or self.at(")"): break
            self.expect(")", "`)`")
        self.expect("=>", "`=>`")
        return ((vname.val, binds, t.line, t.col, ename.val), self.expr())

