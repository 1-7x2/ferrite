use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diagnostics::{close_matches, similarity, suggest, AutoFix, FerriteError, VERSION};
use crate::runtime::RuntimeNeeds;
use crate::types::{builtin_ctor, rust_str, Type, RESERVED_BUILTINS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileMode {
    Program,
    TestRunner,
}

#[derive(Debug, Clone)]
pub struct SymbolHover {
    pub line: usize,
    pub col: usize,
    pub end_col: usize,
    pub label: String,
}

#[derive(Debug, Default, Clone)]
pub struct CheckMetadata {
    pub hovers: Vec<SymbolHover>,
    pub fn_sigs: HashMap<String, String>,
    pub struct_fields: HashMap<String, Vec<(String, Type)>>,
    pub enum_variants: HashMap<String, Vec<(String, Vec<Type>)>>,
    pub locals_by_line: HashMap<String, Type>,
}

type MoveSnap = (
    usize,
    String,
    bool,
    Option<usize>,
    Option<usize>,
    Option<usize>,
);

#[derive(Debug, Clone)]
struct Binding {
    ty: Type,
    mut_: bool,
    line: usize,
    decl_col: usize,
    is_param: bool,
    moved: bool,
    moved_line: Option<usize>,
    moved_end_line: Option<usize>,
    moved_end_col: Option<usize>,
}

#[derive(Debug, Clone)]
enum TopItem {
    Fn(FnItem),
    Struct(StructItem),
    Enum(EnumItem),
}

pub struct Checker {
    items_order: Vec<String>,
    items: HashMap<String, TopItem>,
    tests: Vec<TestItem>,
    scopes: Vec<HashMap<String, Binding>>,
    cur_ret: Type,
    cur_throws: bool,
    allow_throws: bool,
    last_call_threw: bool,
    loop_depth: usize,
    in_spawn: bool,
    spawn_outer_scopes: Option<usize>,
    spawn_captures: Vec<(usize, String)>,
    cur_file: Option<String>,
    runtime: RuntimeNeeds,
    pub meta: CheckMetadata,
}

impl Checker {
    pub fn new(raw_items: Vec<Item>) -> Result<Self, FerriteError> {
        let mut items_order = Vec::new();
        let mut items: HashMap<String, TopItem> = HashMap::new();
        let mut tests = Vec::new();
        let mut meta = CheckMetadata::default();

        for it in raw_items {
            match it {
                Item::Import(_) => {}
                Item::Test(t) => tests.push(t),
                Item::Fn(f) => {
                    Self::register_item(
                        &mut items_order,
                        &mut items,
                        &f.name,
                        f.span.line,
                        f.span.col,
                        f.file.as_deref(),
                        TopItem::Fn(f.clone()),
                    )?;
                    let sig = format!(
                        "fn {}({}){}{}",
                        f.name,
                        f.params
                            .iter()
                            .map(|p| format!(
                                "{}{}: {}",
                                if p.mut_ { "mut " } else { "" },
                                p.name,
                                p.ty.tstr()
                            ))
                            .collect::<Vec<_>>()
                            .join(", "),
                        if f.ret == Type::Unit {
                            String::new()
                        } else {
                            format!(" -> {}", f.ret.tstr())
                        },
                        if f.throws { " throws" } else { "" }
                    );
                    meta.fn_sigs.insert(f.name, sig);
                }
                Item::Struct(s) => {
                    Self::register_item(
                        &mut items_order,
                        &mut items,
                        &s.name,
                        s.span.line,
                        s.span.col,
                        s.file.as_deref(),
                        TopItem::Struct(s.clone()),
                    )?;
                    meta.struct_fields.insert(s.name, s.fields);
                }
                Item::Enum(e) => {
                    Self::register_item(
                        &mut items_order,
                        &mut items,
                        &e.name,
                        e.span.line,
                        e.span.col,
                        e.file.as_deref(),
                        TopItem::Enum(e.clone()),
                    )?;
                    meta.enum_variants.insert(e.name, e.variants);
                }
            }
        }

        Ok(Self {
            items_order,
            items,
            tests,
            scopes: vec![HashMap::new()],
            cur_ret: Type::Unit,
            cur_throws: false,
            allow_throws: false,
            last_call_threw: false,
            loop_depth: 0,
            in_spawn: false,
            spawn_outer_scopes: None,
            spawn_captures: Vec::new(),
            cur_file: None,
            runtime: RuntimeNeeds::default(),
            meta,
        })
    }

    fn register_item(
        order: &mut Vec<String>,
        items: &mut HashMap<String, TopItem>,
        name: &str,
        line: usize,
        col: usize,
        file: Option<&str>,
        item: TopItem,
    ) -> Result<(), FerriteError> {
        if name.starts_with("__") {
            let mut err = FerriteError::new("E002", format!("`{}` is reserved", name), line, col)
                .why("names starting with `__` belong to the compiler")
                .fix("pick a name without a leading `__`")
                .rule("§2");
            if let Some(f) = file {
                err = err.with_file(f);
            }
            return Err(err);
        }
        if items.contains_key(name) || RESERVED_BUILTINS.contains(&name) {
            let mut err =
                FerriteError::new("E006", format!("`{}` is defined twice", name), line, col)
                    .why("every name is unique; shadowing is not allowed")
                    .fix(format!("rename one of the `{}` definitions", name))
                    .rule("§4");
            if let Some(f) = file {
                err = err.with_file(f);
            }
            return Err(err);
        }
        order.push(name.to_string());
        items.insert(name.to_string(), item);
        Ok(())
    }

    fn attach_file(&self, err: FerriteError) -> FerriteError {
        if err.file.is_none() {
            if let Some(f) = &self.cur_file {
                return err.with_file(f.clone());
            }
        }
        err
    }

    fn record_hover(&mut self, span: Span, label: String) {
        if self.cur_file.is_none() && span.line == span.end_line {
            self.meta.hovers.push(SymbolHover {
                line: span.line,
                col: span.col,
                end_col: span.end_col,
                label,
            });
        }
    }

    // ---- scope & ownership helpers
    fn visible_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        for sc in &self.scopes {
            for k in sc.keys() {
                out.push(k.clone());
            }
        }
        out
    }

    fn define(
        &mut self,
        name: &str,
        binding: Binding,
        line: usize,
        col: usize,
    ) -> Result<(), FerriteError> {
        if name.starts_with("__") {
            return Err(self.attach_file(
                FerriteError::new("E002", format!("`{}` is reserved", name), line, col)
                    .why("names starting with `__` belong to the compiler")
                    .fix("pick a name without a leading `__`")
                    .rule("§2"),
            ));
        }
        let exists_in_scope = self.scopes.iter().any(|sc| sc.contains_key(name));
        if exists_in_scope || self.items.contains_key(name) || RESERVED_BUILTINS.contains(&name) {
            return Err(self.attach_file(
                FerriteError::new("E006", format!("`{}` is already defined", name), line, col)
                    .why("shadowing is not allowed; one name, one meaning")
                    .fix(format!("pick a different name, e.g. `{}_2`", name))
                    .rule("§4"),
            ));
        }
        if self.cur_file.is_none() {
            self.meta
                .locals_by_line
                .insert(name.to_string(), binding.ty.clone());
            self.meta.hovers.push(SymbolHover {
                line,
                col,
                end_col: col + name.len(),
                label: format!(
                    "{}{}: {}",
                    if binding.mut_ { "mut " } else { "" },
                    name,
                    binding.ty.tstr()
                ),
            });
        }
        self.scopes
            .last_mut()
            .unwrap()
            .insert(name.to_string(), binding);
        Ok(())
    }

    fn lookup(&self, name: &str, span: Span) -> Result<&Binding, FerriteError> {
        for sc in self.scopes.iter().rev() {
            if let Some(b) = sc.get(name) {
                return Ok(b);
            }
        }
        let mut cands = self.visible_names();
        cands.extend(
            self.items
                .iter()
                .filter(|(_, v)| matches!(v, TopItem::Fn(_)))
                .map(|(k, _)| k.clone()),
        );
        cands.extend(
            [
                "print",
                "eprint",
                "range",
                "args",
                "read_line",
                "read_file",
                "write_file",
                "file_exists",
                "env_get",
                "assert",
                "json_parse",
                "json_stringify",
                "tcp_listen",
                "tcp_connect",
                "http_get",
                "http_post",
                "now_ms",
                "sleep_ms",
                "Maybe",
                "Map",
                "Set",
                "Arena",
                "Handle",
                "Channel",
                "Task",
                "Json",
                "TcpListener",
                "TcpStream",
                "HttpRes",
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        let sug = suggest(name, &cands);
        let fix = if sug.is_empty() {
            format!("define it first: `let {} = ...`", name)
        } else {
            sug.trim().to_string()
        };
        Err(self.attach_file(
            FerriteError::new(
                "E011",
                format!("unknown name `{}`", name),
                span.line,
                span.col,
            )
            .why("only names in scope, functions and built-ins can be used")
            .fix(fix)
            .rule("§7"),
        ))
    }

    fn lookup_mut(&mut self, name: &str) -> Option<&mut Binding> {
        for sc in self.scopes.iter_mut().rev() {
            if let Some(b) = sc.get_mut(name) {
                return Some(b);
            }
        }
        None
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn snapshot(&self) -> Vec<MoveSnap> {
        let mut out = Vec::new();
        for (si, sc) in self.scopes.iter().enumerate() {
            for (name, b) in sc {
                out.push((
                    si,
                    name.clone(),
                    b.moved,
                    b.moved_line,
                    b.moved_end_line,
                    b.moved_end_col,
                ));
            }
        }
        out
    }

    fn restore(&mut self, snap: &[MoveSnap]) {
        for (si, name, m, ml, mel, mec) in snap {
            if let Some(sc) = self.scopes.get_mut(*si) {
                if let Some(b) = sc.get_mut(name) {
                    b.moved = *m;
                    b.moved_line = *ml;
                    b.moved_end_line = *mel;
                    b.moved_end_col = *mec;
                }
            }
        }
    }

    fn merge_branch(&mut self, snap: &[MoveSnap]) {
        for (si, name, m, ml, mel, mec) in snap {
            if *m {
                if let Some(sc) = self.scopes.get_mut(*si) {
                    if let Some(b) = sc.get_mut(name) {
                        if !b.moved {
                            b.moved = true;
                            b.moved_line = *ml;
                            b.moved_end_line = *mel;
                            b.moved_end_col = *mec;
                        }
                    }
                }
            }
        }
    }

    fn root_name<'a>(&self, mut node: &'a Expr) -> Option<&'a str> {
        loop {
            match &node.kind {
                ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => node = base,
                ExprKind::Ident(name) => return Some(name.as_str()),
                _ => return None,
            }
        }
    }

    fn use_check(&self, name: &str, span: Span) -> Result<(), FerriteError> {
        if let Ok(b) = self.lookup(name, span) {
            if b.moved {
                let ml = b.moved_line.unwrap_or(1);
                let mut err = FerriteError::new(
                    "E003",
                    format!("`{}` was moved and is used again", name),
                    span.line,
                    span.col,
                )
                .why(format!(
                    "every value has one owner; line {} gave ownership away",
                    ml
                ))
                .fix(format!(
                    "clone at the site that takes ownership (line {}): `{}.clone()`",
                    ml, name
                ))
                .rule("§5 ownership");
                if self.cur_file.is_none() {
                    if let (Some(el), Some(ec)) = (b.moved_end_line, b.moved_end_col) {
                        err = err.with_auto_fix(AutoFix {
                            kind: "insert_clone".into(),
                            description: format!("Insert `.clone()` on line {}", ml),
                            line: el,
                            col: ec,
                            end_line: el,
                            end_col: ec,
                            replacement: ".clone()".into(),
                        });
                    }
                }
                return Err(self.attach_file(err));
            }
        }
        Ok(())
    }

    fn consume(&mut self, node: &Expr, ty: &Type) -> Result<(), FerriteError> {
        if ty.is_copy() {
            return Ok(());
        }
        if matches!(node.kind, ExprKind::Index { .. }) {
            let mut err = FerriteError::new(
                "E027",
                "cannot move a value out of a list by index",
                node.span.line,
                node.span.col,
            )
            .why("lists keep ownership of their elements")
            .fix("copy the element: add `.clone()` after the index, or use `.pop()` for the last element")
            .rule("§5 rule 7");
            if self.cur_file.is_none() {
                err = err.with_auto_fix(AutoFix {
                    kind: "insert_clone".into(),
                    description: "Add `.clone()` after list index".into(),
                    line: node.span.end_line,
                    col: node.span.end_col,
                    end_line: node.span.end_line,
                    end_col: node.span.end_col,
                    replacement: ".clone()".into(),
                });
            }
            return Err(self.attach_file(err));
        }
        if let Some(name) = self.root_name(node).map(|s| s.to_string()) {
            if self.scopes.iter().any(|sc| sc.contains_key(&name)) {
                self.use_check(&name, node.span)?;
                if let Some(b) = self.lookup_mut(&name) {
                    b.moved = true;
                    b.moved_line = Some(node.span.line);
                    b.moved_end_line = Some(node.span.end_line);
                    b.moved_end_col = Some(node.span.end_col);
                }
            }
        }
        Ok(())
    }

    fn note_spawn_use(&mut self, name: &str) {
        if let Some(outer_n) = self.spawn_outer_scopes {
            for (si, sc) in self.scopes.iter().enumerate().rev() {
                if let Some(b) = sc.get(name) {
                    if si < outer_n
                        && !b.ty.is_copy()
                        && !self
                            .spawn_captures
                            .iter()
                            .any(|(s, n)| *s == si && n == name)
                    {
                        self.spawn_captures.push((si, name.to_string()));
                    }
                    break;
                }
            }
        }
    }

    fn mut_check(&mut self, node: &Expr, what: &str) -> Result<(), FerriteError> {
        let Some(name) = self.root_name(node) else {
            return Err(self.attach_file(
                FerriteError::new(
                    "E004",
                    format!("cannot mutate a temporary value ({})", what),
                    node.span.line,
                    node.span.col,
                )
                .fix("store it in a `let mut` binding first")
                .rule("§5 rule 5"),
            ));
        };
        if !self.scopes.iter().any(|sc| sc.contains_key(name)) {
            return Err(self.attach_file(
                FerriteError::new(
                    "E004",
                    format!("cannot mutate a temporary value ({})", what),
                    node.span.line,
                    node.span.col,
                )
                .fix("store it in a `let mut` binding first")
                .rule("§5 rule 5"),
            ));
        }
        self.use_check(name, node.span)?;
        let root_str = name.to_string();
        self.note_spawn_use(&root_str);
        let b = self.lookup(&root_str, node.span)?;
        if !b.mut_ {
            let fix = if b.is_param {
                format!(
                    "make the parameter mutable: `mut {}: {}` in the signature",
                    name,
                    b.ty.tstr()
                )
            } else {
                format!("change line {} to `let mut {} = ...`", b.line, name)
            };
            let mut err = FerriteError::new(
                "E004",
                format!("`{}` is not mutable ({})", name, what),
                node.span.line,
                node.span.col,
            )
            .why("bindings are immutable unless declared `mut`")
            .fix(fix)
            .rule("§5 rule 5");
            if self.cur_file.is_none() {
                err = err.with_auto_fix(AutoFix {
                    kind: "add_mut".into(),
                    description: format!("Make `{}` mutable on line {}", name, b.line),
                    line: b.line,
                    col: b.decl_col,
                    end_line: b.line,
                    end_col: b.decl_col,
                    replacement: "mut ".into(),
                });
            }
            return Err(self.attach_file(err));
        }
        Ok(())
    }

    fn validate_type(&mut self, t: &Type, span: Span) -> Result<(), FerriteError> {
        match t {
            Type::List(inner) | Type::Maybe(inner) => self.validate_type(inner, span),
            Type::Arena(inner) | Type::Handle(inner) => {
                self.runtime.arena = true;
                self.validate_type(inner, span)
            }
            Type::Channel(inner) => {
                self.runtime.concurrency = true;
                self.validate_type(inner, span)
            }
            Type::Task => {
                self.runtime.concurrency = true;
                Ok(())
            }
            Type::Json => {
                self.runtime.json = true;
                Ok(())
            }
            Type::TcpListener | Type::TcpStream => {
                self.runtime.net = true;
                Ok(())
            }
            Type::HttpRes => {
                self.runtime.http = true;
                Ok(())
            }
            Type::Set(inner) => {
                self.validate_type(inner, span)?;
                if !inner.is_ordered_key() {
                    let hint = if **inner == Type::Float {
                        "convert Float with `.to_str()` and use Set<Str>"
                    } else {
                        "use Int, Str, Bool or Handle<T> as the Set element type"
                    };
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E032",
                            format!(
                                "Set element type must be Int, Str, Bool or Handle<T>, got {}",
                                inner.tstr()
                            ),
                            span.line,
                            span.col,
                        )
                        .why("set elements must be ordered values so iteration is deterministic")
                        .fix(hint)
                        .rule("§3"),
                    ));
                }
                Ok(())
            }
            Type::Map(k, v) => {
                self.validate_type(k, span)?;
                self.validate_type(v, span)?;
                if !k.is_ordered_key() {
                    let hint = if **k == Type::Float {
                        "convert it with `.to_str()` and use Str keys"
                    } else {
                        "use Int, Str, Bool or Handle<T> as the key type"
                    };
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E032",
                            format!("Map key type must be Int, Str or Bool, got {}", k.tstr()),
                            span.line,
                            span.col,
                        )
                        .why("map keys must be ordered scalar values so iteration is deterministic")
                        .fix(hint)
                        .rule("§3"),
                    ));
                }
                Ok(())
            }
            Type::User(name) => {
                let ok = self
                    .items
                    .get(name)
                    .map(|it| !matches!(it, TopItem::Fn(_)))
                    .unwrap_or(false);
                if !ok {
                    let cands: Vec<String> = self
                        .items
                        .iter()
                        .filter(|(_, v)| !matches!(v, TopItem::Fn(_)))
                        .map(|(k, _)| k.clone())
                        .collect();
                    let sug = suggest(name, &cands);
                    let fix = if sug.is_empty() {
                        "define it with `struct` or `enum`, or use Int/Float/Bool/Str/List<T>/Map<K, V>/Set<T>/Maybe<T>/Arena<T>/Handle<T>".into()
                    } else {
                        sug.trim().to_string()
                    };
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E022",
                            format!("unknown type `{}`", name),
                            span.line,
                            span.col,
                        )
                        .fix(fix)
                        .rule("§3"),
                    ));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    // ---- program entry
    pub fn run(&mut self, mode: CompileMode) -> Result<String, FerriteError> {
        if mode == CompileMode::Program {
            let main = self.items.get("main").cloned();
            match main {
                Some(TopItem::Fn(m)) => {
                    if !m.params.is_empty() {
                        return Err(FerriteError::new(
                            "E019",
                            "`main` must take no arguments",
                            m.span.line,
                            m.span.col,
                        )
                        .fix("fn main() { ... }")
                        .rule("§4"));
                    }
                    if m.ret != Type::Unit {
                        return Err(FerriteError::new(
                            "E019",
                            "`main` must not return a value",
                            m.span.line,
                            m.span.col,
                        )
                        .fix("remove the `-> ...` from main (it may still `throws`)")
                        .rule("§4"));
                    }
                }
                _ => {
                    return Err(FerriteError::new("E019", "no `main` function", 1, 1)
                        .why("every program starts at main")
                        .fix("add: fn main() { ... }")
                        .rule("§4"));
                }
            }
        }

        let mut out = Vec::new();
        let order = self.items_order.clone();

        for name in &order {
            let it = self.items.get(name).unwrap().clone();
            match it {
                TopItem::Struct(s) => {
                    self.cur_file = s.file.clone();
                    for (_, t) in &s.fields {
                        self.validate_type(t, s.span)?;
                    }
                    let body = s
                        .fields
                        .iter()
                        .map(|(f, t)| format!("    {}: {},", f, t.rtype()))
                        .collect::<Vec<_>>()
                        .join("\n");
                    out.push(format!(
                        "#[derive(Clone, PartialEq)]\nstruct {} {{\n{}\n}}",
                        s.name, body
                    ));
                }
                TopItem::Enum(e) => {
                    self.cur_file = e.file.clone();
                    for (_, ps) in &e.variants {
                        for t in ps {
                            self.validate_type(t, e.span)?;
                        }
                    }
                    let vs = e
                        .variants
                        .iter()
                        .map(|(v, ps)| {
                            if ps.is_empty() {
                                format!("    {},", v)
                            } else {
                                format!(
                                    "    {}({}),",
                                    v,
                                    ps.iter().map(|t| t.rtype()).collect::<Vec<_>>().join(", ")
                                )
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    out.push(format!(
                        "#[derive(Clone, PartialEq)]\nenum {} {{\n{}\n}}",
                        e.name, vs
                    ));
                }
                TopItem::Fn(_) => {}
            }
        }

        for name in &order {
            let it = self.items.get(name).unwrap().clone();
            if let TopItem::Fn(f) = it {
                if mode == CompileMode::TestRunner && f.name == "main" {
                    // Still type-check main in test mode, just emit it as __ferrite_user_main
                    let code = self.check_fn(&f, Some("__ferrite_user_main"))?;
                    out.push(code);
                } else {
                    let code = self.check_fn(&f, None)?;
                    out.push(code);
                }
            }
        }

        // Always type-check all `test "..." { ... }` blocks!
        let tests = self.tests.clone();
        let mut test_fns = Vec::new();
        for (idx, t) in tests.iter().enumerate() {
            let fn_name = format!("__ferrite_test_{}", idx);
            let code = self.check_test(t, &fn_name)?;
            if mode == CompileMode::TestRunner {
                out.push(code);
                test_fns.push((t.name.clone(), fn_name));
            }
        }

        if mode == CompileMode::TestRunner {
            let mut runner = String::from(
                "fn main() {\n    let mut __passed = 0i64;\n    let mut __failed = 0i64;\n",
            );
            for (tname, fn_name) in &test_fns {
                runner.push_str(&format!(
                    "    match {}() {{\n        Ok(()) => {{ println!(\"PASS  {{}}\", {}); __passed += 1; }}\n        Err(__e) => {{ println!(\"FAIL  {{}}: {{}}\", {}, __e); __failed += 1; }}\n    }}\n",
                    fn_name,
                    rust_str(tname),
                    rust_str(tname)
                ));
            }
            runner.push_str("    println!(\"{} passed, {} failed\", __passed, __failed);\n");
            runner.push_str("    if __failed > 0 { std::process::exit(1); }\n}");
            out.push(runner);
        }

        let mut header = format!(
            "// Generated by Ferrite v{} from the .fer source. Do not edit.\n#![allow(warnings)]\n",
            VERSION
        );
        let rt = self.runtime.emit();
        if !rt.is_empty() {
            header.push('\n');
            header.push_str(&rt);
        }
        Ok(format!("{}{}\n", header, out.join("\n\n")))
    }

    fn check_fn(&mut self, f: &FnItem, rename: Option<&str>) -> Result<String, FerriteError> {
        self.cur_file = f.file.clone();
        self.scopes = vec![HashMap::new()];
        self.cur_ret = f.ret.clone();
        self.cur_throws = f.throws;
        self.allow_throws = false;
        self.loop_depth = 0;

        self.validate_type(&f.ret, f.span)?;
        let mut params_r = Vec::new();
        for p in &f.params {
            self.validate_type(&p.ty, f.span)?;
            self.define(
                &p.name,
                Binding {
                    ty: p.ty.clone(),
                    mut_: p.mut_,
                    line: p.line,
                    decl_col: p.start_col,
                    is_param: true,
                    moved: false,
                    moved_line: None,
                    moved_end_line: None,
                    moved_end_col: None,
                },
                p.line,
                p.col,
            )?;
            params_r.push(format!(
                "{}{}: {}",
                if p.mut_ { "mut " } else { "" },
                p.name,
                p.ty.rtype()
            ));
        }

        let mut body = self.stmts(&f.body, 1)?;
        if f.throws && f.ret == Type::Unit && !self.always_returns(&f.body) {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str("    return Ok(());");
        }
        if f.ret != Type::Unit && !self.always_returns(&f.body) {
            let mut err = FerriteError::new(
                "E015",
                format!("`{}` can finish without returning a value", f.name),
                f.span.line,
                f.span.col,
            )
            .why(format!(
                "it promises `-> {}` but some path has no return",
                f.ret.tstr()
            ))
            .fix("end every path with `return <value>` (an if/else must return in both branches)")
            .rule("§4");
            // Auto-fix Rust-style tail `match` without `return`
            if self.cur_file.is_none() {
                if let Some(last) = f.body.last() {
                    if matches!(
                        last.kind,
                        StmtKind::ExprStmt(Expr {
                            kind: ExprKind::Match { .. },
                            ..
                        })
                    ) {
                        err = err
                            .fix(format!(
                                "add `return ` before `match` on line {}",
                                last.span.line
                            ))
                            .with_auto_fix(AutoFix {
                                kind: "insert_return".into(),
                                description: format!(
                                    "Insert `return ` before `match` on line {}",
                                    last.span.line
                                ),
                                line: last.span.line,
                                col: last.span.col,
                                end_line: last.span.line,
                                end_col: last.span.col,
                                replacement: "return ".into(),
                            });
                    }
                }
            }
            return Err(self.attach_file(err));
        }
        let ret_r = if f.throws {
            format!("Result<{}, String>", f.ret.rtype())
        } else {
            f.ret.rtype()
        };
        let ret_s = if f.ret == Type::Unit && !f.throws {
            String::new()
        } else {
            format!(" -> {}", ret_r)
        };
        let emitted_name = rename.unwrap_or(&f.name);
        Ok(format!(
            "fn {}({}){} {{\n{}\n}}",
            emitted_name,
            params_r.join(", "),
            ret_s,
            body
        ))
    }

    fn check_test(&mut self, t: &TestItem, fn_name: &str) -> Result<String, FerriteError> {
        self.cur_file = t.file.clone();
        self.scopes = vec![HashMap::new()];
        self.cur_ret = Type::Unit;
        self.cur_throws = true;
        self.allow_throws = false;
        self.loop_depth = 0;

        let mut body = self.stmts(&t.body, 1)?;
        if !self.always_returns(&t.body) {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str("    return Ok(());");
        }
        Ok(format!(
            "fn {}() -> Result<(), String> {{\n{}\n}}",
            fn_name, body
        ))
    }

    fn always_returns(&self, stmts: &[Stmt]) -> bool {
        let Some(last) = stmts.last() else {
            return false;
        };
        match &last.kind {
            StmtKind::Return(_) | StmtKind::Throw(_) => true,
            StmtKind::If {
                then, els: Some(e), ..
            } => self.always_returns(then) && self.always_returns(e),
            _ => false,
        }
    }

    // ---- statements
    fn stmts(&mut self, stmts: &[Stmt], indent: usize) -> Result<String, FerriteError> {
        let mut lines = Vec::with_capacity(stmts.len());
        for s in stmts {
            lines.push(self.stmt(s, indent)?);
        }
        Ok(lines.join("\n"))
    }

    fn stmt(&mut self, s: &Stmt, indent: usize) -> Result<String, FerriteError> {
        let pad = "    ".repeat(indent);
        match &s.kind {
            StmtKind::Let {
                name,
                mut_,
                ann,
                expr,
                name_line,
                name_col,
            } => {
                let (mut ty, mut code) = if let Some(ann_ty) = ann {
                    self.validate_type(ann_ty, s.span)?;
                    if let (Type::List(elem), ExprKind::ListLit(elems)) = (ann_ty, &expr.kind) {
                        if elems.is_empty() {
                            (ann_ty.clone(), format!("Vec::<{}>::new()", elem.rtype()))
                        } else {
                            let (t, c) = self.expr(expr)?;
                            let t = self.expect_type(
                                &t,
                                ann_ty,
                                expr.span,
                                &format!("`{}` is annotated {}", name, ann_ty.tstr()),
                            )?;
                            (t, c)
                        }
                    } else {
                        let (t, c) = self.expr(expr)?;
                        let t = self.expect_type(
                            &t,
                            ann_ty,
                            expr.span,
                            &format!("`{}` is annotated {}", name, ann_ty.tstr()),
                        )?;
                        (t, c)
                    }
                } else {
                    self.expr(expr)?
                };
                ty = self.concrete(ty, expr.span)?;
                self.consume(expr, &ty)?;
                self.define(
                    name,
                    Binding {
                        ty: ty.clone(),
                        mut_: *mut_,
                        line: *name_line,
                        decl_col: *name_col,
                        is_param: false,
                        moved: false,
                        moved_line: None,
                        moved_end_line: None,
                        moved_end_col: None,
                    },
                    *name_line,
                    *name_col,
                )?;
                if code == "None" {
                    if let Type::Maybe(inner) = &ty {
                        code = format!("None::<{}>", inner.rtype());
                    }
                }
                Ok(format!(
                    "{}let {}{}: {} = ({});",
                    pad,
                    if *mut_ { "mut " } else { "" },
                    name,
                    ty.rtype(),
                    code
                ))
            }
            StmtKind::Assign { target, expr } => {
                let (ty, code) = self.expr(expr)?;
                self.consume(expr, &ty)?;
                match &target.kind {
                    ExprKind::Ident(name) => {
                        let b = self.lookup(name, target.span)?.clone();
                        self.note_spawn_use(name);
                        if !b.mut_ {
                            let fix = if b.is_param {
                                format!(
                                    "make the parameter mutable: `mut {}: {}`",
                                    name,
                                    b.ty.tstr()
                                )
                            } else {
                                format!("change line {} to `let mut {} = ...`", b.line, name)
                            };
                            let mut err = FerriteError::new(
                                "E004",
                                format!("`{}` is not mutable", name),
                                target.span.line,
                                target.span.col,
                            )
                            .why("bindings are immutable unless declared `mut`")
                            .fix(fix)
                            .rule("§5 rule 5");
                            if self.cur_file.is_none() {
                                err = err.with_auto_fix(AutoFix {
                                    kind: "add_mut".into(),
                                    description: format!(
                                        "Make `{}` mutable on line {}",
                                        name, b.line
                                    ),
                                    line: b.line,
                                    col: b.decl_col,
                                    end_line: b.line,
                                    end_col: b.decl_col,
                                    replacement: "mut ".into(),
                                });
                            }
                            return Err(self.attach_file(err));
                        }
                        self.expect_type(
                            &ty,
                            &b.ty,
                            expr.span,
                            &format!("`{}` holds {}", name, b.ty.tstr()),
                        )?;
                        if let Some(bm) = self.lookup_mut(name) {
                            bm.moved = false;
                            bm.moved_line = None;
                            bm.moved_end_line = None;
                            bm.moved_end_col = None;
                        }
                        Ok(format!("{}{} = ({});", pad, name, code))
                    }
                    ExprKind::Field { name, .. } => {
                        let (tty, tcode) = self.expr(target)?;
                        self.mut_check(target, "field assignment")?;
                        self.expect_type(
                            &ty,
                            &tty,
                            expr.span,
                            &format!("field `{}` holds {}", name, tty.tstr()),
                        )?;
                        Ok(format!("{}{} = ({});", pad, tcode, code))
                    }
                    ExprKind::Index { .. } => {
                        let (tty, tcode) = self.expr(target)?;
                        self.mut_check(target, "index assignment")?;
                        self.expect_type(
                            &ty,
                            &tty,
                            expr.span,
                            &format!("the list elements are {}", tty.tstr()),
                        )?;
                        Ok(format!("{}{} = ({});", pad, tcode, code))
                    }
                    _ => Err(self.attach_file(
                        FerriteError::new(
                            "E001",
                            "invalid assignment target",
                            target.span.line,
                            target.span.col,
                        )
                        .fix("assign to a name, a field `p.f`, or an index `xs[i]`"),
                    )),
                }
            }
            StmtKind::ExprStmt(e) => {
                let (_, code) = self.expr(e)?;
                Ok(format!("{}{};", pad, code))
            }
            StmtKind::If { cond, then, els } => {
                let (cty, ccode) = self.expr(cond)?;
                if cty != Type::Bool {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E016",
                            format!("condition is {}, not Bool", cty.tstr()),
                            cond.span.line,
                            cond.span.col,
                        )
                        .why("there is no truthiness; conditions must be Bool")
                        .fix("compare explicitly, e.g. `n != 0` or `s.len() > 0`")
                        .rule("§7"),
                    ));
                }
                let snap = self.snapshot();
                self.push_scope();
                let then_code = self.stmts(then, indent + 1)?;
                self.pop_scope();
                let then_moves = self.snapshot();
                self.restore(&snap);
                let mut els_code = String::new();
                if let Some(el_stmts) = els {
                    self.push_scope();
                    if el_stmts.len() == 1 && matches!(el_stmts[0].kind, StmtKind::If { .. }) {
                        els_code =
                            format!(" else {}", self.stmt(&el_stmts[0], indent)?.trim_start());
                    } else {
                        els_code =
                            format!(" else {{\n{}\n{}}}", self.stmts(el_stmts, indent + 1)?, pad);
                    }
                    self.pop_scope();
                }
                self.merge_branch(&then_moves);
                Ok(format!(
                    "{}if ({}) {{\n{}\n{}}}{}",
                    pad, ccode, then_code, pad, els_code
                ))
            }
            StmtKind::While { cond, body } => {
                let snap = self.snapshot();
                let (cty, ccode) = self.expr(cond)?;
                if cty != Type::Bool {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E016",
                            format!("condition is {}, not Bool", cty.tstr()),
                            cond.span.line,
                            cond.span.col,
                        )
                        .why("there is no truthiness; conditions must be Bool")
                        .fix("compare explicitly, e.g. `n != 0`")
                        .rule("§7"),
                    ));
                }
                self.loop_depth += 1;
                self.push_scope();
                let body_code = self.stmts(body, indent + 1)?;
                self.pop_scope();
                self.loop_depth -= 1;
                self.loop_move_check(&snap, s.span)?;
                self.restore(&snap);
                Ok(format!(
                    "{}while ({}) {{\n{}\n{}}}",
                    pad, ccode, body_code, pad
                ))
            }
            StmtKind::For {
                var,
                var_line,
                var_col,
                iter,
                body,
            } => {
                let (var_ty, iter_code) = if let ExprKind::Call { callee, args } = &iter.kind {
                    if matches!(&callee.kind, ExprKind::Ident(n) if n == "range") {
                        if args.len() != 2 {
                            return Err(self.attach_file(
                                FerriteError::new(
                                    "E013",
                                    "range takes 2 arguments",
                                    iter.span.line,
                                    iter.span.col,
                                )
                                .fix("range(start, end) — end is excluded")
                                .rule("§8"),
                            ));
                        }
                        let mut codes = Vec::new();
                        for a in args {
                            let (t, c) = self.expr(a)?;
                            if t != Type::Int {
                                return Err(self.type_err(
                                    &t,
                                    &Type::Int,
                                    a.span,
                                    "range bounds must be Int",
                                ));
                            }
                            codes.push(c);
                        }
                        (Type::Int, format!("({}..{})", codes[0], codes[1]))
                    } else {
                        self.for_collection(iter)?
                    }
                } else {
                    self.for_collection(iter)?
                };
                let snap = self.snapshot();
                self.loop_depth += 1;
                self.push_scope();
                self.define(
                    var,
                    Binding {
                        ty: var_ty,
                        mut_: false,
                        line: *var_line,
                        decl_col: *var_col,
                        is_param: false,
                        moved: false,
                        moved_line: None,
                        moved_end_line: None,
                        moved_end_col: None,
                    },
                    *var_line,
                    *var_col,
                )?;
                let body_code = self.stmts(body, indent + 1)?;
                self.pop_scope();
                self.loop_depth -= 1;
                self.loop_move_check(&snap, s.span)?;
                self.restore(&snap);
                Ok(format!(
                    "{}for {} in {} {{\n{}\n{}}}",
                    pad, var, iter_code, body_code, pad
                ))
            }
            StmtKind::Return(opt_e) => {
                if self.in_spawn {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E036",
                            "cannot `return` out of a `spawn` block",
                            s.span.line,
                            s.span.col,
                        )
                        .why("spawned threads run independently and return no value directly")
                        .fix("send results back through a `Channel<T>` (e.g. `tx.send(val)`)")
                        .rule("§12"),
                    ));
                }
                match opt_e {
                    None => {
                        if self.cur_ret != Type::Unit {
                            return Err(self.attach_file(
                                FerriteError::new(
                                    "E010",
                                    format!("must return a {} value", self.cur_ret.tstr()),
                                    s.span.line,
                                    s.span.col,
                                )
                                .fix(format!("return a value of type {}", self.cur_ret.tstr()))
                                .rule("§4"),
                            ));
                        }
                        Ok(if self.cur_throws {
                            format!("{}return Ok(());", pad)
                        } else {
                            format!("{}return;", pad)
                        })
                    }
                    Some(e) => {
                        let (ty, code) = self.expr(e)?;
                        let want = self.cur_ret.clone();
                        let ty = self.expect_type(
                            &ty,
                            &want,
                            e.span,
                            &format!("this function returns {}", want.tstr()),
                        )?;
                        self.consume(e, &ty)?;
                        Ok(if self.cur_throws {
                            format!("{}return Ok(({}));", pad, code)
                        } else {
                            format!("{}return ({});", pad, code)
                        })
                    }
                }
            }
            StmtKind::Throw(e) => {
                if self.in_spawn {
                    return Err(self.attach_file(
                        FerriteError::new("E036", "cannot `throw` out of a `spawn` block", s.span.line, s.span.col)
                            .why("spawned threads cannot propagate errors to the parent function")
                            .fix("handle errors inside `spawn` with `catch`, or send error messages on a `Channel<Str>`")
                            .rule("§12"),
                    ));
                }
                if !self.cur_throws {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E009",
                            "`throw` outside a `throws` function",
                            s.span.line,
                            s.span.col,
                        )
                        .why("failure must be visible in the signature")
                        .fix("add `throws` after the return type: `fn f(...) -> T throws`")
                        .rule("§6"),
                    ));
                }
                let (ty, code) = self.expr(e)?;
                if ty != Type::Str {
                    return Err(self.type_err(
                        &ty,
                        &Type::Str,
                        e.span,
                        "throw needs a Str message",
                    ));
                }
                self.consume(e, &ty)?;
                Ok(format!("{}return Err(({}));", pad, code))
            }
            StmtKind::Break => {
                if self.loop_depth == 0 {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E029",
                            "`break` outside a loop",
                            s.span.line,
                            s.span.col,
                        )
                        .fix("use break only inside while/for")
                        .rule("§7"),
                    ));
                }
                Ok(format!("{}break;", pad))
            }
            StmtKind::Continue => {
                if self.loop_depth == 0 {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E029",
                            "`continue` outside a loop",
                            s.span.line,
                            s.span.col,
                        )
                        .fix("use continue only inside while/for")
                        .rule("§7"),
                    ));
                }
                Ok(format!("{}continue;", pad))
            }
        }
    }

    fn for_collection(&mut self, iter: &Expr) -> Result<(Type, String), FerriteError> {
        let (t, c) = self.expr(iter)?;
        match &t {
            Type::List(elem) | Type::Set(elem) => {
                let elem_ty = (**elem).clone();
                self.consume(iter, &t)?;
                Ok((elem_ty, c))
            }
            _ => {
                let mut fix = "iterate a list or set, or use `for i in range(0, n)`".to_string();
                if let Type::User(sname) = &t {
                    if let Some(TopItem::Struct(st)) = self.items.get(sname) {
                        let list_fields: Vec<&str> = st
                            .fields
                            .iter()
                            .filter(|(_, ft)| matches!(ft, Type::List(_) | Type::Set(_)))
                            .map(|(fname, _)| fname.as_str())
                            .collect();
                        if !list_fields.is_empty() {
                            fix = format!(
                                "`{}` is a struct with iterable field(s): {} — access `.{}` to iterate",
                                sname,
                                list_fields.join(", "),
                                list_fields[0]
                            );
                        }
                    }
                }
                Err(self.attach_file(
                    FerriteError::new(
                        "E010",
                        format!("cannot iterate over {}", t.tstr()),
                        iter.span.line,
                        iter.span.col,
                    )
                    .why("for needs a List<T>, Set<T>, or range(a, b)")
                    .fix(fix)
                    .rule("§7"),
                ))
            }
        }
    }

    fn loop_move_check(
        &self,
        snap_before: &[MoveSnap],
        loop_span: Span,
    ) -> Result<(), FerriteError> {
        for (si, name, was_moved, _, _, _) in snap_before {
            if let Some(sc) = self.scopes.get(*si) {
                if let Some(b) = sc.get(name) {
                    if b.moved && !was_moved {
                        let line = b.moved_line.unwrap_or(loop_span.line);
                        let mut err = FerriteError::new(
                            "E005",
                            format!("`{}` is moved inside a loop (condition or body)", name),
                            line,
                            loop_span.col,
                        )
                        .why("it would be gone on the next iteration")
                        .fix(format!("clone it where it is taken: `{}.clone()`", name))
                        .rule("§5 rule 8");
                        if self.cur_file.is_none() {
                            if let (Some(el), Some(ec)) = (b.moved_end_line, b.moved_end_col) {
                                err = err.with_auto_fix(AutoFix {
                                    kind: "insert_clone".into(),
                                    description: format!("Insert `.clone()` on line {}", line),
                                    line: el,
                                    col: ec,
                                    end_line: el,
                                    end_col: ec,
                                    replacement: ".clone()".into(),
                                });
                            }
                        }
                        return Err(self.attach_file(err));
                    }
                }
            }
        }
        Ok(())
    }

    // ---- type checking helpers
    fn type_err(&self, got: &Type, want: &Type, span: Span, context: &str) -> FerriteError {
        let mut fix = format!("expected {}, got {}", want.tstr(), got.tstr());
        if *want == Type::Str && matches!(got, Type::Int | Type::Float | Type::Bool) {
            fix = format!("convert it: add `.to_str()` to the {} value", got.tstr());
        } else if *want == Type::Float && *got == Type::Int {
            fix = "convert it: add `.to_float()` to the Int value".into();
        } else if *want == Type::Int && *got == Type::Float {
            fix = "convert it: use `.floor()` or `.round()` on the Float value".into();
        } else if matches!(want, Type::Maybe(_)) && !matches!(got, Type::Maybe(_)) {
            fix = format!("wrap it: `Maybe.Some(value)` (expected {})", want.tstr());
        } else if matches!(got, Type::Maybe(_)) && !matches!(want, Type::Maybe(_)) {
            fix = "unwrap the Maybe first: `match x { Maybe.Some(v) => ..., Maybe.None => ... }` or `x.unwrap_or(default)`".into();
        }
        let msg = if context.is_empty() {
            "type mismatch".to_string()
        } else {
            format!("type mismatch: {}", context)
        };
        self.attach_file(
            FerriteError::new("E010", msg, span.line, span.col)
                .why(format!(
                    "expected {}, got {}; no implicit conversions",
                    want.tstr(),
                    got.tstr()
                ))
                .fix(fix)
                .rule("§3"),
        )
    }

    fn expect_type(
        &self,
        got: &Type,
        want: &Type,
        span: Span,
        context: &str,
    ) -> Result<Type, FerriteError> {
        if got == want {
            return Ok(got.clone());
        }
        if let (Type::Maybe(gi), Type::Maybe(wi)) = (got, want) {
            if **gi == Type::Unknown {
                return Ok(want.clone());
            }
            if **wi == Type::Unknown {
                return Ok(got.clone());
            }
        }
        Err(self.type_err(got, want, span, context))
    }

    fn concrete(&self, ty: Type, span: Span) -> Result<Type, FerriteError> {
        if ty.has_unknown() {
            return Err(self.attach_file(
                FerriteError::new(
                    "E031",
                    "cannot infer the type of `Maybe.None` here",
                    span.line,
                    span.col,
                )
                .why("`Maybe.None` carries no value, so Ferrite cannot tell which `Maybe<T>` it is")
                .fix("use `Maybe<Int>()` for an empty Maybe (any element type), or `Maybe.Some(value)`, or use it where a `Maybe<T>` is expected")
                .rule("§3"),
            ));
        }
        Ok(ty)
    }

    // ---- expressions
    fn expr(&mut self, e: &Expr) -> Result<(Type, String), FerriteError> {
        match &e.kind {
            ExprKind::Int(v) => Ok((Type::Int, format!("{}i64", v))),
            ExprKind::Float(s) => Ok((Type::Float, format!("{}f64", s))),
            ExprKind::Str(s) => Ok((Type::Str, format!("String::from({})", rust_str(s)))),
            ExprKind::Bool(b) => Ok((Type::Bool, if *b { "true" } else { "false" }.into())),
            ExprKind::Ident(name) => {
                if name == "None" {
                    let mut err = FerriteError::new(
                        "E011",
                        "bare `None` is not a value — use `Maybe.None`",
                        e.span.line,
                        e.span.col,
                    )
                    .why("Maybe variants are always qualified: `Maybe.Some(v)` and `Maybe.None`")
                    .fix("replace `None` with `Maybe.None`")
                    .rule("§3");
                    if self.cur_file.is_none() {
                        err = err.with_auto_fix(AutoFix {
                            kind: "qualify_none".into(),
                            description: "Replace `None` with `Maybe.None`".into(),
                            line: e.span.line,
                            col: e.span.col,
                            end_line: e.span.end_line,
                            end_col: e.span.end_col,
                            replacement: "Maybe.None".into(),
                        });
                    }
                    return Err(self.attach_file(err));
                }
                if let Some(TopItem::Enum(en)) = self.items.get(name) {
                    let first_v = en
                        .variants
                        .first()
                        .map(|(v, _)| v.as_str())
                        .unwrap_or("Variant");
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E010",
                            format!("`{}` is an enum type, not a value", name),
                            e.span.line,
                            e.span.col,
                        )
                        .fix(format!("build a variant: `{}.{}(...)`", name, first_v))
                        .rule("§4"),
                    ));
                }
                if let Some(TopItem::Struct(st)) = self.items.get(name) {
                    let fields_hint = st
                        .fields
                        .iter()
                        .map(|(f, _)| format!("{}: ...", f))
                        .collect::<Vec<_>>()
                        .join(", ");
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E010",
                            format!("`{}` is a struct type, not a value", name),
                            e.span.line,
                            e.span.col,
                        )
                        .fix(format!(
                            "build a struct value: `{} {{ {} }}`",
                            name, fields_hint
                        ))
                        .rule("§4"),
                    ));
                }
                if !self.scopes.iter().any(|sc| sc.contains_key(name)) {
                    if let Some(ename) = self.unique_enum_for_variant(name) {
                        let mut err = FerriteError::new(
                            "E011",
                            format!(
                                "`{}` is a variant of enum `{}` — qualify it as `{}.{}`",
                                name, ename, ename, name
                            ),
                            e.span.line,
                            e.span.col,
                        )
                        .why("enum variants are always qualified with their enum name")
                        .fix(format!("replace `{}` with `{}.{}`", name, ename, name))
                        .rule("§4");
                        if self.cur_file.is_none() {
                            err = err.with_auto_fix(AutoFix {
                                kind: "qualify_variant".into(),
                                description: format!(
                                    "Qualify variant `{}` as `{}.{}`",
                                    name, ename, name
                                ),
                                line: e.span.line,
                                col: e.span.col,
                                end_line: e.span.end_line,
                                end_col: e.span.end_col,
                                replacement: format!("{}.{}", ename, name),
                            });
                        }
                        return Err(self.attach_file(err));
                    }
                }
                let b = self.lookup(name, e.span)?.clone();
                self.use_check(name, e.span)?;
                self.note_spawn_use(name);
                self.record_hover(
                    e.span,
                    format!(
                        "{}{}: {}",
                        if b.mut_ { "mut " } else { "" },
                        name,
                        b.ty.tstr()
                    ),
                );
                Ok((b.ty, name.clone()))
            }
            ExprKind::ListLit(elems) => {
                if elems.is_empty() {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E024",
                            "cannot infer the element type of `[]`",
                            e.span.line,
                            e.span.col,
                        )
                        .why("an empty list literal carries no type information")
                        .fix("write `List<Int>()` (or the element type you need)")
                        .rule("§3"),
                    ));
                }
                let mut codes = Vec::with_capacity(elems.len());
                let mut ty: Option<Type> = None;
                for el in elems {
                    let (t, c) = self.expr(el)?;
                    ty = Some(match ty {
                        None => t.clone(),
                        Some(prev) => self.expect_type(
                            &t,
                            &prev,
                            el.span,
                            "list elements must all have the same type",
                        )?,
                    });
                    self.consume(el, &t)?;
                    codes.push(c);
                }
                let final_ty = self.concrete(ty.unwrap(), e.span)?;
                Ok((Type::list(final_ty), format!("vec![{}]", codes.join(", "))))
            }
            ExprKind::Ctor { ty, init } => {
                self.validate_type(ty, e.span)?;
                if let Some(init_expr) = init {
                    let (it, ic) = self.expr(init_expr)?;
                    match ty {
                        Type::List(elem) => {
                            self.expect_type(
                                &it,
                                &Type::list((**elem).clone()),
                                init_expr.span,
                                "List<T>(...) initializer",
                            )?;
                            self.consume(init_expr, &it)?;
                            return Ok((ty.clone(), ic));
                        }
                        Type::Set(elem) => {
                            self.expect_type(
                                &it,
                                &Type::list((**elem).clone()),
                                init_expr.span,
                                "Set<T>(...) initializer must be List<T>",
                            )?;
                            self.consume(init_expr, &it)?;
                            return Ok((
                                ty.clone(),
                                format!(
                                    "({}).into_iter().collect::<std::collections::BTreeSet<{}>>()",
                                    ic,
                                    elem.rtype()
                                ),
                            ));
                        }
                        _ => unreachable!(),
                    }
                }
                let code = match ty {
                    Type::List(t) => format!("Vec::<{}>::new()", t.rtype()),
                    Type::Maybe(t) => format!("None::<{}>", t.rtype()),
                    Type::Map(k, v) => {
                        format!(
                            "std::collections::BTreeMap::<{}, {}>::new()",
                            k.rtype(),
                            v.rtype()
                        )
                    }
                    Type::Set(t) => format!("std::collections::BTreeSet::<{}>::new()", t.rtype()),
                    Type::Arena(t) => format!("__FerriteArena::<{}>::new()", t.rtype()),
                    Type::Channel(t) => format!("__FerriteChannel::<{}>::new()", t.rtype()),
                    _ => unreachable!(),
                };
                Ok((ty.clone(), code))
            }
            ExprKind::Spawn { body } => self.ex_spawn(e.span, body),
            ExprKind::StructLit { name, fields } => self.ex_structlit(e.span, name, fields),
            ExprKind::Match { subject, arms } => self.ex_match(e.span, subject, arms),
            ExprKind::Call { callee, args } => self.ex_call(e.span, callee, args),
            ExprKind::Method {
                recv,
                name,
                name_span,
                args,
            } => self.ex_method(e.span, recv, name, *name_span, args),
            ExprKind::Field {
                base,
                name,
                name_span,
            } => self.ex_field(e.span, base, name, *name_span),
            ExprKind::Index { base, index } => self.ex_index(e.span, base, index),
            ExprKind::Bin { op, left, right } => self.ex_bin(e.span, op, left, right),
            ExprKind::Un { op, expr } => self.ex_un(e.span, op, expr),
            ExprKind::Try { expr, kw_span } => self.ex_try(e.span, expr, *kw_span),
            ExprKind::Catch {
                expr,
                errname,
                err_line,
                err_col,
                fallback,
            } => self.ex_catch(e.span, expr, errname, *err_line, *err_col, fallback),
        }
    }

    fn ex_call(
        &mut self,
        span: Span,
        callee: &Expr,
        args: &[Expr],
    ) -> Result<(Type, String), FerriteError> {
        if let ExprKind::Ident(name) = &callee.kind {
            match name.as_str() {
                "print" | "eprint" => {
                    let is_err = name == "eprint";
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                format!("{} takes exactly 1 argument", name),
                                span.line,
                                span.col,
                            )
                            .fix(format!("{}(one value)", name))
                            .rule("§8"),
                        ));
                    }
                    let (t, c) = self.expr(&args[0])?;
                    if !matches!(t, Type::Int | Type::Float | Type::Bool | Type::Str) {
                        let fix = if t == Type::list(Type::Str) {
                            "join it into one Str: `xs.join(\", \")`"
                        } else if matches!(t, Type::Maybe(_)) {
                            "unwrap it first: `match x { Maybe.Some(v) => print(v), Maybe.None => print(\"none\") }` or use `x.unwrap_or(default)`"
                        } else if matches!(t, Type::Map(_, _)) {
                            "print entries in a loop: `for k in m.keys() { print(k) }` and `m.get(k)`"
                        } else if matches!(t, Type::Handle(_)) {
                            "print its integer id: `h.id()`"
                        } else {
                            "print elements one by one with a for loop"
                        };
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E010",
                                format!("{} cannot show {}", name, t.tstr()),
                                span.line,
                                span.col,
                            )
                            .why(format!("{} accepts Int, Float, Bool, Str", name))
                            .fix(fix)
                            .rule("§8"),
                        ));
                    }
                    let mac = if is_err { "eprintln!" } else { "println!" };
                    return Ok((Type::Unit, format!("{}(\"{{}}\", ({}))", mac, c)));
                }
                "range" => {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E026",
                            "`range` is only allowed in a for header",
                            span.line,
                            span.col,
                        )
                        .fix("write `for i in range(a, b) { ... }`")
                        .rule("§7"),
                    ));
                }
                "args" => {
                    if !args.is_empty() {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`args()` takes 0 arguments",
                                span.line,
                                span.col,
                            )
                            .fix("write `args()`")
                            .rule("§8"),
                        ));
                    }
                    return Ok((
                        Type::list(Type::Str),
                        "std::env::args().skip(1).collect::<Vec<String>>()".into(),
                    ));
                }
                "read_line" => {
                    if !args.is_empty() {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`read_line()` takes 0 arguments",
                                span.line,
                                span.col,
                            )
                            .fix("write `read_line()`")
                            .rule("§8"),
                        ));
                    }
                    self.runtime.read_line = true;
                    return Ok((Type::maybe(Type::Str), "__ferrite_read_line()".into()));
                }
                "read_file" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`read_file` takes 1 argument (path: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `try read_file(path)`")
                            .rule("§8"),
                        ));
                    }
                    let (t, c) = self.expr(&args[0])?;
                    self.expect_type(
                        &t,
                        &Type::Str,
                        args[0].span,
                        "parameter `path` of read_file",
                    )?;
                    self.consume(&args[0], &t)?;
                    self.require_throws("read_file", span)?;
                    self.last_call_threw = true;
                    return Ok((
                        Type::Str,
                        format!(
                            "std::fs::read_to_string({}).map_err(|__e| __e.to_string())",
                            c
                        ),
                    ));
                }
                "write_file" => {
                    if args.len() != 2 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`write_file` takes 2 arguments (path: Str, content: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `try write_file(path, content)`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(
                        &t0,
                        &Type::Str,
                        args[0].span,
                        "parameter `path` of write_file",
                    )?;
                    self.consume(&args[0], &t0)?;
                    let (t1, c1) = self.expr(&args[1])?;
                    self.expect_type(
                        &t1,
                        &Type::Str,
                        args[1].span,
                        "parameter `content` of write_file",
                    )?;
                    self.consume(&args[1], &t1)?;
                    self.require_throws("write_file", span)?;
                    self.last_call_threw = true;
                    return Ok((
                        Type::Unit,
                        format!(
                            "std::fs::write({}, {}).map_err(|__e| __e.to_string())",
                            c0, c1
                        ),
                    ));
                }
                "file_exists" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`file_exists` takes 1 argument (path: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `file_exists(path)`")
                            .rule("§8"),
                        ));
                    }
                    let (t, c) = self.expr(&args[0])?;
                    self.expect_type(
                        &t,
                        &Type::Str,
                        args[0].span,
                        "parameter `path` of file_exists",
                    )?;
                    self.consume(&args[0], &t)?;
                    self.last_call_threw = false;
                    return Ok((
                        Type::Bool,
                        format!("std::path::Path::new(&({})).exists()", c),
                    ));
                }
                "env_get" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`env_get` takes 1 argument (name: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `env_get(name)`")
                            .rule("§8"),
                        ));
                    }
                    let (t, c) = self.expr(&args[0])?;
                    self.expect_type(&t, &Type::Str, args[0].span, "parameter `name` of env_get")?;
                    self.consume(&args[0], &t)?;
                    self.last_call_threw = false;
                    return Ok((Type::maybe(Type::Str), format!("std::env::var({}).ok()", c)));
                }
                "assert" => {
                    if args.len() != 2 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`assert` takes 2 arguments (cond: Bool, msg: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `try assert(cond, \"reason\")`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(&t0, &Type::Bool, args[0].span, "parameter `cond` of assert")?;
                    let (t1, c1) = self.expr(&args[1])?;
                    self.expect_type(&t1, &Type::Str, args[1].span, "parameter `msg` of assert")?;
                    self.consume(&args[1], &t1)?;
                    self.require_throws("assert", span)?;
                    self.runtime.assert_fn = true;
                    self.last_call_threw = true;
                    return Ok((Type::Unit, format!("__ferrite_assert({}, {})", c0, c1)));
                }
                "json_parse" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`json_parse` takes 1 argument (src: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `try json_parse(text)`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(
                        &t0,
                        &Type::Str,
                        args[0].span,
                        "parameter `src` of json_parse",
                    )?;
                    self.consume(&args[0], &t0)?;
                    self.require_throws("json_parse", span)?;
                    self.runtime.json = true;
                    self.last_call_threw = true;
                    return Ok((Type::Json, format!("__ferrite_json_parse(&({}))", c0)));
                }
                "json_stringify" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`json_stringify` takes 1 argument (val: Json)",
                                span.line,
                                span.col,
                            )
                            .fix("write `json_stringify(val)`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(
                        &t0,
                        &Type::Json,
                        args[0].span,
                        "parameter `val` of json_stringify",
                    )?;
                    self.consume(&args[0], &t0)?;
                    self.runtime.json = true;
                    self.last_call_threw = false;
                    return Ok((Type::Str, format!("__ferrite_json_stringify(&({}))", c0)));
                }
                "tcp_listen" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`tcp_listen` takes 1 argument (addr: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `try tcp_listen(\"127.0.0.1:8080\")`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(
                        &t0,
                        &Type::Str,
                        args[0].span,
                        "parameter `addr` of tcp_listen",
                    )?;
                    self.consume(&args[0], &t0)?;
                    self.require_throws("tcp_listen", span)?;
                    self.runtime.net = true;
                    self.last_call_threw = true;
                    return Ok((
                        Type::TcpListener,
                        format!("__FerriteTcpListener::bind(&({}))", c0),
                    ));
                }
                "tcp_connect" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`tcp_connect` takes 1 argument (addr: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `try tcp_connect(\"127.0.0.1:8080\")`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(
                        &t0,
                        &Type::Str,
                        args[0].span,
                        "parameter `addr` of tcp_connect",
                    )?;
                    self.consume(&args[0], &t0)?;
                    self.require_throws("tcp_connect", span)?;
                    self.runtime.net = true;
                    self.last_call_threw = true;
                    return Ok((
                        Type::TcpStream,
                        format!("__FerriteTcpStream::connect(&({}))", c0),
                    ));
                }
                "http_get" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`http_get` takes 1 argument (url: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `try http_get(\"http://127.0.0.1:8080/\")`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(&t0, &Type::Str, args[0].span, "parameter `url` of http_get")?;
                    self.consume(&args[0], &t0)?;
                    self.require_throws("http_get", span)?;
                    self.runtime.http = true;
                    self.last_call_threw = true;
                    return Ok((
                        Type::HttpRes,
                        format!("__ferrite_http_request(\"GET\", &({}), None)", c0),
                    ));
                }
                "http_post" => {
                    if args.len() != 2 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`http_post` takes 2 arguments (url: Str, body: Str)",
                                span.line,
                                span.col,
                            )
                            .fix("write `try http_post(url, body)`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(
                        &t0,
                        &Type::Str,
                        args[0].span,
                        "parameter `url` of http_post",
                    )?;
                    self.consume(&args[0], &t0)?;
                    let (t1, c1) = self.expr(&args[1])?;
                    self.expect_type(
                        &t1,
                        &Type::Str,
                        args[1].span,
                        "parameter `body` of http_post",
                    )?;
                    self.consume(&args[1], &t1)?;
                    self.require_throws("http_post", span)?;
                    self.runtime.http = true;
                    self.last_call_threw = true;
                    return Ok((
                        Type::HttpRes,
                        format!(
                            "__ferrite_http_request(\"POST\", &({}), Some(&({})))",
                            c0, c1
                        ),
                    ));
                }
                "now_ms" => {
                    if !args.is_empty() {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`now_ms()` takes 0 arguments",
                                span.line,
                                span.col,
                            )
                            .fix("write `now_ms()`")
                            .rule("§8"),
                        ));
                    }
                    self.last_call_threw = false;
                    return Ok((
                        Type::Int,
                        "std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|__d| __d.as_millis() as i64).unwrap_or(0)".into(),
                    ));
                }
                "sleep_ms" => {
                    if args.len() != 1 {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                "`sleep_ms` takes 1 argument (ms: Int)",
                                span.line,
                                span.col,
                            )
                            .fix("write `sleep_ms(100)`")
                            .rule("§8"),
                        ));
                    }
                    let (t0, c0) = self.expr(&args[0])?;
                    self.expect_type(&t0, &Type::Int, args[0].span, "parameter `ms` of sleep_ms")?;
                    self.last_call_threw = false;
                    return Ok((
                        Type::Unit,
                        format!("std::thread::sleep(std::time::Duration::from_millis(({}).max(0) as u64))", c0),
                    ));
                }
                _ => {}
            }

            if name == "Some" {
                let mut err = FerriteError::new(
                    "E011",
                    "bare `Some(...)` is not a function — use `Maybe.Some(...)`",
                    callee.span.line,
                    callee.span.col,
                )
                .why("Maybe variants are always qualified: `Maybe.Some(v)` and `Maybe.None`")
                .fix("replace `Some(` with `Maybe.Some(`")
                .rule("§3");
                if self.cur_file.is_none() {
                    err = err.with_auto_fix(AutoFix {
                        kind: "qualify_some".into(),
                        description: "Replace `Some` with `Maybe.Some`".into(),
                        line: callee.span.line,
                        col: callee.span.col,
                        end_line: callee.span.end_line,
                        end_col: callee.span.end_col,
                        replacement: "Maybe.Some".into(),
                    });
                }
                return Err(self.attach_file(err));
            }
            if let Some((ty, code)) = builtin_ctor(name) {
                if !args.is_empty() {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E013",
                            format!("`{}()` takes no arguments", name),
                            span.line,
                            span.col,
                        )
                        .fix(format!("`{}()` gives the empty/zero {}", name, name))
                        .rule("§3"),
                    ));
                }
                return Ok((ty, code.to_string()));
            }
            if matches!(
                name.as_str(),
                "List" | "Map" | "Set" | "Maybe" | "Arena" | "Channel"
            ) {
                let example = match name.as_str() {
                    "Map" => "Map<Str, Int>()",
                    "Set" => "Set<Int>()",
                    "Maybe" => "Maybe<Int>()",
                    "Arena" => "Arena<Node>()",
                    "Channel" => "Channel<Int>()",
                    _ => "List<Int>()",
                };
                return Err(self.attach_file(
                    FerriteError::new(
                        "E010",
                        format!("{} needs type parameter(s)", name),
                        span.line,
                        span.col,
                    )
                    .fix(format!("write `{}` (or the type you need)", example))
                    .rule("§3"),
                ));
            }

            let item = self.items.get(name).cloned();
            match item {
                None => {
                    if let Some(ename) = self.unique_enum_for_variant(name) {
                        let mut err = FerriteError::new(
                            "E011",
                            format!(
                                "`{}` is a variant of enum `{}` — qualify it as `{}.{}(...)`",
                                name, ename, ename, name
                            ),
                            callee.span.line,
                            callee.span.col,
                        )
                        .why("enum variants are always qualified with their enum name")
                        .fix(format!("replace `{}(` with `{}.{}(`", name, ename, name))
                        .rule("§4");
                        if self.cur_file.is_none() {
                            err = err.with_auto_fix(AutoFix {
                                kind: "qualify_variant".into(),
                                description: format!(
                                    "Qualify variant `{}` as `{}.{}`",
                                    name, ename, name
                                ),
                                line: callee.span.line,
                                col: callee.span.col,
                                end_line: callee.span.end_line,
                                end_col: callee.span.end_col,
                                replacement: format!("{}.{}", ename, name),
                            });
                        }
                        return Err(self.attach_file(err));
                    }
                    let mut cands: Vec<String> = self
                        .items
                        .iter()
                        .filter(|(_, v)| matches!(v, TopItem::Fn(_)))
                        .map(|(k, _)| k.clone())
                        .collect();
                    cands.extend(
                        [
                            "print",
                            "eprint",
                            "range",
                            "args",
                            "read_line",
                            "read_file",
                            "write_file",
                            "file_exists",
                            "env_get",
                            "assert",
                            "json_parse",
                            "json_stringify",
                            "tcp_listen",
                            "tcp_connect",
                            "http_get",
                            "http_post",
                            "now_ms",
                            "sleep_ms",
                        ]
                        .iter()
                        .map(|s| s.to_string()),
                    );
                    let sug = suggest(name, &cands);
                    let fix = if sug.is_empty() {
                        "define it with `fn` first".into()
                    } else {
                        sug.trim().to_string()
                    };
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E011",
                            format!("unknown function `{}`", name),
                            span.line,
                            span.col,
                        )
                        .fix(fix)
                        .rule("§4"),
                    ));
                }
                Some(TopItem::Struct(_)) => {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E010",
                            format!("`{}` is a struct, not a function", name),
                            span.line,
                            span.col,
                        )
                        .fix(format!(
                            "build it with a literal: `{} {{ field: value, ... }}`",
                            name
                        ))
                        .rule("§4"),
                    ));
                }
                Some(TopItem::Enum(en)) => {
                    let first_v = en
                        .variants
                        .first()
                        .map(|(v, _)| v.as_str())
                        .unwrap_or("Variant");
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E010",
                            format!("`{}` is an enum type", name),
                            span.line,
                            span.col,
                        )
                        .fix(format!("build a variant: `{}.{}(...)`", name, first_v))
                        .rule("§4"),
                    ));
                }
                Some(TopItem::Fn(f)) => {
                    if let Some(sig) = self.meta.fn_sigs.get(name).cloned() {
                        self.record_hover(callee.span, sig);
                    }
                    let sig = format!(
                        "fn {}({}) -> {}{}",
                        name,
                        f.params
                            .iter()
                            .map(|p| format!("{}: {}", p.name, p.ty.tstr()))
                            .collect::<Vec<_>>()
                            .join(", "),
                        f.ret.tstr(),
                        if f.throws { " throws" } else { "" }
                    );
                    if args.len() != f.params.len() {
                        return Err(self.attach_file(
                            FerriteError::new(
                                "E013",
                                format!(
                                    "`{}` takes {} argument(s), got {}",
                                    name,
                                    f.params.len(),
                                    args.len()
                                ),
                                span.line,
                                span.col,
                            )
                            .why(sig.clone())
                            .fix(format!("match the signature: {}", sig))
                            .rule("§4"),
                        ));
                    }
                    let mut codes = Vec::with_capacity(args.len());
                    for (arg, p) in args.iter().zip(f.params.iter()) {
                        let (t, c) = self.expr(arg)?;
                        let t = self.expect_type(
                            &t,
                            &p.ty,
                            arg.span,
                            &format!("parameter `{}` of {}", p.name, name),
                        )?;
                        self.consume(arg, &t)?;
                        codes.push(c);
                    }
                    if f.throws {
                        self.require_throws(name, span)?;
                    }
                    self.last_call_threw = f.throws;
                    return Ok((f.ret, format!("{}({})", name, codes.join(", "))));
                }
            }
        }

        if let ExprKind::Field {
            base, name: vname, ..
        } = &callee.kind
        {
            if let ExprKind::Ident(ename) = &base.kind {
                if let Some(TopItem::Enum(en)) = self.items.get(ename).cloned() {
                    return self.variant_value(&en, vname, args, span);
                }
            }
        }

        Err(self.attach_file(
            FerriteError::new("E010", "this is not callable", span.line, span.col)
                .fix("call functions `f(...)` or build enum variants `Enum.Variant(...)`")
                .rule("§4"),
        ))
    }

    fn require_throws(&self, name: &str, span: Span) -> Result<(), FerriteError> {
        if !self.allow_throws {
            let fix = if self.cur_throws {
                format!("propagate: `try {}(...)`", name)
            } else {
                format!(
                    "handle it: `catch {}(...) {{ e => <fallback> }}`, or add `throws` to this function and use `try`",
                    name
                )
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E007",
                    format!("`{}` can fail but the error is not handled", name),
                    span.line,
                    span.col,
                )
                .why(format!(
                    "`{}` is declared `throws`; ignoring failure is not allowed",
                    name
                ))
                .fix(fix)
                .rule("§6"),
            ));
        }
        Ok(())
    }

    fn variant_value(
        &mut self,
        en: &EnumItem,
        vname: &str,
        args: &[Expr],
        span: Span,
    ) -> Result<(Type, String), FerriteError> {
        let Some((_, payloads)) = en.variants.iter().find(|(v, _)| v == vname) else {
            let cands: Vec<String> = en.variants.iter().map(|(v, _)| v.clone()).collect();
            let sug = suggest(vname, &cands);
            let fix = if sug.is_empty() {
                format!("variants: {}", cands.join(", "))
            } else {
                sug.trim().to_string()
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E011",
                    format!("`{}` has no variant `{}`", en.name, vname),
                    span.line,
                    span.col,
                )
                .fix(fix)
                .rule("§4"),
            ));
        };
        if args.len() != payloads.len() {
            return Err(self.attach_file(
                FerriteError::new(
                    "E013",
                    format!(
                        "`{}.{}` takes {} value(s), got {}",
                        en.name,
                        vname,
                        payloads.len(),
                        args.len()
                    ),
                    span.line,
                    span.col,
                )
                .fix(format!(
                    "{}.{}({})",
                    en.name,
                    vname,
                    payloads
                        .iter()
                        .map(|t| t.tstr())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
                .rule("§4"),
            ));
        }
        let mut codes = Vec::with_capacity(args.len());
        for (arg, pty) in args.iter().zip(payloads.iter()) {
            let (t, c) = self.expr(arg)?;
            let t = self.expect_type(
                &t,
                pty,
                arg.span,
                &format!("payload of {}.{}", en.name, vname),
            )?;
            self.consume(arg, &t)?;
            codes.push(c);
        }
        let code = if codes.is_empty() {
            format!("{}::{}", en.name, vname)
        } else {
            format!("{}::{}({})", en.name, vname, codes.join(", "))
        };
        Ok((Type::User(en.name.clone()), code))
    }

    fn ex_field(
        &mut self,
        span: Span,
        base: &Expr,
        name: &str,
        name_span: Span,
    ) -> Result<(Type, String), FerriteError> {
        if let ExprKind::Ident(bname) = &base.kind {
            if bname == "Json" {
                self.runtime.json = true;
                if name == "Null" {
                    return Ok((Type::Json, "__FerriteJson::Null".into()));
                }
                if matches!(name, "Bool" | "Num" | "Str" | "Arr" | "Obj") {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E013",
                            format!("`Json.{}` needs 1 value", name),
                            span.line,
                            span.col,
                        )
                        .fix(format!("write `Json.{}(value)`", name))
                        .rule("§3"),
                    ));
                }
                let sug = suggest(
                    name,
                    &[
                        "Null".into(),
                        "Bool".into(),
                        "Num".into(),
                        "Str".into(),
                        "Arr".into(),
                        "Obj".into(),
                    ],
                );
                let fix = if sug.is_empty() {
                    "use Json.Null, Json.Bool(b), Json.Num(f), Json.Str(s), Json.Arr(xs), or Json.Obj(m)".into()
                } else {
                    sug.trim().to_string()
                };
                return Err(self.attach_file(
                    FerriteError::new(
                        "E011",
                        format!("`Json` has no variant `{}`", name),
                        span.line,
                        span.col,
                    )
                    .fix(fix)
                    .rule("§3"),
                ));
            }
            if bname == "Maybe" {
                if name == "None" {
                    return Ok((Type::maybe(Type::Unknown), "None".into()));
                }
                if name == "Some" {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E013",
                            "`Maybe.Some` needs 1 value",
                            span.line,
                            span.col,
                        )
                        .fix("write `Maybe.Some(value)`")
                        .rule("§3"),
                    ));
                }
                let sug = suggest(name, &["Some".into(), "None".into()]);
                let fix = if sug.is_empty() {
                    "use `Maybe.Some(value)` or `Maybe.None`".into()
                } else {
                    sug.trim().to_string()
                };
                return Err(self.attach_file(
                    FerriteError::new(
                        "E011",
                        format!("`Maybe` has no variant `{}`", name),
                        span.line,
                        span.col,
                    )
                    .fix(fix)
                    .rule("§3"),
                ));
            }
            if let Some(TopItem::Enum(en)) = self.items.get(bname).cloned() {
                return self.variant_value(&en, name, &[], span);
            }
        }
        let (ty, code) = self.expr(base)?;
        let ty = self.concrete(ty, base.span)?;
        let Type::User(sname) = &ty else {
            let fix = match &ty {
                Type::Maybe(_) => {
                    "use `match` or methods: `.is_some()`, `.is_none()`, `.unwrap_or(default)`"
                }
                Type::Map(_, _) => "use `.get(key)` (returns Maybe<V>) or `.keys()`",
                Type::List(_) => "use `xs[i]` or methods like `.first()`, `.last()`, `.len()`",
                Type::Set(_) => "use `.contains(x)`, `.len()`, or `.to_list()`",
                Type::Arena(_) => "use `.add(val)`, `.get(h)`, `.set(h, val)`, or `.handles()`",
                Type::Handle(_) => "use `.id()` to get the handle's Int id",
                Type::Json => "use `.get(key)`, `.at(idx)`, `.as_str()`, `.as_int()`, or `match`",
                Type::Channel(_) => "use `.send(x)`, `.recv()`, `.try_recv()`, `.close()`",
                Type::Task => "use `.join()` or `.is_done()`",
                Type::TcpListener => "use `.accept()` or `.local_addr()`",
                Type::TcpStream => {
                    "use `.read_line()`, `.read_all()`, `.write_str(s)`, or `.close()`"
                }
                Type::HttpRes => "use `.status()`, `.body()`, `.header(name)`, or `.json()`",
                _ => "field access `.name` works on structs only",
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E010",
                    format!("{} has no fields", ty.tstr()),
                    span.line,
                    span.col,
                )
                .fix(fix)
                .rule("§4"),
            ));
        };
        let Some(TopItem::Struct(st)) = self.items.get(sname).cloned() else {
            return Err(self.attach_file(
                FerriteError::new(
                    "E010",
                    format!("{} has no fields", ty.tstr()),
                    span.line,
                    span.col,
                )
                .fix("field access `.name` works on structs only")
                .rule("§4"),
            ));
        };
        let Some((_, fty)) = st.fields.iter().find(|(f, _)| f == name) else {
            let cands: Vec<String> = st.fields.iter().map(|(f, _)| f.clone()).collect();
            let sug = suggest(name, &cands);
            let fix = if sug.is_empty() {
                format!("fields: {}", cands.join(", "))
            } else {
                sug.trim().to_string()
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E011",
                    format!("`{}` has no field `{}`", sname, name),
                    span.line,
                    span.col,
                )
                .fix(fix)
                .rule("§4"),
            ));
        };
        self.record_hover(name_span, format!("{}.{}: {}", sname, name, fty.tstr()));
        Ok((fty.clone(), format!("({}).{}", code, name)))
    }

    fn ex_index(
        &mut self,
        span: Span,
        base: &Expr,
        index: &Expr,
    ) -> Result<(Type, String), FerriteError> {
        let (ty, code) = self.expr(base)?;
        let ty = self.concrete(ty, base.span)?;
        let Type::List(elem) = ty else {
            let fix = match ty {
                Type::Map(_, _) => "use `m.get(key)` which returns Maybe<V>",
                Type::Arena(_) => "use `arena.get(handle)` which returns Maybe<T>",
                _ => "indexing `xs[i]` works on List<T> only",
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E010",
                    format!("cannot index {}", ty.tstr()),
                    span.line,
                    span.col,
                )
                .fix(fix)
                .rule("§8"),
            ));
        };
        let (it, ic) = self.expr(index)?;
        if it != Type::Int {
            return Err(self.type_err(&it, &Type::Int, index.span, "list index must be Int"));
        }
        Ok((*elem, format!("({})[({}) as usize]", code, ic)))
    }

    fn ex_bin(
        &mut self,
        span: Span,
        op: &str,
        left: &Expr,
        right: &Expr,
    ) -> Result<(Type, String), FerriteError> {
        let (mut lt, lc) = self.expr(left)?;
        let (mut rt, rc) = self.expr(right)?;
        if op == "and" || op == "or" {
            if lt != Type::Bool || rt != Type::Bool {
                return Err(self.attach_file(
                    FerriteError::new(
                        "E016",
                        format!("`{}` needs Bool on both sides", op),
                        span.line,
                        span.col,
                    )
                    .fix("compare explicitly, e.g. `n > 0 and n < 10`")
                    .rule("§7"),
                ));
            }
            return Ok((
                Type::Bool,
                format!(
                    "(({}) {} ({}))",
                    lc,
                    if op == "and" { "&&" } else { "||" },
                    rc
                ),
            ));
        }
        if lt != rt {
            if let (Type::Maybe(li), Type::Maybe(ri)) = (&lt, &rt) {
                if **li == Type::Unknown {
                    lt = rt.clone();
                } else if **ri == Type::Unknown {
                    rt = lt.clone();
                }
            }
        }
        if lt != rt {
            let hint = if op == "+"
                && (lt == Type::Str || rt == Type::Str)
                && (matches!(lt, Type::Int | Type::Float | Type::Bool)
                    || matches!(rt, Type::Int | Type::Float | Type::Bool))
            {
                " — convert the non-Str side with `.to_str()`"
            } else {
                ""
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E010",
                    format!("`{}` got {} and {}", op, lt.tstr(), rt.tstr()),
                    span.line,
                    span.col,
                )
                .why("operands must have the same type; no implicit conversions")
                .fix(format!("make both sides the same type{}", hint))
                .rule("§3"),
            ));
        }
        match op {
            "==" | "!=" => {
                if lt.has_unknown() {
                    self.concrete(lt.clone(), span)?;
                }
                if !lt.comparable() {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E010",
                            format!("{} cannot be compared", lt.tstr()),
                            span.line,
                            span.col,
                        )
                        .fix("compare fields or elements one at a time")
                        .rule("§7"),
                    ));
                }
                Ok((Type::Bool, format!("(({}) {} ({}))", lc, op, rc)))
            }
            "<" | "<=" | ">" | ">=" => {
                if !matches!(lt, Type::Int | Type::Float | Type::Str) {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E010",
                            format!("{} cannot be ordered", lt.tstr()),
                            span.line,
                            span.col,
                        )
                        .fix("only Int, Float and Str support < <= > >=")
                        .rule("§7"),
                    ));
                }
                Ok((Type::Bool, format!("(({}) {} ({}))", lc, op, rc)))
            }
            "+" => {
                if lt == Type::Str {
                    self.consume(left, &lt)?;
                    self.consume(right, &rt)?;
                    return Ok((Type::Str, format!("(({}) + &({}))", lc, rc)));
                }
                if matches!(lt, Type::Int | Type::Float) {
                    return Ok((lt, format!("(({}) + ({}))", lc, rc)));
                }
                Err(self.attach_file(
                    FerriteError::new(
                        "E010",
                        format!("`+` does not work on {}", lt.tstr()),
                        span.line,
                        span.col,
                    )
                    .fix("+ works on Int, Float and Str (concatenation)")
                    .rule("§7"),
                ))
            }
            "-" | "*" | "/" => {
                if !matches!(lt, Type::Int | Type::Float) {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E010",
                            format!("`{}` does not work on {}", op, lt.tstr()),
                            span.line,
                            span.col,
                        )
                        .fix(format!("`{}` works on Int and Float only", op))
                        .rule("§7"),
                    ));
                }
                Ok((lt, format!("(({}) {} ({}))", lc, op, rc)))
            }
            "%" => {
                if lt != Type::Int {
                    return Err(self.attach_file(
                        FerriteError::new(
                            "E010",
                            format!("`%` does not work on {}", lt.tstr()),
                            span.line,
                            span.col,
                        )
                        .fix("% (remainder) works on Int only")
                        .rule("§7"),
                    ));
                }
                Ok((Type::Int, format!("(({}) % ({}))", lc, rc)))
            }
            _ => Err(self.attach_file(FerriteError::new(
                "E001",
                format!("unknown operator {}", op),
                span.line,
                span.col,
            ))),
        }
    }

    fn ex_un(
        &mut self,
        span: Span,
        op: &str,
        inner: &Expr,
    ) -> Result<(Type, String), FerriteError> {
        let (t, c) = self.expr(inner)?;
        if op == "not" {
            if t != Type::Bool {
                return Err(self.type_err(&t, &Type::Bool, span, "`not` needs a Bool"));
            }
            return Ok((Type::Bool, format!("(!({}))", c)));
        }
        if !matches!(t, Type::Int | Type::Float) {
            return Err(self.type_err(&t, &Type::Int, span, "unary `-` needs Int or Float"));
        }
        Ok((t, format!("(-({}))", c)))
    }

    fn ex_try(
        &mut self,
        span: Span,
        inner: &Expr,
        kw_span: Span,
    ) -> Result<(Type, String), FerriteError> {
        if !self.cur_throws {
            return Err(self.attach_file(
                FerriteError::new("E008", "`try` outside a `throws` function", span.line, span.col)
                    .why("propagating an error makes this function fallible too")
                    .fix("add `throws` to this function's signature, or handle it: `catch f(...) { e => <fallback> }`")
                    .rule("§6"),
            ));
        }
        let prev = self.allow_throws;
        self.allow_throws = true;
        self.last_call_threw = false;
        let res = self.expr(inner);
        let threw = self.last_call_threw;
        self.allow_throws = prev;
        let (t, c) = res?;
        if !threw {
            let mut err = FerriteError::new(
                "E030",
                "`try` on a call that cannot fail",
                span.line,
                span.col,
            )
            .fix("remove `try` — this call never throws")
            .rule("§6");
            if self.cur_file.is_none() {
                let (end_l, end_c) = expr_start_pos(inner);
                err = err.with_auto_fix(AutoFix {
                    kind: "remove_try".into(),
                    description: "Remove unnecessary `try`".into(),
                    line: kw_span.line,
                    col: kw_span.col,
                    end_line: end_l,
                    end_col: end_c,
                    replacement: String::new(),
                });
            }
            return Err(self.attach_file(err));
        }
        Ok((t, format!("(({})?)", c)))
    }

    fn ex_catch(
        &mut self,
        span: Span,
        inner: &Expr,
        errname: &str,
        err_line: usize,
        err_col: usize,
        fallback: &Expr,
    ) -> Result<(Type, String), FerriteError> {
        let prev = self.allow_throws;
        self.allow_throws = true;
        self.last_call_threw = false;
        let res = self.expr(inner);
        let threw = self.last_call_threw;
        self.allow_throws = prev;
        let (t, c) = res?;
        if !threw {
            return Err(self.attach_file(
                FerriteError::new(
                    "E030",
                    "`catch` on a call that cannot fail",
                    span.line,
                    span.col,
                )
                .fix("remove `catch` — this call never throws")
                .rule("§6"),
            ));
        }
        self.push_scope();
        self.define(
            errname,
            Binding {
                ty: Type::Str,
                mut_: false,
                line: err_line,
                decl_col: err_col,
                is_param: false,
                moved: false,
                moved_line: None,
                moved_end_line: None,
                moved_end_col: None,
            },
            err_line,
            err_col,
        )?;
        let (ft, fc) = self.expr(fallback)?;
        let ft = self.expect_type(
            &ft,
            &t,
            fallback.span,
            "the catch fallback must match the success type",
        )?;
        self.consume(fallback, &ft)?;
        self.pop_scope();
        Ok((
            t,
            format!(
                "match ({}) {{ Ok(__ferrite_ok) => __ferrite_ok, Err({}) => ({}) }}",
                c, errname, fc
            ),
        ))
    }

    // ---- match & struct literals
    fn unique_enum_for_variant(&self, vname: &str) -> Option<String> {
        let mut found: Option<String> = None;
        for (ename, item) in &self.items {
            if let TopItem::Enum(en) = item {
                if en.variants.iter().any(|(v, _)| v == vname) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(ename.clone());
                }
            }
        }
        found
    }

    fn ex_spawn(&mut self, span: Span, body: &[Stmt]) -> Result<(Type, String), FerriteError> {
        self.runtime.concurrency = true;
        let prev_throws = self.cur_throws;
        let prev_loop = self.loop_depth;
        let prev_in_spawn = self.in_spawn;
        let prev_outer = self.spawn_outer_scopes;
        let prev_captures = std::mem::take(&mut self.spawn_captures);

        let snap = self.snapshot();
        let outer_n = self.scopes.len();
        self.cur_throws = false;
        self.loop_depth = 0;
        self.in_spawn = true;
        self.spawn_outer_scopes = Some(outer_n);
        self.push_scope();
        let body_res = self.stmts(body, 2);
        self.pop_scope();
        self.restore(&snap);

        self.cur_throws = prev_throws;
        self.loop_depth = prev_loop;
        self.in_spawn = prev_in_spawn;
        self.spawn_outer_scopes = prev_outer;
        let captured = std::mem::replace(&mut self.spawn_captures, prev_captures);

        let body_code = body_res?;
        for (si, name) in captured {
            if let Some(sc) = self.scopes.get_mut(si) {
                if let Some(b) = sc.get_mut(&name) {
                    b.moved = true;
                    b.moved_line = Some(span.line);
                    b.moved_end_line = None;
                    b.moved_end_col = None;
                }
            }
            if let Some(parent_outer) = self.spawn_outer_scopes {
                if si < parent_outer
                    && !self
                        .spawn_captures
                        .iter()
                        .any(|(s, n)| *s == si && n == &name)
                {
                    self.spawn_captures.push((si, name));
                }
            }
        }
        Ok((
            Type::Task,
            format!(
                "__FerriteTask::from_handle(std::thread::spawn(move || {{\n{}\n    }}))",
                body_code
            ),
        ))
    }

    fn ex_match(
        &mut self,
        span: Span,
        subject: &Expr,
        arms: &[(MatchPat, MatchBody)],
    ) -> Result<(Type, String), FerriteError> {
        let (ty, code) = self.expr(subject)?;
        let ty = self.concrete(ty, subject.span)?;
        let (ename, vdef, builtin_kind): (String, Vec<(String, Vec<Type>)>, u8) = match &ty {
            Type::Maybe(inner) => (
                "Maybe".into(),
                vec![
                    ("Some".into(), vec![(**inner).clone()]),
                    ("None".into(), vec![]),
                ],
                1,
            ),
            Type::Json => {
                self.runtime.json = true;
                (
                    "Json".into(),
                    vec![
                        ("Null".into(), vec![]),
                        ("Bool".into(), vec![Type::Bool]),
                        ("Num".into(), vec![Type::Float]),
                        ("Str".into(), vec![Type::Str]),
                        ("Arr".into(), vec![Type::list(Type::Json)]),
                        ("Obj".into(), vec![Type::map(Type::Str, Type::Json)]),
                    ],
                    2,
                )
            }
            Type::User(name) => match self.items.get(name) {
                Some(TopItem::Enum(en)) => (name.clone(), en.variants.clone(), 0),
                _ => return Err(self.non_enum_match_err(&ty, span)),
            },
            _ => return Err(self.non_enum_match_err(&ty, span)),
        };

        self.consume(subject, &ty)?;
        let mut seen: HashSet<String> = HashSet::new();
        let mut arm_codes = Vec::new();
        let mut result_ty: Option<Type> = None;
        let mut has_wild = false;
        let mut arm_move_snaps = Vec::new();

        for (pat, expr_node) in arms {
            let (pline, pcol) = match pat {
                MatchPat::Wild { line, col } => (*line, *col),
                MatchPat::Variant { line, col, .. } => (*line, *col),
            };
            if has_wild {
                return Err(self.attach_file(
                    FerriteError::new("E028", "arm after `_` is unreachable", pline, pcol)
                        .fix("put the `_ => ...` arm last")
                        .rule("§7"),
                ));
            }
            let (pat_code, binds, payload_types): (String, Vec<(String, usize, usize)>, Vec<Type>) =
                match pat {
                    MatchPat::Wild { .. } => {
                        has_wild = true;
                        ("_".into(), vec![], vec![])
                    }
                    MatchPat::Variant {
                        enum_name,
                        variant,
                        binds,
                        ..
                    } => {
                        if enum_name != &ename {
                            return Err(self.attach_file(
                                FerriteError::new(
                                    "E010",
                                    format!(
                                        "pattern uses `{}`, but the value is `{}`",
                                        enum_name, ename
                                    ),
                                    pline,
                                    pcol,
                                )
                                .fix(format!("write `{}.{}`", ename, variant))
                                .rule("§7"),
                            ));
                        }
                        let Some((_, ptypes)) = vdef.iter().find(|(v, _)| v == variant) else {
                            let cands: Vec<String> = vdef.iter().map(|(v, _)| v.clone()).collect();
                            let sug = suggest(variant, &cands);
                            let fix = if sug.is_empty() {
                                format!("variants: {}", cands.join(", "))
                            } else {
                                sug.trim().to_string()
                            };
                            return Err(self.attach_file(
                                FerriteError::new(
                                    "E011",
                                    format!("`{}` has no variant `{}`", ename, variant),
                                    pline,
                                    pcol,
                                )
                                .fix(fix)
                                .rule("§4"),
                            ));
                        };
                        if !seen.insert(variant.clone()) {
                            return Err(self.attach_file(
                                FerriteError::new(
                                    "E028",
                                    format!("duplicate arm for `{}.{}`", ename, variant),
                                    pline,
                                    pcol,
                                )
                                .fix("each variant appears at most once")
                                .rule("§7"),
                            ));
                        }
                        if binds.len() != ptypes.len() {
                            let names = (0..ptypes.len())
                                .map(|i| format!("v{}", i + 1))
                                .collect::<Vec<_>>()
                                .join(", ");
                            let fix = if ptypes.is_empty() {
                                format!("write `{}.{}` with no parentheses", ename, variant)
                            } else {
                                format!("write `{}.{}({})`", ename, variant, names)
                            };
                            return Err(self.attach_file(
                                FerriteError::new(
                                    "E013",
                                    format!(
                                        "`{}.{}` has {} payload(s), pattern binds {}",
                                        ename,
                                        variant,
                                        ptypes.len(),
                                        binds.len()
                                    ),
                                    pline,
                                    pcol,
                                )
                                .fix(fix)
                                .rule("§7"),
                            ));
                        }
                        let pc = if builtin_kind == 1 {
                            if binds.is_empty() {
                                "None".into()
                            } else {
                                format!(
                                    "Some({})",
                                    binds
                                        .iter()
                                        .map(|b| b.0.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )
                            }
                        } else if builtin_kind == 2 {
                            if binds.is_empty() {
                                format!("__FerriteJson::{}", variant)
                            } else {
                                format!(
                                    "__FerriteJson::{}({})",
                                    variant,
                                    binds
                                        .iter()
                                        .map(|b| b.0.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )
                            }
                        } else if binds.is_empty() {
                            format!("{}::{}", ename, variant)
                        } else {
                            format!(
                                "{}::{}({})",
                                ename,
                                variant,
                                binds
                                    .iter()
                                    .map(|b| b.0.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        };
                        (pc, binds.clone(), ptypes.clone())
                    }
                };

            let snap = self.snapshot();
            self.push_scope();
            for ((bname, bline, bcol), pty) in binds.iter().zip(payload_types.iter()) {
                if bname == "_" {
                    continue;
                }
                self.define(
                    bname,
                    Binding {
                        ty: pty.clone(),
                        mut_: false,
                        line: *bline,
                        decl_col: *bcol,
                        is_param: false,
                        moved: false,
                        moved_line: None,
                        moved_end_line: None,
                        moved_end_col: None,
                    },
                    *bline,
                    *bcol,
                )?;
            }
            let (at, ac, arm_span) = match expr_node {
                MatchBody::Expr(enode) => {
                    let (at, ac) = self.expr(enode)?;
                    self.consume(enode, &at)?;
                    (at, format!("({})", ac), enode.span)
                }
                MatchBody::Block(bstmts) => {
                    let body_code = self.stmts(bstmts, 2)?;
                    let bspan = bstmts.first().map(|s| s.span).unwrap_or(span);
                    (Type::Unit, format!("{{ {} }}", body_code), bspan)
                }
            };
            self.pop_scope();
            result_ty = Some(match result_ty {
                None => at,
                Some(prev) => self.expect_type(
                    &at,
                    &prev,
                    arm_span,
                    "all match arms must have the same type",
                )?,
            });
            let arm_moves = self.snapshot();
            self.restore(&snap);
            arm_move_snaps.push(arm_moves);
            arm_codes.push(format!("{} => {},", pat_code, ac));
        }

        for ams in &arm_move_snaps {
            self.merge_branch(ams);
        }

        if !has_wild {
            let missing: Vec<&(String, Vec<Type>)> =
                vdef.iter().filter(|(v, _)| !seen.contains(v)).collect();
            if !missing.is_empty() {
                let mnames: Vec<&str> = missing.iter().map(|(v, _)| v.as_str()).collect();
                let stubs: Vec<String> = missing
                    .iter()
                    .map(|(v, ps)| {
                        if ps.is_empty() {
                            format!("{}.{} => ...", ename, v)
                        } else {
                            let ns = (0..ps.len())
                                .map(|i| format!("v{}", i + 1))
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!("{}.{}({}) => ...", ename, v, ns)
                        }
                    })
                    .collect();
                return Err(self.attach_file(
                    FerriteError::new(
                        "E014",
                        format!("match is not exhaustive: missing {}", mnames.join(", ")),
                        span.line,
                        span.col,
                    )
                    .why("every variant must be handled; there is no implicit default")
                    .fix(format!(
                        "add arms: {}   (or a catch-all `_ => ...`)",
                        stubs.join(", ")
                    ))
                    .rule("§7"),
                ));
            }
        }

        let res = self.concrete(result_ty.unwrap_or(Type::Unit), span)?;
        Ok((
            res,
            format!("match ({}) {{ {} }}", code, arm_codes.join(" ")),
        ))
    }

    fn non_enum_match_err(&self, ty: &Type, span: Span) -> FerriteError {
        let fix = match ty {
            Type::Map(_, _) => {
                "use if/else for maps, or `.get(key)` which returns a Maybe you can match"
            }
            Type::List(_) => "use if/else for lists; match works on enum values and Maybe",
            _ => "match works on enum values and Maybe; use if/else for other types",
        };
        self.attach_file(
            FerriteError::new(
                "E025",
                format!("match needs an enum or Maybe value, got {}", ty.tstr()),
                span.line,
                span.col,
            )
            .fix(fix)
            .rule("§7"),
        )
    }

    fn ex_structlit(
        &mut self,
        span: Span,
        name: &str,
        fields: &[(String, Expr, usize, usize)],
    ) -> Result<(Type, String), FerriteError> {
        let Some(TopItem::Struct(st)) = self.items.get(name).cloned() else {
            let cands: Vec<String> = self
                .items
                .iter()
                .filter(|(_, v)| matches!(v, TopItem::Struct(_)))
                .map(|(k, _)| k.clone())
                .collect();
            let sug = suggest(name, &cands);
            let fix = if sug.is_empty() {
                "define it: `struct Name { field: Type }`".into()
            } else {
                sug.trim().to_string()
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E011",
                    format!("unknown struct `{}`", name),
                    span.line,
                    span.col,
                )
                .fix(fix)
                .rule("§4"),
            ));
        };
        let want: HashMap<&str, &Type> = st.fields.iter().map(|(f, t)| (f.as_str(), t)).collect();
        let got_names: HashSet<&str> = fields.iter().map(|(f, _, _, _)| f.as_str()).collect();
        let missing: Vec<(&str, &Type)> = st
            .fields
            .iter()
            .filter(|(f, _)| !got_names.contains(f.as_str()))
            .map(|(f, t)| (f.as_str(), t))
            .collect();
        let unknown: Vec<&str> = fields
            .iter()
            .filter(|(f, _, _, _)| !want.contains_key(f.as_str()))
            .map(|(f, _, _, _)| f.as_str())
            .collect();
        if !missing.is_empty() || !unknown.is_empty() {
            let mut parts = Vec::new();
            if !missing.is_empty() {
                parts.push(format!(
                    "missing: {}",
                    missing
                        .iter()
                        .map(|(f, t)| format!("{}: {}", f, t.tstr()))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if !unknown.is_empty() {
                let cands: Vec<String> = st.fields.iter().map(|(f, _)| f.clone()).collect();
                parts.push(format!(
                    "unknown: {}{}",
                    unknown.join(", "),
                    suggest(unknown[0], &cands)
                ));
            }
            return Err(self.attach_file(
                FerriteError::new(
                    "E020",
                    format!("fields of `{}` do not match its definition", name),
                    span.line,
                    span.col,
                )
                .why(format!(
                    "{} has exactly: {}",
                    name,
                    st.fields
                        .iter()
                        .map(|(f, t)| format!("{}: {}", f, t.tstr()))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
                .fix(parts.join("; "))
                .rule("§4"),
            ));
        }
        let mut codes = Vec::with_capacity(fields.len());
        for (fname, fexpr, _, _) in fields {
            let (t, c) = self.expr(fexpr)?;
            let expected = want[fname.as_str()];
            let t = self.expect_type(&t, expected, fexpr.span, &format!("field `{}`", fname))?;
            self.consume(fexpr, &t)?;
            codes.push(format!("{}: ({})", fname, c));
        }
        Ok((
            Type::User(name.to_string()),
            format!("{} {{ {} }}", name, codes.join(", ")),
        ))
    }

    // ---- methods (the entire stdlib surface)
    fn ex_method(
        &mut self,
        span: Span,
        recv: &Expr,
        name: &str,
        name_span: Span,
        args: &[Expr],
    ) -> Result<(Type, String), FerriteError> {
        if let ExprKind::Ident(rname) = &recv.kind {
            if rname == "Maybe" {
                return self.maybe_variant(span, name, args);
            }
            if rname == "Json" {
                return self.json_variant(span, name, args);
            }
            if let Some(TopItem::Enum(en)) = self.items.get(rname).cloned() {
                return self.variant_value(&en, name, args, span);
            }
        }
        let (rt, rc) = self.expr(recv)?;
        let rt = self.concrete(rt, recv.span)?;

        if let Type::User(ename) = &rt {
            if let Some(TopItem::Enum(en)) = self.items.get(ename) {
                if name == "clone" && args.is_empty() {
                    return Ok((rt, format!("({}).clone()", rc)));
                }
                let first_v = en
                    .variants
                    .first()
                    .map(|(v, _)| v.as_str())
                    .unwrap_or("Variant");
                return Err(self.attach_file(
                    FerriteError::new(
                        "E012",
                        format!(
                            "enums have no methods except clone; read `{}` with `match`",
                            ename
                        ),
                        span.line,
                        span.col,
                    )
                    .fix(format!(
                        "match value {{ {}.{} => ..., ... }}",
                        ename, first_v
                    ))
                    .rule("§7"),
                ));
            }
        }

        let specs = self.method_specs(&rt);
        let Some(spec) = specs.iter().find(|s| s.name == name) else {
            if rt.is_copy() && name == "clone" {
                let mut err = FerriteError::new(
                    "E012",
                    format!(
                        "{} copies automatically; `.clone()` is unnecessary",
                        rt.tstr()
                    ),
                    span.line,
                    span.col,
                )
                .fix("remove `.clone()`")
                .rule("§5 rule 2");
                if self.cur_file.is_none() {
                    err = err.with_auto_fix(AutoFix {
                        kind: "remove_clone".into(),
                        description: "Remove unnecessary `.clone()` on Copy type".into(),
                        line: recv.span.end_line,
                        col: recv.span.end_col,
                        end_line: span.end_line,
                        end_col: span.end_col,
                        replacement: String::new(),
                    });
                }
                return Err(self.attach_file(err));
            }
            let mut avail: Vec<String> = specs.iter().map(|s| s.name.to_string()).collect();
            avail.sort();
            let alias = method_alias(&rt, name);
            let sug = if let Some(al) = alias {
                format!(" did you mean: {}?", al)
            } else {
                suggest(name, &avail)
            };
            let fix = if matches!(rt, Type::Maybe(_)) && name == "unwrap" {
                "use `.unwrap_or(default)`, `try x.or_throw(\"msg\")`, or `match x { Maybe.Some(v) => ..., Maybe.None => ... }`".into()
            } else if rt == Type::Bool && name == "not" {
                "write prefix `not <expr>` instead of `<expr>.not()`".into()
            } else if sug.is_empty() {
                format!("use one of: {}", avail.join(", "))
            } else {
                sug.trim().to_string()
            };
            let mut err = FerriteError::new(
                "E012",
                format!("`{}` has no method `{}`", rt.tstr(), name),
                span.line,
                span.col,
            )
            .why(format!("available: {}", avail.join(", ")))
            .fix(fix)
            .rule("§8");
            // Unambiguous alias or typo auto-fix
            if self.cur_file.is_none() {
                let best_fix: Option<String> = if let Some(al) = alias {
                    if avail.iter().any(|a| a == al) {
                        Some(al.to_string())
                    } else {
                        None
                    }
                } else {
                    let matches = close_matches(name, &avail, 2, 0.58);
                    if matches.len() == 1
                        || (matches.len() == 2
                            && similarity(name, &matches[0]) - similarity(name, &matches[1])
                                >= 0.12)
                    {
                        Some(matches[0].clone())
                    } else {
                        None
                    }
                };
                if let Some(best) = best_fix {
                    err = err.with_auto_fix(AutoFix {
                        kind: "rename_method".into(),
                        description: format!("Replace `.{}()` with `.{}()`", name, best),
                        line: name_span.line,
                        col: name_span.col,
                        end_line: name_span.end_line,
                        end_col: name_span.end_col,
                        replacement: best,
                    });
                }
            }
            return Err(self.attach_file(err));
        };

        self.record_hover(
            name_span,
            format!(
                "{}.{}({}) -> {}{}",
                rt.tstr(),
                spec.name,
                spec.atypes
                    .iter()
                    .map(|t| t.tstr())
                    .collect::<Vec<_>>()
                    .join(", "),
                spec.ret.tstr(),
                if spec.throws { " throws" } else { "" }
            ),
        );

        if args.len() != spec.atypes.len() {
            let sig = format!(
                ".{}({}) -> {}",
                name,
                spec.atypes
                    .iter()
                    .map(|t| t.tstr())
                    .collect::<Vec<_>>()
                    .join(", "),
                spec.ret.tstr()
            );
            return Err(self.attach_file(
                FerriteError::new(
                    "E013",
                    format!(
                        "`{}` takes {} argument(s), got {}",
                        name,
                        spec.atypes.len(),
                        args.len()
                    ),
                    span.line,
                    span.col,
                )
                .fix(sig)
                .rule("§8"),
            ));
        }
        if spec.needs_mut {
            self.mut_check(recv, &format!(".{}() needs a mutable value", name))?;
        }
        let mut acodes = Vec::with_capacity(args.len());
        for (arg, want) in args.iter().zip(spec.atypes.iter()) {
            let (t, c) = self.expr(arg)?;
            self.expect_type(&t, want, arg.span, &format!("argument of .{}()", name))?;
            acodes.push(c);
        }
        if spec.consumes_args {
            for (arg, want) in args.iter().zip(spec.atypes.iter()) {
                self.consume(arg, want)?;
            }
        }
        if spec.throws && !self.allow_throws {
            let fix = if self.cur_throws {
                format!("propagate: `try x.{}(...)`", name)
            } else {
                format!(
                    "handle it: `catch x.{}(...) {{ e => <fallback> }}`, or add `throws` to this function and use `try`",
                    name
                )
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E007",
                    format!("`.{}()` can fail but the error is not handled", name),
                    span.line,
                    span.col,
                )
                .why(format!(".{}() is declared `throws`", name))
                .fix(fix)
                .rule("§6"),
            ));
        }
        let code = self.emit_method(&rt, name, &rc, &acodes);
        self.last_call_threw = spec.throws;
        Ok((spec.ret.clone(), code))
    }

    fn json_variant(
        &mut self,
        span: Span,
        name: &str,
        args: &[Expr],
    ) -> Result<(Type, String), FerriteError> {
        self.runtime.json = true;
        if name == "Null" {
            if !args.is_empty() {
                return Err(self.attach_file(
                    FerriteError::new(
                        "E013",
                        "`Json.Null` takes no arguments",
                        span.line,
                        span.col,
                    )
                    .fix("write `Json.Null`")
                    .rule("§3"),
                ));
            }
            return Ok((Type::Json, "__FerriteJson::Null".into()));
        }
        let expected = match name {
            "Bool" => Some(Type::Bool),
            "Num" => Some(Type::Float),
            "Str" => Some(Type::Str),
            "Arr" => Some(Type::list(Type::Json)),
            "Obj" => Some(Type::map(Type::Str, Type::Json)),
            _ => None,
        };
        let Some(want) = expected else {
            let sug = suggest(
                name,
                &[
                    "Null".into(),
                    "Bool".into(),
                    "Num".into(),
                    "Str".into(),
                    "Arr".into(),
                    "Obj".into(),
                ],
            );
            let fix = if sug.is_empty() {
                "use Json.Null, Json.Bool(b), Json.Num(f), Json.Str(s), Json.Arr(xs), or Json.Obj(m)".into()
            } else {
                sug.trim().to_string()
            };
            return Err(self.attach_file(
                FerriteError::new(
                    "E011",
                    format!("`Json` has no variant `{}`", name),
                    span.line,
                    span.col,
                )
                .fix(fix)
                .rule("§3"),
            ));
        };
        if args.len() != 1 {
            return Err(self.attach_file(
                FerriteError::new(
                    "E013",
                    format!("`Json.{}` takes 1 value", name),
                    span.line,
                    span.col,
                )
                .fix(format!("write `Json.{}({})`", name, want.tstr()))
                .rule("§3"),
            ));
        }
        let (t, c) = self.expr(&args[0])?;
        let t = self.expect_type(
            &t,
            &want,
            args[0].span,
            &format!("payload of Json.{}", name),
        )?;
        self.consume(&args[0], &t)?;
        Ok((Type::Json, format!("__FerriteJson::{}({})", name, c)))
    }

    fn maybe_variant(
        &mut self,
        span: Span,
        name: &str,
        args: &[Expr],
    ) -> Result<(Type, String), FerriteError> {
        if name == "Some" {
            if args.len() != 1 {
                return Err(self.attach_file(
                    FerriteError::new("E013", "`Maybe.Some` takes 1 value", span.line, span.col)
                        .fix("write `Maybe.Some(value)`")
                        .rule("§3"),
                ));
            }
            let (t, c) = self.expr(&args[0])?;
            let t = self.concrete(t, args[0].span)?;
            self.consume(&args[0], &t)?;
            return Ok((Type::maybe(t), format!("Some(({}))", c)));
        }
        if name == "None" {
            if !args.is_empty() {
                return Err(self.attach_file(
                    FerriteError::new("E013", "`Maybe.None` takes no values", span.line, span.col)
                        .fix("write `Maybe.None` (or `Maybe<Int>()` when the type is unknown)")
                        .rule("§3"),
                ));
            }
            return Ok((Type::maybe(Type::Unknown), "None".into()));
        }
        let sug = suggest(name, &["Some".into(), "None".into()]);
        let fix = if sug.is_empty() {
            "use `Maybe.Some(value)` or `Maybe.None`".into()
        } else {
            sug.trim().to_string()
        };
        Err(self.attach_file(
            FerriteError::new(
                "E011",
                format!("`Maybe` has no variant `{}`", name),
                span.line,
                span.col,
            )
            .fix(fix)
            .rule("§3"),
        ))
    }

    pub fn methods_for_type(&self, rt: &Type) -> Vec<(String, String)> {
        self.method_specs(rt)
            .into_iter()
            .map(|s| {
                (
                    s.name.to_string(),
                    format!(
                        ".{}({}) -> {}{}",
                        s.name,
                        s.atypes
                            .iter()
                            .map(|t| t.tstr())
                            .collect::<Vec<_>>()
                            .join(", "),
                        s.ret.tstr(),
                        if s.throws { " throws" } else { "" }
                    ),
                )
            })
            .collect()
    }

    fn method_specs(&self, rt: &Type) -> Vec<MethodSpec> {
        let mut out = Vec::new();
        let clone_spec = |t: &Type| MethodSpec {
            name: "clone",
            atypes: vec![],
            ret: t.clone(),
            needs_mut: false,
            throws: false,
            consumes_args: false,
        };
        match rt {
            Type::Str => {
                out.extend([
                    MethodSpec::ro("len", vec![], Type::Int),
                    MethodSpec::ro("is_empty", vec![], Type::Bool),
                    clone_spec(rt),
                    MethodSpec::ro("to_upper", vec![], Type::Str),
                    MethodSpec::ro("to_lower", vec![], Type::Str),
                    MethodSpec::ro("trim", vec![], Type::Str),
                    MethodSpec::ro("replace", vec![Type::Str, Type::Str], Type::Str),
                    MethodSpec::ro("contains", vec![Type::Str], Type::Bool),
                    MethodSpec::ro("starts_with", vec![Type::Str], Type::Bool),
                    MethodSpec::ro("ends_with", vec![Type::Str], Type::Bool),
                    MethodSpec::ro("split", vec![Type::Str], Type::list(Type::Str)),
                    MethodSpec::ro("lines", vec![], Type::list(Type::Str)),
                    MethodSpec::ro("chars", vec![], Type::list(Type::Str)),
                    MethodSpec::throws("slice", vec![Type::Int, Type::Int], Type::Str),
                    MethodSpec::throws("parse_int", vec![], Type::Int),
                    MethodSpec::throws("parse_float", vec![], Type::Float),
                ]);
            }
            Type::Int => {
                out.extend([
                    MethodSpec::ro("to_str", vec![], Type::Str),
                    MethodSpec::ro("to_float", vec![], Type::Float),
                    MethodSpec::ro("abs", vec![], Type::Int),
                    MethodSpec::ro("min", vec![Type::Int], Type::Int),
                    MethodSpec::ro("max", vec![Type::Int], Type::Int),
                ]);
            }
            Type::Float => {
                out.extend([
                    MethodSpec::ro("to_str", vec![], Type::Str),
                    MethodSpec::ro("abs", vec![], Type::Float),
                    MethodSpec::ro("sqrt", vec![], Type::Float),
                    MethodSpec::ro("floor", vec![], Type::Int),
                    MethodSpec::ro("ceil", vec![], Type::Int),
                    MethodSpec::ro("round", vec![], Type::Int),
                    MethodSpec::ro("min", vec![Type::Float], Type::Float),
                    MethodSpec::ro("max", vec![Type::Float], Type::Float),
                ]);
            }
            Type::Bool => {
                out.push(MethodSpec::ro("to_str", vec![], Type::Str));
            }
            Type::List(t) => {
                let inner = (**t).clone();
                out.extend([
                    MethodSpec::ro("len", vec![], Type::Int),
                    MethodSpec::ro("is_empty", vec![], Type::Bool),
                    MethodSpec {
                        name: "push",
                        atypes: vec![inner.clone()],
                        ret: Type::Unit,
                        needs_mut: true,
                        throws: false,
                        consumes_args: true,
                    },
                    MethodSpec {
                        name: "pop",
                        atypes: vec![],
                        ret: inner.clone(),
                        needs_mut: true,
                        throws: true,
                        consumes_args: false,
                    },
                    MethodSpec::ro("get", vec![Type::Int], Type::maybe(inner.clone())),
                    MethodSpec {
                        name: "remove",
                        atypes: vec![Type::Int],
                        ret: inner.clone(),
                        needs_mut: true,
                        throws: true,
                        consumes_args: false,
                    },
                    MethodSpec::throws(
                        "slice",
                        vec![Type::Int, Type::Int],
                        Type::list(inner.clone()),
                    ),
                    MethodSpec::mut_ro("clear", vec![], Type::Unit),
                    clone_spec(rt),
                    MethodSpec::ro("first", vec![], Type::maybe(inner.clone())),
                    MethodSpec::ro("last", vec![], Type::maybe(inner.clone())),
                    MethodSpec::mut_ro("reverse", vec![], Type::Unit),
                ]);
                if inner.comparable() {
                    out.push(MethodSpec::ro("contains", vec![inner.clone()], Type::Bool));
                }
                if inner == Type::Str {
                    out.push(MethodSpec::ro("join", vec![Type::Str], Type::Str));
                }
                if matches!(inner, Type::Int | Type::Float | Type::Str | Type::Bool) {
                    out.push(MethodSpec::mut_ro("sort", vec![], Type::Unit));
                }
            }
            Type::Maybe(t) => {
                let inner = (**t).clone();
                out.extend([
                    MethodSpec::ro("is_some", vec![], Type::Bool),
                    MethodSpec::ro("is_none", vec![], Type::Bool),
                    MethodSpec::ro("unwrap_or", vec![inner.clone()], inner.clone()),
                    MethodSpec::throws("or_throw", vec![Type::Str], inner),
                    clone_spec(rt),
                ]);
            }
            Type::Map(k, v) => {
                let kt = (**k).clone();
                let vt = (**v).clone();
                out.extend([
                    MethodSpec::ro("len", vec![], Type::Int),
                    MethodSpec::ro("is_empty", vec![], Type::Bool),
                    MethodSpec {
                        name: "insert",
                        atypes: vec![kt.clone(), vt.clone()],
                        ret: Type::Unit,
                        needs_mut: true,
                        throws: false,
                        consumes_args: true,
                    },
                    MethodSpec::ro("get", vec![kt.clone()], Type::maybe(vt.clone())),
                    MethodSpec::mut_ro("remove", vec![kt.clone()], Type::maybe(vt.clone())),
                    MethodSpec::ro("contains_key", vec![kt.clone()], Type::Bool),
                    MethodSpec::ro("keys", vec![], Type::list(kt)),
                    MethodSpec::ro("values", vec![], Type::list(vt)),
                    MethodSpec::mut_ro("clear", vec![], Type::Unit),
                    clone_spec(rt),
                ]);
            }
            Type::Set(t) => {
                let inner = (**t).clone();
                out.extend([
                    MethodSpec::ro("len", vec![], Type::Int),
                    MethodSpec::ro("is_empty", vec![], Type::Bool),
                    MethodSpec {
                        name: "insert",
                        atypes: vec![inner.clone()],
                        ret: Type::Unit,
                        needs_mut: true,
                        throws: false,
                        consumes_args: true,
                    },
                    MethodSpec::mut_ro("remove", vec![inner.clone()], Type::Bool),
                    MethodSpec::ro("contains", vec![inner.clone()], Type::Bool),
                    MethodSpec::ro("to_list", vec![], Type::list(inner)),
                    MethodSpec::mut_ro("clear", vec![], Type::Unit),
                    clone_spec(rt),
                ]);
            }
            Type::Arena(t) => {
                let inner = (**t).clone();
                out.extend([
                    MethodSpec {
                        name: "add",
                        atypes: vec![inner.clone()],
                        ret: Type::handle(inner.clone()),
                        needs_mut: true,
                        throws: false,
                        consumes_args: true,
                    },
                    MethodSpec::ro(
                        "get",
                        vec![Type::handle(inner.clone())],
                        Type::maybe(inner.clone()),
                    ),
                    MethodSpec {
                        name: "set",
                        atypes: vec![Type::handle(inner.clone()), inner.clone()],
                        ret: Type::Bool,
                        needs_mut: true,
                        throws: false,
                        consumes_args: true,
                    },
                    MethodSpec::ro("len", vec![], Type::Int),
                    MethodSpec::ro("is_empty", vec![], Type::Bool),
                    MethodSpec::ro("handles", vec![], Type::list(Type::handle(inner))),
                    clone_spec(rt),
                ]);
            }
            Type::Handle(_) => {
                out.push(MethodSpec::ro("id", vec![], Type::Int));
            }
            Type::Json => {
                out.extend([
                    MethodSpec::ro("is_null", vec![], Type::Bool),
                    MethodSpec::ro("as_bool", vec![], Type::maybe(Type::Bool)),
                    MethodSpec::ro("as_num", vec![], Type::maybe(Type::Float)),
                    MethodSpec::ro("as_int", vec![], Type::maybe(Type::Int)),
                    MethodSpec::ro("as_str", vec![], Type::maybe(Type::Str)),
                    MethodSpec::ro("as_arr", vec![], Type::maybe(Type::list(Type::Json))),
                    MethodSpec::ro(
                        "as_obj",
                        vec![],
                        Type::maybe(Type::map(Type::Str, Type::Json)),
                    ),
                    MethodSpec::ro("get", vec![Type::Str], Type::maybe(Type::Json)),
                    MethodSpec::ro("at", vec![Type::Int], Type::maybe(Type::Json)),
                    MethodSpec::ro("to_str", vec![], Type::Str),
                    clone_spec(rt),
                ]);
            }
            Type::Channel(t) => {
                let inner = (**t).clone();
                out.extend([
                    MethodSpec {
                        name: "send",
                        atypes: vec![inner.clone()],
                        ret: Type::Unit,
                        needs_mut: false,
                        throws: false,
                        consumes_args: true,
                    },
                    MethodSpec::throws("recv", vec![], inner.clone()),
                    MethodSpec::ro("try_recv", vec![], Type::maybe(inner)),
                    MethodSpec::ro("close", vec![], Type::Unit),
                    MethodSpec::ro("is_closed", vec![], Type::Bool),
                    MethodSpec::ro("len", vec![], Type::Int),
                    clone_spec(rt),
                ]);
            }
            Type::Task => {
                out.extend([
                    MethodSpec::ro("join", vec![], Type::Unit),
                    MethodSpec::ro("is_done", vec![], Type::Bool),
                    clone_spec(rt),
                ]);
            }
            Type::TcpListener => {
                out.extend([
                    MethodSpec::ro("local_addr", vec![], Type::Str),
                    MethodSpec::throws("accept", vec![], Type::TcpStream),
                    clone_spec(rt),
                ]);
            }
            Type::TcpStream => {
                out.extend([
                    MethodSpec::ro("peer_addr", vec![], Type::Str),
                    MethodSpec::throws("write_str", vec![Type::Str], Type::Unit),
                    MethodSpec::throws("read_line", vec![], Type::maybe(Type::Str)),
                    MethodSpec::throws("read_all", vec![], Type::Str),
                    MethodSpec::ro("close", vec![], Type::Unit),
                    clone_spec(rt),
                ]);
            }
            Type::HttpRes => {
                out.extend([
                    MethodSpec::ro("status", vec![], Type::Int),
                    MethodSpec::ro("body", vec![], Type::Str),
                    MethodSpec::ro("header", vec![Type::Str], Type::maybe(Type::Str)),
                    MethodSpec::throws("json", vec![], Type::Json),
                    clone_spec(rt),
                ]);
            }
            Type::User(sname) => {
                if matches!(self.items.get(sname), Some(TopItem::Struct(_))) {
                    out.push(clone_spec(rt));
                }
            }
            _ => {}
        }
        out
    }

    fn emit_method(&mut self, rt: &Type, name: &str, r: &str, a: &[String]) -> String {
        if name == "clone" {
            return format!("({}).clone()", r);
        }
        match rt {
            Type::Str => match name {
                "len" => format!("({}).len() as i64", r),
                "is_empty" => format!("({}).is_empty()", r),
                "to_upper" => format!("({}).to_uppercase()", r),
                "to_lower" => format!("({}).to_lowercase()", r),
                "trim" => format!("({}).trim().to_string()", r),
                "replace" => format!("({}).replace(({}).as_str(), ({}).as_str())", r, a[0], a[1]),
                "contains" => format!("({}).contains(({}).as_str())", r, a[0]),
                "starts_with" => format!("({}).starts_with(({}).as_str())", r, a[0]),
                "ends_with" => format!("({}).ends_with(({}).as_str())", r, a[0]),
                "split" => format!(
                    "({}).split(({}).as_str()).map(|__p| __p.to_string()).collect::<Vec<String>>()",
                    r, a[0]
                ),
                "lines" => format!(
                    "({}).lines().map(|__l| __l.to_string()).collect::<Vec<String>>()",
                    r
                ),
                "chars" => format!(
                    "({}).chars().map(|__c| __c.to_string()).collect::<Vec<String>>()",
                    r
                ),
                "slice" => {
                    self.runtime.str_slice = true;
                    format!("__ferrite_str_slice(&({}), ({}), ({}))", r, a[0], a[1])
                }
                "parse_int" => format!(
                    "(|__s: &String| __s.parse::<i64>().map_err(|_| format!(\"cannot parse {{:?}} as Int\", __s)))(&({}))",
                    r
                ),
                "parse_float" => format!(
                    "(|__s: &String| __s.parse::<f64>().map_err(|_| format!(\"cannot parse {{:?}} as Float\", __s)))(&({}))",
                    r
                ),
                _ => unreachable!(),
            },
            Type::Int => match name {
                "to_str" => format!("({}).to_string()", r),
                "to_float" => format!("(({}) as f64)", r),
                "abs" => format!("({}).abs()", r),
                "min" => format!("({}).min({})", r, a[0]),
                "max" => format!("({}).max({})", r, a[0]),
                _ => unreachable!(),
            },
            Type::Float => match name {
                "to_str" => format!("({}).to_string()", r),
                "abs" => format!("({}).abs()", r),
                "sqrt" => format!("({}).sqrt()", r),
                "floor" => format!("(({}).floor() as i64)", r),
                "ceil" => format!("(({}).ceil() as i64)", r),
                "round" => format!("(({}).round() as i64)", r),
                "min" => format!("({}).min({})", r, a[0]),
                "max" => format!("({}).max({})", r, a[0]),
                _ => unreachable!(),
            },
            Type::Bool => format!("({}).to_string()", r),
            Type::List(t) => match name {
                "len" => format!("({}).len() as i64", r),
                "is_empty" => format!("({}).is_empty()", r),
                "push" => format!("({}).push({})", r, a[0]),
                "pop" => format!("({}).pop().ok_or_else(|| \"pop from empty list\".to_string())", r),
                "get" => format!(
                    "(|__v: &Vec<{}>, __i: i64| if __i < 0 {{ None }} else {{ __v.get(__i as usize).cloned() }})(&({}), ({}))",
                    t.rtype(), r, a[0]
                ),
                "remove" => {
                    self.runtime.list_remove = true;
                    format!("__ferrite_list_remove(&mut ({}), ({}))", r, a[0])
                }
                "slice" => {
                    self.runtime.list_slice = true;
                    format!("__ferrite_list_slice(&({}), ({}), ({}))", r, a[0], a[1])
                }
                "clear" => format!("{{ ({}).clear(); }}", r),
                "first" => format!("({}).first().cloned()", r),
                "last" => format!("({}).last().cloned()", r),
                "reverse" => format!("{{ ({}).reverse(); }}", r),
                "contains" => format!("({}).contains(&({}))", r, a[0]),
                "join" => format!("({}).join(({}).as_str())", r, a[0]),
                "sort" => {
                    if **t == Type::Float {
                        format!("{{ ({}).sort_by(|__a, __b| __a.partial_cmp(__b).unwrap_or(std::cmp::Ordering::Equal)); }}", r)
                    } else {
                        format!("{{ ({}).sort(); }}", r)
                    }
                }
                _ => unreachable!(),
            },
            Type::Maybe(_) => match name {
                "is_some" => format!("({}).is_some()", r),
                "is_none" => format!("({}).is_none()", r),
                "unwrap_or" => format!("({}).clone().unwrap_or(({}).clone())", r, a[0]),
                "or_throw" => format!("({}).clone().ok_or_else(|| ({}).clone())", r, a[0]),
                _ => unreachable!(),
            },
            Type::Map(k, v) => match name {
                "len" => format!("({}).len() as i64", r),
                "is_empty" => format!("({}).is_empty()", r),
                "insert" => format!("{{ ({}).insert(({}), ({})); }}", r, a[0], a[1]),
                "get" => format!("({}).get(&({})).cloned()", r, a[0]),
                "remove" => format!("({}).remove(&({}))", r, a[0]),
                "contains_key" => format!("({}).contains_key(&({}))", r, a[0]),
                "keys" => format!("({}).keys().cloned().collect::<Vec<{}>>()", r, k.rtype()),
                "values" => format!("({}).values().cloned().collect::<Vec<{}>>()", r, v.rtype()),
                "clear" => format!("{{ ({}).clear(); }}", r),
                _ => unreachable!(),
            },
            Type::Set(t) => match name {
                "len" => format!("({}).len() as i64", r),
                "is_empty" => format!("({}).is_empty()", r),
                "insert" => format!("{{ ({}).insert(({})); }}", r, a[0]),
                "remove" => format!("({}).remove(&({}))", r, a[0]),
                "contains" => format!("({}).contains(&({}))", r, a[0]),
                "to_list" => format!("({}).iter().cloned().collect::<Vec<{}>>()", r, t.rtype()),
                "clear" => format!("{{ ({}).clear(); }}", r),
                _ => unreachable!(),
            },
            Type::Arena(_) => match name {
                "add" => format!("({}).add(({}))", r, a[0]),
                "get" => format!("({}).get(({}))", r, a[0]),
                "set" => format!("({}).set(({}), ({}))", r, a[0], a[1]),
                "len" => format!("({}).len()", r),
                "is_empty" => format!("({}).is_empty()", r),
                "handles" => format!("({}).handles()", r),
                _ => unreachable!(),
            },
            Type::Handle(_) => format!("({}).id()", r),
            Type::Json => match name {
                "is_null" => format!("({}).is_null()", r),
                "as_bool" => format!("({}).as_bool()", r),
                "as_num" => format!("({}).as_num()", r),
                "as_int" => format!("({}).as_int()", r),
                "as_str" => format!("({}).as_str()", r),
                "as_arr" => format!("({}).as_arr()", r),
                "as_obj" => format!("({}).as_obj()", r),
                "get" => format!("({}).get(&({}))", r, a[0]),
                "at" => format!("({}).at(({}))", r, a[0]),
                "to_str" => format!("({}).to_str()", r),
                _ => unreachable!(),
            },
            Type::Channel(_) => match name {
                "send" => format!("({}).send(({}))", r, a[0]),
                "recv" => format!("({}).recv()", r),
                "try_recv" => format!("({}).try_recv()", r),
                "close" => format!("({}).close()", r),
                "is_closed" => format!("({}).is_closed()", r),
                "len" => format!("({}).len()", r),
                _ => unreachable!(),
            },
            Type::Task => match name {
                "join" => format!("({}).join()", r),
                "is_done" => format!("({}).is_done()", r),
                _ => unreachable!(),
            },
            Type::TcpListener => match name {
                "local_addr" => format!("({}).local_addr()", r),
                "accept" => format!("({}).accept()", r),
                _ => unreachable!(),
            },
            Type::TcpStream => match name {
                "peer_addr" => format!("({}).peer_addr()", r),
                "write_str" => format!("({}).write_str(&({}))", r, a[0]),
                "read_line" => format!("({}).read_line()", r),
                "read_all" => format!("({}).read_all()", r),
                "close" => format!("({}).close()", r),
                _ => unreachable!(),
            },
            Type::HttpRes => match name {
                "status" => format!("({}).status()", r),
                "body" => format!("({}).body()", r),
                "header" => format!("({}).header(&({}))", r, a[0]),
                "json" => {
                    self.runtime.json = true;
                    format!("__ferrite_json_parse(&({}).body())", r)
                }
                _ => unreachable!(),
            },
            _ => unreachable!(),
        }
    }
}

fn method_alias(rt: &Type, name: &str) -> Option<&'static str> {
    match (rt, name) {
        (Type::Int | Type::Float | Type::Bool, "to_string" | "toString") => Some("to_str"),
        (Type::Str, "length" | "size") => Some("len"),
        (Type::Str, "to_uppercase" | "upper" | "toUpperCase") => Some("to_upper"),
        (Type::Str, "to_lowercase" | "lower" | "toLowerCase") => Some("to_lower"),
        (Type::Str, "strip") => Some("trim"),
        (Type::Str, "includes") => Some("contains"),
        (Type::Str, "isEmpty") => Some("is_empty"),
        (Type::List(_), "length" | "size" | "count") => Some("len"),
        (Type::List(_), "append" | "add") => Some("push"),
        (Type::List(_), "includes") => Some("contains"),
        (Type::List(_), "isEmpty") => Some("is_empty"),
        (Type::Map(_, _), "length" | "size") => Some("len"),
        (Type::Map(_, _), "put" | "set") => Some("insert"),
        (Type::Map(_, _), "has" | "contains") => Some("contains_key"),
        (Type::Map(_, _), "isEmpty") => Some("is_empty"),
        (Type::Set(_), "length" | "size") => Some("len"),
        (Type::Set(_), "add" | "push") => Some("insert"),
        (Type::Set(_), "has" | "includes") => Some("contains"),
        (Type::Set(_), "isEmpty") => Some("is_empty"),
        (Type::Arena(_), "push" | "insert") => Some("add"),
        (Type::Arena(_), "length" | "size") => Some("len"),
        (Type::Json, "to_string" | "stringify") => Some("to_str"),
        (Type::Channel(_), "push") => Some("send"),
        (Type::Channel(_), "pop" | "receive") => Some("recv"),
        (Type::Task, "wait" | "await") => Some("join"),
        (Type::TcpStream, "write" | "send") => Some("write_str"),
        (Type::TcpStream, "read" | "read_to_string") => Some("read_all"),
        (Type::HttpRes, "text") => Some("body"),
        (Type::HttpRes, "status_code") => Some("status"),
        _ => None,
    }
}

fn expr_start_pos(e: &Expr) -> (usize, usize) {
    match &e.kind {
        ExprKind::Call { callee, .. } => expr_start_pos(callee),
        ExprKind::Method { recv, .. } => expr_start_pos(recv),
        ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => expr_start_pos(base),
        ExprKind::Bin { left, .. } => expr_start_pos(left),
        _ => (e.span.line, e.span.col),
    }
}

struct MethodSpec {
    name: &'static str,
    atypes: Vec<Type>,
    ret: Type,
    needs_mut: bool,
    throws: bool,
    consumes_args: bool,
}

impl MethodSpec {
    fn ro(name: &'static str, atypes: Vec<Type>, ret: Type) -> Self {
        Self {
            name,
            atypes,
            ret,
            needs_mut: false,
            throws: false,
            consumes_args: false,
        }
    }

    fn mut_ro(name: &'static str, atypes: Vec<Type>, ret: Type) -> Self {
        Self {
            name,
            atypes,
            ret,
            needs_mut: true,
            throws: false,
            consumes_args: false,
        }
    }

    fn throws(name: &'static str, atypes: Vec<Type>, ret: Type) -> Self {
        Self {
            name,
            atypes,
            ret,
            needs_mut: false,
            throws: true,
            consumes_args: false,
        }
    }
}
