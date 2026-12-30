//! Zero-unsafe safe Rust runtime helper snippets emitted on demand into generated `.rs` files.

#[derive(Debug, Default, Clone)]
pub struct RuntimeNeeds {
    pub arena: bool,
    pub str_slice: bool,
    pub list_slice: bool,
    pub list_remove: bool,
    pub read_line: bool,
    pub assert_fn: bool,
}

impl RuntimeNeeds {
    pub fn emit(&self) -> String {
        let mut out = String::new();
        if self.arena {
            out.push_str(ARENA_RUNTIME);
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
