#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Type {
    Int,
    Float,
    Bool,
    Str,
    Unit,
    Unknown,
    List(Box<Type>),
    Maybe(Box<Type>),
    Map(Box<Type>, Box<Type>),
    Set(Box<Type>),
    Arena(Box<Type>),
    Handle(Box<Type>),
    Channel(Box<Type>),
    Task,
    Json,
    TcpListener,
    TcpStream,
    HttpRes,
    User(String),
}

impl Type {
    pub fn list(t: Type) -> Type {
        Type::List(Box::new(t))
    }

    pub fn maybe(t: Type) -> Type {
        Type::Maybe(Box::new(t))
    }

    pub fn map(k: Type, v: Type) -> Type {
        Type::Map(Box::new(k), Box::new(v))
    }

    pub fn set(t: Type) -> Type {
        Type::Set(Box::new(t))
    }

    pub fn arena(t: Type) -> Type {
        Type::Arena(Box::new(t))
    }

    pub fn handle(t: Type) -> Type {
        Type::Handle(Box::new(t))
    }

    pub fn channel(t: Type) -> Type {
        Type::Channel(Box::new(t))
    }

    pub fn tstr(&self) -> String {
        match self {
            Type::Int => "Int".into(),
            Type::Float => "Float".into(),
            Type::Bool => "Bool".into(),
            Type::Str => "Str".into(),
            Type::Unit => "Unit".into(),
            Type::Unknown => "_".into(),
            Type::List(t) => format!("List<{}>", t.tstr()),
            Type::Maybe(t) => format!("Maybe<{}>", t.tstr()),
            Type::Map(k, v) => format!("Map<{}, {}>", k.tstr(), v.tstr()),
            Type::Set(t) => format!("Set<{}>", t.tstr()),
            Type::Arena(t) => format!("Arena<{}>", t.tstr()),
            Type::Handle(t) => format!("Handle<{}>", t.tstr()),
            Type::Channel(t) => format!("Channel<{}>", t.tstr()),
            Type::Task => "Task".into(),
            Type::Json => "Json".into(),
            Type::TcpListener => "TcpListener".into(),
            Type::TcpStream => "TcpStream".into(),
            Type::HttpRes => "HttpRes".into(),
            Type::User(name) => name.clone(),
        }
    }

    pub fn rtype(&self) -> String {
        match self {
            Type::Int => "i64".into(),
            Type::Float => "f64".into(),
            Type::Bool => "bool".into(),
            Type::Str => "String".into(),
            Type::Unit => "()".into(),
            Type::Unknown => "_".into(),
            Type::List(t) => format!("Vec<{}>", t.rtype()),
            Type::Maybe(t) => format!("Option<{}>", t.rtype()),
            Type::Map(k, v) => format!("std::collections::BTreeMap<{}, {}>", k.rtype(), v.rtype()),
            Type::Set(t) => format!("std::collections::BTreeSet<{}>", t.rtype()),
            Type::Arena(t) => format!("__FerriteArena<{}>", t.rtype()),
            Type::Handle(t) => format!("__FerriteHandle<{}>", t.rtype()),
            Type::Channel(t) => format!("__FerriteChannel<{}>", t.rtype()),
            Type::Task => "__FerriteTask".into(),
            Type::Json => "__FerriteJson".into(),
            Type::TcpListener => "__FerriteTcpListener".into(),
            Type::TcpStream => "__FerriteTcpStream".into(),
            Type::HttpRes => "__FerriteHttpRes".into(),
            Type::User(name) => name.clone(),
        }
    }

    pub fn is_copy(&self) -> bool {
        matches!(
            self,
            Type::Int | Type::Float | Type::Bool | Type::Unit | Type::Handle(_)
        )
    }

    pub fn is_ordered_key(&self) -> bool {
        matches!(self, Type::Int | Type::Str | Type::Bool | Type::Handle(_))
    }

    pub fn comparable(&self) -> bool {
        match self {
            Type::Int
            | Type::Float
            | Type::Bool
            | Type::Str
            | Type::Handle(_)
            | Type::Json
            | Type::HttpRes
            | Type::User(_) => true,
            Type::List(t) | Type::Maybe(t) | Type::Set(t) | Type::Arena(t) => {
                matches!(**t, Type::Unknown) || t.comparable()
            }
            Type::Map(k, v) => {
                (matches!(**k, Type::Unknown) || k.comparable())
                    && (matches!(**v, Type::Unknown) || v.comparable())
            }
            Type::Channel(_)
            | Type::Task
            | Type::TcpListener
            | Type::TcpStream
            | Type::Unit
            | Type::Unknown => false,
        }
    }

    pub fn has_unknown(&self) -> bool {
        match self {
            Type::Unknown => true,
            Type::List(t)
            | Type::Maybe(t)
            | Type::Set(t)
            | Type::Arena(t)
            | Type::Handle(t)
            | Type::Channel(t) => t.has_unknown(),
            Type::Map(k, v) => k.has_unknown() || v.has_unknown(),
            _ => false,
        }
    }
}

pub fn rust_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 32 => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn builtin_ctor(name: &str) -> Option<(Type, &'static str)> {
    match name {
        "Int" => Some((Type::Int, "0i64")),
        "Float" => Some((Type::Float, "0.0f64")),
        "Bool" => Some((Type::Bool, "false")),
        "Str" => Some((Type::Str, "String::new()")),
        _ => None,
    }
}

pub const RESERVED_BUILTINS: &[&str] = &[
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
    "List",
    "Map",
    "Maybe",
    "Set",
    "Arena",
    "Handle",
    "Channel",
    "Task",
    "Json",
    "TcpListener",
    "TcpStream",
    "HttpRes",
    "Int",
    "Float",
    "Bool",
    "Str",
];
