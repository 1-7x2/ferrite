use crate::ast::*;
use crate::diagnostics::FerriteError;
use crate::lexer::Tok;
use crate::types::Type;

const EXPR_START: &[&str] = &[
    "int", "float", "str", "true", "false", "ident", "(", "[", "not", "-", "try", "catch", "match",
    "spawn",
];

pub struct Parser {
    toks: Vec<Tok>,
    i: usize,
}

impl Parser {
    pub fn new(toks: Vec<Tok>) -> Self {
        Self { toks, i: 0 }
    }

    fn peek(&self, k: usize) -> &Tok {
        let idx = (self.i + k).min(self.toks.len() - 1);
        &self.toks[idx]
    }

    fn at(&self, kind: &str) -> bool {
        self.peek(0).kind == kind
    }

    fn eat(&mut self, kind: &str) -> Option<Tok> {
        if self.at(kind) {
            let t = self.peek(0).clone();
            self.i += 1;
            Some(t)
        } else {
            None
        }
    }

    fn expect(&mut self, kind: &str, what: &str) -> Result<Tok, FerriteError> {
        let t = self.peek(0).clone();
        if t.kind != kind {
            let found = if t.val.is_empty() { &t.kind } else { &t.val };
            let fix = if matches!(kind, "{" | "}" | "(" | ")" | "," | ":") {
                format!("insert {} here", what)
            } else {
                String::new()
            };
            return Err(FerriteError::new(
                "E001",
                format!("expected {}, found {:?}", what, found),
                t.line,
                t.col,
            )
            .fix(fix));
        }
        self.i += 1;
        Ok(t)
    }

    fn err(
        &self,
        msg: impl Into<String>,
        tok: Option<&Tok>,
        fix: impl Into<String>,
    ) -> FerriteError {
        let t = tok.unwrap_or_else(|| self.peek(0));
        FerriteError::new("E001", msg, t.line, t.col).fix(fix)
    }

    fn span_of(t: &Tok) -> Span {
        Span::new(t.line, t.col, t.line, t.end_col)
    }

    fn slice_tokens_range(&self, start: usize, end: usize) -> String {
        let mut out = String::new();
        for idx in start..end {
            let tk = &self.toks[idx];
            if idx > start {
                let prev = &self.toks[idx - 1];
                let needs_space = !matches!(tk.kind.as_str(), "," | ")" | "]" | "." | "(")
                    && !matches!(prev.kind.as_str(), "(" | "[" | ".");
                if needs_space {
                    out.push(' ');
                }
            }
            if tk.kind == "str" {
                out.push_str(&crate::types::rust_str(&tk.val));
            } else {
                out.push_str(&tk.val);
            }
        }
        out
    }

    // ---- items
    pub fn program(&mut self) -> Result<Vec<Item>, FerriteError> {
        let mut items = Vec::new();
        while !self.at("eof") {
            if self.at("import") {
                items.push(Item::Import(self.import_item()?));
            } else if self.at("fn") {
                items.push(Item::Fn(self.fn_item()?));
            } else if self.at("struct") {
                items.push(Item::Struct(self.struct_item()?));
            } else if self.at("enum") {
                items.push(Item::Enum(self.enum_item()?));
            } else if self.at("test") {
                items.push(Item::Test(self.test_item()?));
            } else {
                let t = self.peek(0).clone();
                return Err(self.err(
                    format!(
                        "expected fn, struct, enum, import or test at top level, found {:?}",
                        t.val
                    ),
                    Some(&t),
                    "a program is a list of import/fn/struct/enum/test items",
                ));
            }
        }
        Ok(items)
    }

    fn import_item(&mut self) -> Result<ImportItem, FerriteError> {
        let kw = self.expect("import", "import")?;
        let p = self.expect("str", "a file path string, e.g. \"math.fer\"")?;
        Ok(ImportItem {
            path: p.val.clone(),
            span: Span::join(Self::span_of(&kw), Self::span_of(&p)),
        })
    }

    fn test_item(&mut self) -> Result<TestItem, FerriteError> {
        let kw = self.expect("test", "test")?;
        let name = self.expect("str", "test description string")?;
        let (body, end_span) = self.block()?;
        Ok(TestItem {
            name: name.val,
            body,
            span: Span::join(Self::span_of(&kw), end_span),
            file: None,
        })
    }

    fn fn_item(&mut self) -> Result<FnItem, FerriteError> {
        let kw = self.expect("fn", "fn")?;
        let name = self.expect("ident", "function name")?;
        if self.at("<") {
            return Err(self.err(
                "user generic functions are not supported in Ferrite",
                None,
                "use concrete parameter types instead of `<T>`",
            ));
        }
        self.expect("(", "`(`")?;
        let mut params = Vec::new();
        if !self.at(")") {
            loop {
                let start_col = self.peek(0).col;
                let mut_ = self.eat("mut").is_some();
                let pname = self.expect("ident", "parameter name")?;
                self.expect(":", "`:`")?;
                let pty = self.type_()?;
                params.push(Param {
                    name: pname.val,
                    ty: pty,
                    mut_,
                    line: pname.line,
                    col: pname.col,
                    start_col,
                });
                if self.eat(",").is_none() || self.at(")") {
                    break;
                }
            }
        }
        self.expect(")", "`)`")?;
        let ret = if self.eat("->").is_some() {
            self.type_()?
        } else {
            Type::Unit
        };
        let throws = self.eat("throws").is_some();
        let (body, end_span) = self.block()?;
        Ok(FnItem {
            name: name.val,
            params,
            ret,
            throws,
            body,
            span: Span::join(Self::span_of(&kw), end_span),
            file: None,
        })
    }

    fn struct_item(&mut self) -> Result<StructItem, FerriteError> {
        let kw = self.expect("struct", "struct")?;
        let name = self.expect("ident", "struct name")?;
        if self.at("<") {
            return Err(self.err(
                "user generic structs are not supported in Ferrite",
                None,
                "use concrete field types instead of `<T>`",
            ));
        }
        self.expect("{", "`{`")?;
        let mut fields = Vec::new();
        if !self.at("}") {
            loop {
                let fname = self.expect("ident", "field name")?;
                self.expect(":", "`:`")?;
                let fty = self.type_()?;
                fields.push((fname.val, fty));
                if self.eat(",").is_none() || self.at("}") {
                    break;
                }
            }
        }
        let close = self.expect("}", "`}`")?;
        Ok(StructItem {
            name: name.val,
            fields,
            span: Span::join(Self::span_of(&kw), Self::span_of(&close)),
            file: None,
        })
    }

    fn enum_item(&mut self) -> Result<EnumItem, FerriteError> {
        let kw = self.expect("enum", "enum")?;
        let name = self.expect("ident", "enum name")?;
        if self.at("<") {
            return Err(self.err(
                "user generic enums are not supported in Ferrite",
                None,
                "use concrete variant payload types instead of `<T>`",
            ));
        }
        self.expect("{", "`{`")?;
        let mut variants = Vec::new();
        if !self.at("}") {
            loop {
                let vname = self.expect("ident", "variant name")?;
                let mut payloads = Vec::new();
                if self.eat("(").is_some() {
                    if !self.at(")") {
                        loop {
                            payloads.push(self.type_()?);
                            if self.eat(",").is_none() || self.at(")") {
                                break;
                            }
                        }
                    }
                    self.expect(")", "`)`")?;
                }
                variants.push((vname.val, payloads));
                if self.eat(",").is_none() || self.at("}") {
                    break;
                }
            }
        }
        let close = self.expect("}", "`}`")?;
        Ok(EnumItem {
            name: name.val,
            variants,
            span: Span::join(Self::span_of(&kw), Self::span_of(&close)),
            file: None,
        })
    }

    pub fn type_(&mut self) -> Result<Type, FerriteError> {
        let t = self.expect("ident", "type name")?;
        // Helpful auto-fix for common Rust/Python/JS type-name muscle memory
        if let Some(mapped) = match t.val.as_str() {
            "String" | "str" => Some("Str"),
            "i64" | "i32" | "isize" | "usize" | "int" => Some("Int"),
            "f64" | "f32" | "float" => Some("Float"),
            "bool" => Some("Bool"),
            "Vec" => Some("List"),
            "Option" => Some("Maybe"),
            "HashMap" | "BTreeMap" => Some("Map"),
            "HashSet" | "BTreeSet" => Some("Set"),
            _ => None,
        } {
            return Err(FerriteError::new(
                "E022",
                format!("unknown type `{}` — in Ferrite it is `{}`", t.val, mapped),
                t.line,
                t.col,
            )
            .why("Ferrite uses short canonical type names: Int, Float, Bool, Str, List<T>, Map<K, V>, Set<T>, Maybe<T>")
            .fix(format!("replace `{}` with `{}`", t.val, mapped))
            .rule("§3")
            .with_auto_fix(crate::diagnostics::AutoFix {
                kind: "rename_type".into(),
                description: format!("Replace type `{}` with `{}`", t.val, mapped),
                line: t.line,
                col: t.col,
                end_line: t.line,
                end_col: t.end_col,
                replacement: mapped.into(),
            }));
        }
        match t.val.as_str() {
            "List" | "Maybe" | "Set" | "Arena" | "Handle" | "Channel" => {
                self.expect("<", "`<`")?;
                let inner = self.type_()?;
                self.expect(">", "`>`")?;
                Ok(match t.val.as_str() {
                    "List" => Type::list(inner),
                    "Maybe" => Type::maybe(inner),
                    "Set" => Type::set(inner),
                    "Arena" => Type::arena(inner),
                    "Handle" => Type::handle(inner),
                    "Channel" => Type::channel(inner),
                    _ => unreachable!(),
                })
            }
            "Map" => {
                self.expect("<", "`<`")?;
                let k = self.type_()?;
                self.expect(",", "`,`")?;
                let v = self.type_()?;
                self.expect(">", "`>`")?;
                Ok(Type::map(k, v))
            }
            _ => {
                if self.at("<") {
                    return Err(self.err(
                        format!(
                            "{} takes no type arguments; only List<T>, Map<K, V>, Set<T>, Maybe<T>, Arena<T>, Handle<T> and Channel<T> do",
                            t.val
                        ),
                        None,
                        "",
                    ));
                }
                Ok(match t.val.as_str() {
                    "Int" => Type::Int,
                    "Float" => Type::Float,
                    "Bool" => Type::Bool,
                    "Str" => Type::Str,
                    "Task" => Type::Task,
                    "Json" => Type::Json,
                    "TcpListener" => Type::TcpListener,
                    "TcpStream" => Type::TcpStream,
                    "HttpRes" => Type::HttpRes,
                    _ => Type::User(t.val),
                })
            }
        }
    }

    // ---- statements
    fn block(&mut self) -> Result<(Vec<Stmt>, Span), FerriteError> {
        let open = self.expect("{", "`{`")?;
        let mut stmts = Vec::new();
        while !self.at("}") {
            if self.at("eof") {
                return Err(self.err(
                    "unexpected end of file inside a block",
                    None,
                    "close the block with `}`",
                ));
            }
            stmts.push(self.stmt()?);
        }
        let close = self.expect("}", "`}`")?;
        Ok((
            stmts,
            Span::join(Self::span_of(&open), Self::span_of(&close)),
        ))
    }

    fn looks_like_assign(&self) -> bool {
        if !self.at("ident") {
            return false;
        }
        let mut k = 1usize;
        loop {
            let t = self.peek(k);
            if t.kind == "." {
                if self.peek(k + 1).kind != "ident" {
                    return false;
                }
                k += 2;
            } else if t.kind == "[" {
                let mut depth = 1usize;
                k += 1;
                while depth > 0 {
                    let tk = self.peek(k);
                    if tk.kind == "eof" {
                        return false;
                    }
                    if tk.kind == "[" {
                        depth += 1;
                    } else if tk.kind == "]" {
                        depth -= 1;
                    }
                    k += 1;
                }
            } else {
                return t.kind == "=";
            }
        }
    }

    pub fn stmt(&mut self) -> Result<Stmt, FerriteError> {
        let t = self.peek(0).clone();
        if self.at("let") {
            self.i += 1;
            let mut_ = self.eat("mut").is_some();
            let name = self.expect("ident", "variable name")?;
            let ann = if self.eat(":").is_some() {
                Some(self.type_()?)
            } else {
                None
            };
            self.expect("=", "`=`")?;
            let expr = self.expr(false)?;
            let span = Span::join(Self::span_of(&t), expr.span);
            return Ok(Stmt {
                kind: StmtKind::Let {
                    name: name.val,
                    mut_,
                    ann,
                    expr,
                    name_line: name.line,
                    name_col: name.col,
                },
                span,
            });
        }
        if self.at("if") {
            return self.if_stmt();
        }
        if self.at("while") {
            self.i += 1;
            let cond = self.expr(true)?;
            let (body, end_span) = self.block()?;
            return Ok(Stmt {
                kind: StmtKind::While { cond, body },
                span: Span::join(Self::span_of(&t), end_span),
            });
        }
        if self.at("for") {
            self.i += 1;
            let var = self.expect("ident", "loop variable name")?;
            self.expect("in", "`in`")?;
            let iter = self.expr(true)?;
            let (body, end_span) = self.block()?;
            return Ok(Stmt {
                kind: StmtKind::For {
                    var: var.val,
                    var_line: var.line,
                    var_col: var.col,
                    iter,
                    body,
                },
                span: Span::join(Self::span_of(&t), end_span),
            });
        }
        if self.at("return") {
            self.i += 1;
            let e = if EXPR_START.contains(&self.peek(0).kind.as_str())
                && self.peek(0).line == t.line
            {
                Some(self.expr(false)?)
            } else {
                None
            };
            let span = match &e {
                Some(ex) => Span::join(Self::span_of(&t), ex.span),
                None => Self::span_of(&t),
            };
            return Ok(Stmt {
                kind: StmtKind::Return(e),
                span,
            });
        }
        if self.at("throw") {
            self.i += 1;
            let expr = self.expr(false)?;
            let span = Span::join(Self::span_of(&t), expr.span);
            return Ok(Stmt {
                kind: StmtKind::Throw(expr),
                span,
            });
        }
        if self.at("break") {
            self.i += 1;
            return Ok(Stmt {
                kind: StmtKind::Break,
                span: Self::span_of(&t),
            });
        }
        if self.at("continue") {
            self.i += 1;
            return Ok(Stmt {
                kind: StmtKind::Continue,
                span: Self::span_of(&t),
            });
        }
        if self.looks_like_assign() {
            let target = self.postfix(false)?;
            self.expect("=", "`=`")?;
            let expr = self.expr(false)?;
            let span = Span::join(target.span, expr.span);
            return Ok(Stmt {
                kind: StmtKind::Assign { target, expr },
                span,
            });
        }
        let e = self.expr(false)?;
        if !matches!(
            e.kind,
            ExprKind::Call { .. }
                | ExprKind::Method { .. }
                | ExprKind::Try { .. }
                | ExprKind::Catch { .. }
                | ExprKind::Match { .. }
                | ExprKind::Spawn { .. }
        ) {
            return Err(
                FerriteError::new("E023", "this value is unused", e.span.line, e.span.col)
                    .why("a bare value does nothing as a statement")
                    .fix("use it: `let x = ...`, `return ...`, or `print(...)`")
                    .rule("§7"),
            );
        }
        let span = e.span;
        Ok(Stmt {
            kind: StmtKind::ExprStmt(e),
            span,
        })
    }

    fn if_stmt(&mut self) -> Result<Stmt, FerriteError> {
        let t = self.expect("if", "if")?;
        let cond = self.expr(true)?;
        let (then, mut end_span) = self.block()?;
        let els = if self.eat("else").is_some() {
            if self.at("if") {
                let elif = self.if_stmt()?;
                end_span = elif.span;
                Some(vec![elif])
            } else {
                let (eb, es) = self.block()?;
                end_span = es;
                Some(eb)
            }
        } else {
            None
        };
        Ok(Stmt {
            kind: StmtKind::If { cond, then, els },
            span: Span::join(Self::span_of(&t), end_span),
        })
    }

    // ---- expressions
    pub fn expr(&mut self, no_struct: bool) -> Result<Expr, FerriteError> {
        self.or_expr(no_struct)
    }

    fn or_expr(&mut self, ns: bool) -> Result<Expr, FerriteError> {
        let mut left = self.and_expr(ns)?;
        while self.at("or") {
            let t = self.peek(0).clone();
            self.i += 1;
            let right = self.and_expr(ns)?;
            let span = Span::join(left.span, right.span);
            left = Expr {
                kind: ExprKind::Bin {
                    op: t.val,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn and_expr(&mut self, ns: bool) -> Result<Expr, FerriteError> {
        let mut left = self.cmp_expr(ns)?;
        while self.at("and") {
            let t = self.peek(0).clone();
            self.i += 1;
            let right = self.cmp_expr(ns)?;
            let span = Span::join(left.span, right.span);
            left = Expr {
                kind: ExprKind::Bin {
                    op: t.val,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn cmp_expr(&mut self, ns: bool) -> Result<Expr, FerriteError> {
        let left = self.add_expr(ns)?;
        if matches!(
            self.peek(0).kind.as_str(),
            "==" | "!=" | "<" | "<=" | ">" | ">="
        ) {
            let t = self.peek(0).clone();
            self.i += 1;
            let right = self.add_expr(ns)?;
            if matches!(
                self.peek(0).kind.as_str(),
                "==" | "!=" | "<" | "<=" | ">" | ">="
            ) {
                return Err(self.err(
                    "chained comparison is not allowed",
                    None,
                    "compare two values at a time, join with `and`",
                ));
            }
            let span = Span::new(t.line, t.col, right.span.end_line, right.span.end_col);
            return Ok(Expr {
                kind: ExprKind::Bin {
                    op: t.val,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            });
        }
        Ok(left)
    }

    fn add_expr(&mut self, ns: bool) -> Result<Expr, FerriteError> {
        let mut left = self.mul_expr(ns)?;
        while matches!(self.peek(0).kind.as_str(), "+" | "-") {
            let t = self.peek(0).clone();
            self.i += 1;
            let right = self.mul_expr(ns)?;
            let span = Span::new(t.line, t.col, right.span.end_line, right.span.end_col);
            left = Expr {
                kind: ExprKind::Bin {
                    op: t.val,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn mul_expr(&mut self, ns: bool) -> Result<Expr, FerriteError> {
        let mut left = self.unary_expr(ns)?;
        while matches!(self.peek(0).kind.as_str(), "*" | "/" | "%") {
            let t = self.peek(0).clone();
            self.i += 1;
            let right = self.unary_expr(ns)?;
            let span = Span::new(t.line, t.col, right.span.end_line, right.span.end_col);
            left = Expr {
                kind: ExprKind::Bin {
                    op: t.val,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn unary_expr(&mut self, ns: bool) -> Result<Expr, FerriteError> {
        let t = self.peek(0).clone();
        if t.kind == "not" || t.kind == "-" {
            self.i += 1;
            let e = self.unary_expr(ns)?;
            let span = Span::join(Self::span_of(&t), e.span);
            return Ok(Expr {
                kind: ExprKind::Un {
                    op: t.kind,
                    expr: Box::new(e),
                },
                span,
            });
        }
        if t.kind == "try" {
            self.i += 1;
            let e = self.postfix(false)?;
            if !matches!(e.kind, ExprKind::Call { .. } | ExprKind::Method { .. }) {
                return Err(self.err(
                    "`try` must be followed by a call",
                    Some(&t),
                    "write `try f(...)` or `try x.method(...)`",
                ));
            }
            let kw_span = Self::span_of(&t);
            let span = Span::join(kw_span, e.span);
            return Ok(Expr {
                kind: ExprKind::Try {
                    expr: Box::new(e),
                    kw_span,
                },
                span,
            });
        }
        if t.kind == "catch" {
            self.i += 1;
            let e = self.postfix(false)?;
            if !matches!(e.kind, ExprKind::Call { .. } | ExprKind::Method { .. }) {
                return Err(self.err(
                    "`catch` must be followed by a call",
                    Some(&t),
                    "write `catch f(...) { e => fallback }`",
                ));
            }
            self.expect("{", "`{`")?;
            let name = self.expect("ident", "error variable name")?;
            self.expect("=>", "`=>`")?;
            let fb = self.expr(false)?;
            let close = self.expect("}", "`}`")?;
            let span = Span::join(Self::span_of(&t), Self::span_of(&close));
            return Ok(Expr {
                kind: ExprKind::Catch {
                    expr: Box::new(e),
                    errname: name.val,
                    err_line: name.line,
                    err_col: name.col,
                    fallback: Box::new(fb),
                },
                span,
            });
        }
        self.postfix(ns)
    }

    fn postfix(&mut self, ns: bool) -> Result<Expr, FerriteError> {
        let recv_start_tok = self.i;
        let mut e = self.primary(ns)?;
        loop {
            let t = self.peek(0).clone();
            if t.kind == "(" {
                self.i += 1;
                let mut args = Vec::new();
                if !self.at(")") {
                    loop {
                        args.push(self.expr(false)?);
                        if self.eat(",").is_none() || self.at(")") {
                            break;
                        }
                    }
                }
                let close = self.expect(")", "`)`")?;
                let span = Span::new(t.line, t.col, close.line, close.end_col);
                e = Expr {
                    kind: ExprKind::Call {
                        callee: Box::new(e),
                        args,
                    },
                    span,
                };
            } else if t.kind == "." {
                let dot_tok_idx = self.i;
                self.i += 1;
                if self.at("not") {
                    let nt = self.peek(0).clone();
                    let mut err = FerriteError::new(
                        "E001",
                        "Ferrite uses prefix `not <expr>`, not `.not()`",
                        nt.line,
                        nt.col,
                    )
                    .why("`not` is a prefix operator, not a method")
                    .fix("write `not <expr>` instead of `<expr>.not()`")
                    .rule("§7");
                    if self.peek(1).kind == "(" && self.peek(2).kind == ")" {
                        let start_tok = &self.toks[recv_start_tok];
                        let close_tok = self.peek(2).clone();
                        if start_tok.line == close_tok.line {
                            let recv_text = self.slice_tokens_range(recv_start_tok, dot_tok_idx);
                            let repl = format!("not {}", recv_text.trim());
                            err = err.with_auto_fix(crate::diagnostics::AutoFix {
                                kind: "rewrite_dot_not".into(),
                                description: format!("Replace `.not()` with `{}`", repl),
                                line: start_tok.line,
                                col: start_tok.col,
                                end_line: close_tok.line,
                                end_col: close_tok.end_col,
                                replacement: repl,
                            });
                        }
                    }
                    return Err(err);
                }
                let name = self.expect("ident", "field or method name")?;
                let name_span = Self::span_of(&name);
                if self.eat("(").is_some() {
                    let mut args = Vec::new();
                    if !self.at(")") {
                        loop {
                            args.push(self.expr(false)?);
                            if self.eat(",").is_none() || self.at(")") {
                                break;
                            }
                        }
                    }
                    let close = self.expect(")", "`)`")?;
                    let span = Span::new(name.line, name.col, close.line, close.end_col);
                    e = Expr {
                        kind: ExprKind::Method {
                            recv: Box::new(e),
                            name: name.val,
                            name_span,
                            args,
                        },
                        span,
                    };
                } else {
                    let span = Span::new(name.line, name.col, name.line, name.end_col);
                    e = Expr {
                        kind: ExprKind::Field {
                            base: Box::new(e),
                            name: name.val,
                            name_span,
                        },
                        span,
                    };
                }
            } else if t.kind == "[" {
                self.i += 1;
                let idx = self.expr(false)?;
                let close = self.expect("]", "`]`")?;
                let span = Span::new(t.line, t.col, close.line, close.end_col);
                e = Expr {
                    kind: ExprKind::Index {
                        base: Box::new(e),
                        index: Box::new(idx),
                    },
                    span,
                };
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self, ns: bool) -> Result<Expr, FerriteError> {
        let t = self.peek(0).clone();
        match t.kind.as_str() {
            "int" => {
                self.i += 1;
                let v = t.val.parse::<i64>().map_err(|_| {
                    self.err(
                        format!("integer literal `{}` overflows Int (64-bit)", t.val),
                        Some(&t),
                        "use a value within 64-bit signed integer range",
                    )
                })?;
                Ok(Expr {
                    kind: ExprKind::Int(v),
                    span: Self::span_of(&t),
                })
            }
            "float" => {
                self.i += 1;
                Ok(Expr {
                    kind: ExprKind::Float(t.val.clone()),
                    span: Self::span_of(&t),
                })
            }
            "str" => {
                self.i += 1;
                Ok(Expr {
                    kind: ExprKind::Str(t.val.clone()),
                    span: Self::span_of(&t),
                })
            }
            "true" | "false" => {
                self.i += 1;
                Ok(Expr {
                    kind: ExprKind::Bool(t.kind == "true"),
                    span: Self::span_of(&t),
                })
            }
            "(" => {
                self.i += 1;
                let e = self.expr(false)?;
                let close = self.expect(")", "`)`")?;
                Ok(Expr {
                    kind: e.kind,
                    span: Span::join(Self::span_of(&t), Self::span_of(&close)),
                })
            }
            "[" => {
                self.i += 1;
                let mut elems = Vec::new();
                if !self.at("]") {
                    loop {
                        elems.push(self.expr(false)?);
                        if self.eat(",").is_none() || self.at("]") {
                            break;
                        }
                    }
                }
                let close = self.expect("]", "`]`")?;
                Ok(Expr {
                    kind: ExprKind::ListLit(elems),
                    span: Span::join(Self::span_of(&t), Self::span_of(&close)),
                })
            }
            "match" => {
                self.i += 1;
                let subject = self.expr(true)?;
                self.expect("{", "`{`")?;
                let mut arms = Vec::new();
                if !self.at("}") {
                    loop {
                        arms.push(self.arm()?);
                        if self.eat(",").is_none() || self.at("}") {
                            break;
                        }
                    }
                }
                let close = self.expect("}", "`}`")?;
                Ok(Expr {
                    kind: ExprKind::Match {
                        subject: Box::new(subject),
                        arms,
                    },
                    span: Span::join(Self::span_of(&t), Self::span_of(&close)),
                })
            }
            "spawn" => {
                self.i += 1;
                let (body, end_span) = self.block()?;
                Ok(Expr {
                    kind: ExprKind::Spawn { body },
                    span: Span::join(Self::span_of(&t), end_span),
                })
            }
            "ident" => {
                self.i += 1;
                if matches!(
                    t.val.as_str(),
                    "List" | "Maybe" | "Map" | "Set" | "Arena" | "Channel"
                ) && self.at("<")
                {
                    self.i += 1;
                    let ty = if t.val == "Map" {
                        let k = self.type_()?;
                        self.expect(",", "`,`")?;
                        let v = self.type_()?;
                        self.expect(">", "`>`")?;
                        Type::map(k, v)
                    } else {
                        let inner = self.type_()?;
                        self.expect(">", "`>`")?;
                        match t.val.as_str() {
                            "List" => Type::list(inner),
                            "Maybe" => Type::maybe(inner),
                            "Set" => Type::set(inner),
                            "Arena" => Type::arena(inner),
                            "Channel" => Type::channel(inner),
                            _ => unreachable!(),
                        }
                    };
                    if self.at("{") && matches!(ty, Type::List(_) | Type::Set(_)) {
                        // Detect common C++/C# brace initializer slip-up: `List<T> { a, b }` or `Set<T> { a, b }`
                        let open = self.peek(0).clone();
                        let mut depth = 0usize;
                        let mut j = 0usize;
                        let mut close_tok = None;
                        while self.peek(j).kind != "eof" {
                            let tk = self.peek(j);
                            if tk.kind == "{" {
                                depth += 1;
                            } else if tk.kind == "}" {
                                depth -= 1;
                                if depth == 0 {
                                    close_tok = Some(tk.clone());
                                    break;
                                }
                            }
                            j += 1;
                        }
                        let mut err = FerriteError::new(
                            "E001",
                            format!(
                                "list/set literals use `[...]` (or `{}()` when empty), not `{} {{ ... }}`",
                                ty.tstr(),
                                ty.tstr()
                            ),
                            open.line,
                            open.col,
                        )
                        .why("collections do not use `{ ... }` initializers in Ferrite")
                        .fix(if matches!(ty, Type::List(_)) {
                            "write `[a, b, c]` for a non-empty list, or `List<T>()` for an empty list"
                        } else {
                            "write `Set<T>([a, b, c])` or `Set<T>()`"
                        })
                        .rule("§3");
                        if let Some(cl) = close_tok {
                            if open.line == cl.line {
                                let inner_str = self.slice_tokens_range(self.i + 1, self.i + j);
                                let repl = if inner_str.trim().is_empty() {
                                    format!("{}()", ty.tstr())
                                } else if matches!(ty, Type::List(_)) {
                                    format!("[{}]", inner_str.trim())
                                } else {
                                    format!("{}([{}])", ty.tstr(), inner_str.trim())
                                };
                                err = err.with_auto_fix(crate::diagnostics::AutoFix {
                                    kind: "fix_collection_braces".into(),
                                    description: format!(
                                        "Replace `{} {{ ... }}` with `{}`",
                                        ty.tstr(),
                                        repl
                                    ),
                                    line: t.line,
                                    col: t.col,
                                    end_line: cl.line,
                                    end_col: cl.end_col,
                                    replacement: repl,
                                });
                            }
                        }
                        return Err(err);
                    }
                    self.expect("(", "`(`")?;
                    let init = if !self.at(")") && matches!(ty, Type::List(_) | Type::Set(_)) {
                        Some(Box::new(self.expr(false)?))
                    } else {
                        None
                    };
                    let close = self.expect(")", "`)`")?;
                    return Ok(Expr {
                        kind: ExprKind::Ctor { ty, init },
                        span: Span::join(Self::span_of(&t), Self::span_of(&close)),
                    });
                }
                if self.at("{") && !ns {
                    self.i += 1;
                    let mut fields = Vec::new();
                    if !self.at("}") {
                        loop {
                            let fname = self.expect("ident", "field name")?;
                            self.expect(":", "`:`")?;
                            let fexpr = self.expr(false)?;
                            fields.push((fname.val, fexpr, fname.line, fname.col));
                            if self.eat(",").is_none() || self.at("}") {
                                break;
                            }
                        }
                    }
                    let close = self.expect("}", "`}`")?;
                    return Ok(Expr {
                        kind: ExprKind::StructLit {
                            name: t.val.clone(),
                            fields,
                        },
                        span: Span::join(Self::span_of(&t), Self::span_of(&close)),
                    });
                }
                Ok(Expr {
                    kind: ExprKind::Ident(t.val.clone()),
                    span: Self::span_of(&t),
                })
            }
            _ => {
                let found = if t.val.is_empty() { &t.kind } else { &t.val };
                Err(self.err(
                    format!("expected a value, found {:?}", found),
                    Some(&t),
                    "values: literals, names, calls, [lists], match, (expr)",
                ))
            }
        }
    }

    fn arm(&mut self) -> Result<(MatchPat, MatchBody), FerriteError> {
        let t = self.peek(0).clone();
        if t.kind == "ident" && t.val == "_" {
            self.i += 1;
            self.expect("=>", "`=>`")?;
            let body = if self.at("{") {
                MatchBody::Block(self.block()?.0)
            } else {
                MatchBody::Expr(self.expr(false)?)
            };
            return Ok((
                MatchPat::Wild {
                    line: t.line,
                    col: t.col,
                },
                body,
            ));
        }
        let ename = self.expect("ident", "enum name (pattern is Enum.Variant)")?;
        self.expect(".", "`.`")?;
        let vname = self.expect("ident", "variant name")?;
        let mut binds = Vec::new();
        if self.eat("(").is_some() {
            if !self.at(")") {
                loop {
                    let b = self.expect("ident", "payload binding name")?;
                    binds.push((b.val, b.line, b.col));
                    if self.eat(",").is_none() || self.at(")") {
                        break;
                    }
                }
            }
            self.expect(")", "`)`")?;
        }
        self.expect("=>", "`=>`")?;
        let body = if self.at("{") {
            MatchBody::Block(self.block()?.0)
        } else {
            MatchBody::Expr(self.expr(false)?)
        };
        Ok((
            MatchPat::Variant {
                enum_name: ename.val,
                variant: vname.val,
                binds,
                line: t.line,
                col: t.col,
            },
            body,
        ))
    }
}
