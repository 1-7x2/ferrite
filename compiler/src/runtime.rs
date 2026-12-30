//! Zero-unsafe safe Rust runtime helper snippets emitted on demand into generated `.rs` files.

#[derive(Debug, Default, Clone)]
pub struct RuntimeNeeds {
    pub arena: bool,
    pub str_slice: bool,
    pub list_slice: bool,
    pub list_remove: bool,
    pub read_line: bool,
    pub assert_fn: bool,
    pub json: bool,
    pub concurrency: bool,
    pub net: bool,
    pub http: bool,
}

impl RuntimeNeeds {
    pub fn emit(&self) -> String {
        let mut out = String::new();
        if self.arena {
            out.push_str(ARENA_RUNTIME);
            out.push('\n');
        }
        if self.json {
            out.push_str(JSON_RUNTIME);
            out.push('\n');
        }
        if self.concurrency {
            out.push_str(CONCURRENCY_RUNTIME);
            out.push('\n');
        }
        if self.net {
            out.push_str(NET_RUNTIME);
            out.push('\n');
        }
        if self.http {
            out.push_str(HTTP_RUNTIME);
            out.push('\n');
        }
        if self.str_slice {
            out.push_str(STR_SLICE_RUNTIME);
            out.push('\n');
        }
        if self.list_slice {
            out.push_str(LIST_SLICE_RUNTIME);
            out.push('\n');
        }
        if self.list_remove {
            out.push_str(LIST_REMOVE_RUNTIME);
            out.push('\n');
        }
        if self.read_line {
            out.push_str(READ_LINE_RUNTIME);
            out.push('\n');
        }
        if self.assert_fn {
            out.push_str(ASSERT_RUNTIME);
            out.push('\n');
        }
        out
    }
}

const ARENA_RUNTIME: &str = r#"struct __FerriteHandle<T> {
    id: usize,
    _marker: std::marker::PhantomData<fn() -> T>,
}
impl<T> Copy for __FerriteHandle<T> {}
impl<T> Clone for __FerriteHandle<T> {
    fn clone(&self) -> Self { *self }
}
impl<T> PartialEq for __FerriteHandle<T> {
    fn eq(&self, other: &Self) -> bool { self.id == other.id }
}
impl<T> Eq for __FerriteHandle<T> {}
impl<T> PartialOrd for __FerriteHandle<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(other)) }
}
impl<T> Ord for __FerriteHandle<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering { self.id.cmp(&other.id) }
}
impl<T> __FerriteHandle<T> {
    fn id(self) -> i64 { self.id as i64 }
}

#[derive(Clone, PartialEq)]
struct __FerriteArena<T> {
    items: Vec<T>,
}
impl<T: Clone> __FerriteArena<T> {
    fn new() -> Self { Self { items: Vec::new() } }
    fn add(&mut self, value: T) -> __FerriteHandle<T> {
        let id = self.items.len();
        self.items.push(value);
        __FerriteHandle { id, _marker: std::marker::PhantomData }
    }
    fn get(&self, handle: __FerriteHandle<T>) -> Option<T> {
        self.items.get(handle.id).cloned()
    }
    fn set(&mut self, handle: __FerriteHandle<T>, value: T) -> bool {
        if handle.id < self.items.len() {
            self.items[handle.id] = value;
            true
        } else {
            false
        }
    }
    fn len(&self) -> i64 { self.items.len() as i64 }
    fn is_empty(&self) -> bool { self.items.is_empty() }
    fn handles(&self) -> Vec<__FerriteHandle<T>> {
        (0..self.items.len())
            .map(|id| __FerriteHandle { id, _marker: std::marker::PhantomData })
            .collect()
    }
}
"#;

const CONCURRENCY_RUNTIME: &str = r#"struct __FerriteChannel<T> {
    inner: std::sync::Arc<(std::sync::Mutex<(std::collections::VecDeque<T>, bool)>, std::sync::Condvar)>,
}
impl<T> Clone for __FerriteChannel<T> {
    fn clone(&self) -> Self { Self { inner: std::sync::Arc::clone(&self.inner) } }
}
impl<T> PartialEq for __FerriteChannel<T> {
    fn eq(&self, other: &Self) -> bool { std::sync::Arc::ptr_eq(&self.inner, &other.inner) }
}
impl<T> __FerriteChannel<T> {
    fn new() -> Self {
        Self {
            inner: std::sync::Arc::new((
                std::sync::Mutex::new((std::collections::VecDeque::new(), false)),
                std::sync::Condvar::new(),
            )),
        }
    }
    fn send(&self, val: T) {
        let (lock, cv) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.1 {
            guard.0.push_back(val);
            cv.notify_one();
        }
    }
    fn recv(&self) -> Result<T, String> {
        let (lock, cv) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(v) = guard.0.pop_front() {
                return Ok(v);
            }
            if guard.1 {
                return Err("channel closed".to_string());
            }
            guard = cv.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }
    fn try_recv(&self) -> Option<T> {
        let (lock, _) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.0.pop_front()
    }
    fn close(&self) {
        let (lock, cv) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.1 = true;
        cv.notify_all();
    }
    fn is_closed(&self) -> bool {
        let (lock, _) = &*self.inner;
        lock.lock().unwrap_or_else(|e| e.into_inner()).1
    }
    fn len(&self) -> i64 {
        let (lock, _) = &*self.inner;
        lock.lock().unwrap_or_else(|e| e.into_inner()).0.len() as i64
    }
}

#[derive(Clone)]
struct __FerriteTask {
    handle: std::sync::Arc<std::sync::Mutex<Option<std::thread::JoinHandle<()>>>>,
}
impl PartialEq for __FerriteTask {
    fn eq(&self, other: &Self) -> bool { std::sync::Arc::ptr_eq(&self.handle, &other.handle) }
}
impl __FerriteTask {
    fn from_handle(h: std::thread::JoinHandle<()>) -> Self {
        Self { handle: std::sync::Arc::new(std::sync::Mutex::new(Some(h))) }
    }
    fn join(&self) {
        let h = self.handle.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(jh) = h {
            let _ = jh.join();
        }
    }
    fn is_done(&self) -> bool {
        let g = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        match &*g {
            Some(jh) => jh.is_finished(),
            None => true,
        }
    }
}
"#;

const JSON_RUNTIME: &str = r#"#[derive(Clone, PartialEq)]
enum __FerriteJson {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<__FerriteJson>),
    Obj(std::collections::BTreeMap<String, __FerriteJson>),
}
impl __FerriteJson {
    fn is_null(&self) -> bool { matches!(self, __FerriteJson::Null) }
    fn as_bool(&self) -> Option<bool> {
        if let __FerriteJson::Bool(b) = self { Some(*b) } else { None }
    }
    fn as_num(&self) -> Option<f64> {
        if let __FerriteJson::Num(n) = self { Some(*n) } else { None }
    }
    fn as_int(&self) -> Option<i64> {
        if let __FerriteJson::Num(n) = self {
            if n.fract() == 0.0 && n.is_finite() { Some(*n as i64) } else { None }
        } else { None }
    }
    fn as_str(&self) -> Option<String> {
        if let __FerriteJson::Str(s) = self { Some(s.clone()) } else { None }
    }
    fn as_arr(&self) -> Option<Vec<__FerriteJson>> {
        if let __FerriteJson::Arr(a) = self { Some(a.clone()) } else { None }
    }
    fn as_obj(&self) -> Option<std::collections::BTreeMap<String, __FerriteJson>> {
        if let __FerriteJson::Obj(m) = self { Some(m.clone()) } else { None }
    }
    fn get(&self, key: &String) -> Option<__FerriteJson> {
        if let __FerriteJson::Obj(m) = self { m.get(key).cloned() } else { None }
    }
    fn at(&self, idx: i64) -> Option<__FerriteJson> {
        if idx < 0 { return None; }
        if let __FerriteJson::Arr(a) = self { a.get(idx as usize).cloned() } else { None }
    }
    fn to_str(&self) -> String { __ferrite_json_stringify(self) }
}
fn __ferrite_json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
fn __ferrite_json_stringify(v: &__FerriteJson) -> String {
    match v {
        __FerriteJson::Null => "null".to_string(),
        __FerriteJson::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        __FerriteJson::Num(n) => {
            if n.fract() == 0.0 && n.is_finite() && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
        __FerriteJson::Str(s) => __ferrite_json_escape(s),
        __FerriteJson::Arr(a) => {
            let parts: Vec<String> = a.iter().map(__ferrite_json_stringify).collect();
            format!("[{}]", parts.join(","))
        }
        __FerriteJson::Obj(m) => {
            let parts: Vec<String> = m.iter()
                .map(|(k, val)| format!("{}:{}", __ferrite_json_escape(k), __ferrite_json_stringify(val)))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}
fn __ferrite_json_parse(src: &String) -> Result<__FerriteJson, String> {
    struct P<'a> { b: &'a [u8], i: usize }
    impl<'a> P<'a> {
        fn ws(&mut self) {
            while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\r' | b'\n') {
                self.i += 1;
            }
        }
        fn val(&mut self) -> Result<__FerriteJson, String> {
            self.ws();
            let Some(&c) = self.b.get(self.i) else { return Err("unexpected end of JSON".into()); };
            match c {
                b'n' => { self.lit(b"null")?; Ok(__FerriteJson::Null) }
                b't' => { self.lit(b"true")?; Ok(__FerriteJson::Bool(true)) }
                b'f' => { self.lit(b"false")?; Ok(__FerriteJson::Bool(false)) }
                b'"' => Ok(__FerriteJson::Str(self.str()?)),
                b'[' => self.arr(),
                b'{' => self.obj(),
                b'-' | b'0'..=b'9' => self.num(),
                _ => Err(format!("unexpected JSON char at byte {}", self.i)),
            }
        }
        fn lit(&mut self, l: &[u8]) -> Result<(), String> {
            if self.b.get(self.i..self.i + l.len()) == Some(l) {
                self.i += l.len();
                Ok(())
            } else {
                Err(format!("invalid JSON literal at byte {}", self.i))
            }
        }
        fn str(&mut self) -> Result<String, String> {
            self.i += 1;
            let mut out = String::new();
            while self.i < self.b.len() {
                let c = self.b[self.i];
                if c == b'"' { self.i += 1; return Ok(out); }
                if c == b'\\' {
                    self.i += 1;
                    let Some(&e) = self.b.get(self.i) else { return Err("unterminated JSON escape".into()); };
                    match e {
                        b'"' => { out.push('"'); self.i += 1; }
                        b'\\' => { out.push('\\'); self.i += 1; }
                        b'/' => { out.push('/'); self.i += 1; }
                        b'b' => { out.push('\u{0008}'); self.i += 1; }
                        b'f' => { out.push('\u{000c}'); self.i += 1; }
                        b'n' => { out.push('\n'); self.i += 1; }
                        b'r' => { out.push('\r'); self.i += 1; }
                        b't' => { out.push('\t'); self.i += 1; }
                        b'u' => {
                            self.i += 1;
                            if self.i + 4 > self.b.len() { return Err("bad JSON \\u escape".into()); }
                            let hex = std::str::from_utf8(&self.b[self.i..self.i + 4]).map_err(|_| "bad utf8")?;
                            let code = u32::from_str_radix(hex, 16).map_err(|_| "bad hex escape")?;
                            self.i += 4;
                            if let Some(ch) = char::from_u32(code) { out.push(ch); }
                        }
                        _ => return Err("unknown JSON escape".into()),
                    }
                } else {
                    let s = std::str::from_utf8(&self.b[self.i..]).map_err(|_| "invalid utf8")?;
                    let ch = s.chars().next().unwrap();
                    out.push(ch);
                    self.i += ch.len_utf8();
                }
            }
            Err("unterminated JSON string".into())
        }
        fn num(&mut self) -> Result<__FerriteJson, String> {
            let start = self.i;
            if self.b.get(self.i) == Some(&b'-') { self.i += 1; }
            while let Some(&c) = self.b.get(self.i) {
                if c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-') {
                    self.i += 1;
                } else { break; }
            }
            let s = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| "bad number")?;
            let n = s.parse::<f64>().map_err(|_| format!("invalid JSON number: {}", s))?;
            Ok(__FerriteJson::Num(n))
        }
        fn arr(&mut self) -> Result<__FerriteJson, String> {
            self.i += 1;
            let mut items = Vec::new();
            self.ws();
            if self.b.get(self.i) == Some(&b']') { self.i += 1; return Ok(__FerriteJson::Arr(items)); }
            loop {
                items.push(self.val()?);
                self.ws();
                match self.b.get(self.i) {
                    Some(&b',') => self.i += 1,
                    Some(&b']') => { self.i += 1; return Ok(__FerriteJson::Arr(items)); }
                    _ => return Err(format!("expected ',' or ']' at byte {}", self.i)),
                }
            }
        }
        fn obj(&mut self) -> Result<__FerriteJson, String> {
            self.i += 1;
            let mut map = std::collections::BTreeMap::new();
            self.ws();
            if self.b.get(self.i) == Some(&b'}') { self.i += 1; return Ok(__FerriteJson::Obj(map)); }
            loop {
                self.ws();
                if self.b.get(self.i) != Some(&b'"') { return Err(format!("expected JSON key string at byte {}", self.i)); }
                let k = self.str()?;
                self.ws();
                if self.b.get(self.i) != Some(&b':') { return Err(format!("expected ':' at byte {}", self.i)); }
                self.i += 1;
                let v = self.val()?;
                map.insert(k, v);
                self.ws();
                match self.b.get(self.i) {
                    Some(&b',') => self.i += 1,
                    Some(&b'}') => { self.i += 1; return Ok(__FerriteJson::Obj(map)); }
                    _ => return Err(format!("expected ',' or '}}' at byte {}", self.i)),
                }
            }
        }
    }
    let mut p = P { b: src.as_bytes(), i: 0 };
    let v = p.val()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(format!("trailing JSON characters at byte {}", p.i));
    }
    Ok(v)
}
"#;

const STR_SLICE_RUNTIME: &str = r#"fn __ferrite_str_slice(s: &String, start: i64, end: i64) -> Result<String, String> {
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len() as i64;
    if start < 0 || end < start || end > len {
        return Err(format!("slice bounds {}..{} out of range for Str of len {}", start, end, len));
    }
    Ok(chars[start as usize..end as usize].iter().collect())
}
"#;

const LIST_SLICE_RUNTIME: &str = r#"fn __ferrite_list_slice<T: Clone>(xs: &Vec<T>, start: i64, end: i64) -> Result<Vec<T>, String> {
    let len = xs.len() as i64;
    if start < 0 || end < start || end > len {
        return Err(format!("slice bounds {}..{} out of range for List of len {}", start, end, len));
    }
    Ok(xs[start as usize..end as usize].to_vec())
}
"#;

const LIST_REMOVE_RUNTIME: &str = r#"fn __ferrite_list_remove<T>(xs: &mut Vec<T>, idx: i64) -> Result<T, String> {
    let len = xs.len() as i64;
    if idx < 0 || idx >= len {
        return Err(format!("index {} out of range for List of len {}", idx, len));
    }
    Ok(xs.remove(idx as usize))
}
"#;

const READ_LINE_RUNTIME: &str = r#"fn __ferrite_read_line() -> Option<String> {
    let mut buf = String::new();
    match std::io::stdin().read_line(&mut buf) {
        Ok(0) => None,
        Ok(_) => {
            while buf.ends_with('\n') || buf.ends_with('\r') {
                buf.pop();
            }
            Some(buf)
        }
        Err(_) => None,
    }
}
"#;

const ASSERT_RUNTIME: &str = r#"fn __ferrite_assert(cond: bool, msg: String) -> Result<(), String> {
    if cond { Ok(()) } else { Err(format!("assertion failed: {}", msg)) }
}
"#;

const NET_RUNTIME: &str = r#"#[derive(Clone)]
struct __FerriteTcpListener {
    inner: std::sync::Arc<std::net::TcpListener>,
}
impl PartialEq for __FerriteTcpListener {
    fn eq(&self, other: &Self) -> bool { std::sync::Arc::ptr_eq(&self.inner, &other.inner) }
}
impl __FerriteTcpListener {
    fn bind(addr: &String) -> Result<Self, String> {
        std::net::TcpListener::bind(addr.as_str())
            .map(|l| Self { inner: std::sync::Arc::new(l) })
            .map_err(|e| format!("tcp_listen failed on {}: {}", addr, e))
    }
    fn local_addr(&self) -> String {
        self.inner.local_addr().map(|a| a.to_string()).unwrap_or_default()
    }
    fn accept(&self) -> Result<__FerriteTcpStream, String> {
        let (stream, _) = self.inner.accept().map_err(|e| format!("tcp accept failed: {}", e))?;
        Ok(__FerriteTcpStream::from_std(stream))
    }
}

#[derive(Clone)]
struct __FerriteTcpStream {
    inner: std::sync::Arc<std::sync::Mutex<std::io::BufReader<std::net::TcpStream>>>,
}
impl PartialEq for __FerriteTcpStream {
    fn eq(&self, other: &Self) -> bool { std::sync::Arc::ptr_eq(&self.inner, &other.inner) }
}
impl __FerriteTcpStream {
    fn from_std(stream: std::net::TcpStream) -> Self {
        Self { inner: std::sync::Arc::new(std::sync::Mutex::new(std::io::BufReader::new(stream))) }
    }
    fn connect(addr: &String) -> Result<Self, String> {
        std::net::TcpStream::connect(addr.as_str())
            .map(Self::from_std)
            .map_err(|e| format!("tcp_connect failed to {}: {}", addr, e))
    }
    fn peer_addr(&self) -> String {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.get_ref().peer_addr().map(|a| a.to_string()).unwrap_or_default()
    }
    fn write_str(&self, data: &String) -> Result<(), String> {
        use std::io::Write;
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.get_mut().write_all(data.as_bytes()).map_err(|e| e.to_string())?;
        g.get_mut().flush().map_err(|e| e.to_string())
    }
    fn read_line(&self) -> Result<Option<String>, String> {
        use std::io::BufRead;
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut line = String::new();
        let n = g.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(None);
        }
        while line.ends_with('\n') || line.ends_with('\r') {
            line.pop();
        }
        Ok(Some(line))
    }
    fn read_all(&self) -> Result<String, String> {
        use std::io::Read;
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut buf = String::new();
        g.read_to_string(&mut buf).map_err(|e| e.to_string())?;
        Ok(buf)
    }
    fn close(&self) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let _ = g.get_ref().shutdown(std::net::Shutdown::Both);
    }
}
"#;

const HTTP_RUNTIME: &str = r#"#[derive(Clone, PartialEq)]
struct __FerriteHttpRes {
    status: i64,
    headers: std::collections::BTreeMap<String, String>,
    body: String,
}
impl __FerriteHttpRes {
    fn status(&self) -> i64 { self.status }
    fn body(&self) -> String { self.body.clone() }
    fn header(&self, name: &String) -> Option<String> {
        self.headers.get(&name.to_lowercase()).cloned()
    }
}
fn __ferrite_decode_chunked(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    loop {
        let Some((size_line, after)) = rest.split_once("\r\n") else { break; };
        let hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(n) = usize::from_str_radix(hex, 16) else { break; };
        if n == 0 || after.len() < n { break; }
        out.push_str(&after[..n]);
        rest = after[n..].strip_prefix("\r\n").unwrap_or(&after[n..]);
    }
    out
}
fn __ferrite_http_request(method: &str, url: &String, body: Option<&String>) -> Result<__FerriteHttpRes, String> {
    use std::io::{Read, Write};
    if url.starts_with("https://") {
        return Err("https:// is not supported by zero-crate stdlib http_get/http_post (use plain http://)".into());
    }
    let rest = url.strip_prefix("http://").ok_or_else(|| format!("URL must start with http://, got {}", url))?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return Err("URL missing host".into());
    }
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{}:80", host_port)
    };
    let mut stream = std::net::TcpStream::connect(&addr)
        .map_err(|e| format!("http {} connect failed to {}: {}", method, addr, e))?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(15)));

    let mut req = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: ferrite/0.5\r\nConnection: close\r\n",
        method, path, host_port
    );
    if let Some(b) = body {
        let trimmed = b.trim_start();
        let ct = if trimmed.starts_with('{') || trimmed.starts_with('[') {
            "application/json"
        } else {
            "text/plain; charset=utf-8"
        };
        req.push_str(&format!("Content-Type: {}\r\nContent-Length: {}\r\n\r\n{}", ct, b.len(), b));
    } else {
        req.push_str("\r\n");
    }
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut raw_bytes = Vec::new();
    stream.read_to_end(&mut raw_bytes).map_err(|e| e.to_string())?;
    let raw = String::from_utf8_lossy(&raw_bytes).into_owned();

    let (head, body_part) = if let Some(p) = raw.split_once("\r\n\r\n") {
        p
    } else if let Some(p) = raw.split_once("\n\n") {
        p
    } else {
        return Err("invalid HTTP response (missing header/body separator)".into());
    };
    let mut lines = head.lines();
    let status_line = lines.next().ok_or_else(|| "empty HTTP response".to_string())?;
    let status: i64 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<i64>().ok())
        .ok_or_else(|| format!("invalid HTTP status line: {}", status_line))?;
    let mut headers = std::collections::BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    let final_body = if headers
        .get("transfer-encoding")
        .map(|v| v.to_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        __ferrite_decode_chunked(body_part)
    } else {
        body_part.to_string()
    };
    Ok(__FerriteHttpRes { status, headers, body: final_body })
}
"#;
