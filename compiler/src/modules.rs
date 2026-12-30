use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::ast::Item;
use crate::diagnostics::FerriteError;
use crate::lexer::lex;
use crate::parser::Parser;

/// Trait abstracting file reading so multi-file imports work both on native OS and in WASM/tests.
pub trait ModuleLoader {
    fn resolve(&self, from_path: &str, import_rel: &str) -> String;
    fn read(&self, resolved_path: &str) -> Result<String, String>;
}

pub struct FsLoader;

impl ModuleLoader for FsLoader {
    fn resolve(&self, from_path: &str, import_rel: &str) -> String {
        let base = Path::new(from_path)
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let joined = base.join(import_rel);
        normalize_path(&joined)
    }

    fn read(&self, resolved_path: &str) -> Result<String, String> {
        std::fs::read_to_string(resolved_path).map_err(|e| e.to_string())
    }
}

pub struct MemoryLoader {
    pub files: HashMap<String, String>,
}

impl ModuleLoader for MemoryLoader {
    fn resolve(&self, from_path: &str, import_rel: &str) -> String {
        let base = Path::new(from_path)
            .parent()
            .unwrap_or_else(|| Path::new(""));
        let joined = if base.as_os_str().is_empty() {
            PathBuf::from(import_rel)
        } else {
            base.join(import_rel)
        };
        normalize_path(&joined)
    }

    fn read(&self, resolved_path: &str) -> Result<String, String> {
        self.files
            .get(resolved_path)
            .cloned()
            .ok_or_else(|| format!("file not found: {}", resolved_path))
    }
}

fn normalize_path(p: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for comp in p.components() {
        use std::path::Component;
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(parts.last(), Some(s) if s != "..") {
                    parts.pop();
                } else {
                    parts.push("..".into());
                }
            }
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            Component::RootDir => parts.push("/".into()),
            Component::Prefix(pr) => parts.push(pr.as_os_str().to_string_lossy().into_owned()),
        }
    }
    if parts.is_empty() {
        return ".".into();
    }
    let mut out = String::new();
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 && !out.ends_with('/') && !out.ends_with('\\') {
            out.push('/');
        }
        out.push_str(part);
    }
    out
}

pub struct LoadedProgram {
    pub items: Vec<Item>,
    pub sources: HashMap<String, String>,
}

pub fn load_program(
    entry_src: &str,
    entry_path: &str,
    loader: &dyn ModuleLoader,
) -> Result<LoadedProgram, FerriteError> {
    let mut items = Vec::new();
    let mut sources = HashMap::new();
    let mut visited = HashSet::new();
    let mut stack = Vec::new();

    let norm_entry = normalize_path(Path::new(entry_path));
    sources.insert(norm_entry.clone(), entry_src.to_string());

    load_recursive(
        entry_src,
        &norm_entry,
        entry_path,
        true,
        loader,
        &mut visited,
        &mut stack,
        &mut items,
        &mut sources,
    )?;

    Ok(LoadedProgram { items, sources })
}

#[allow(clippy::too_many_arguments)]
fn load_recursive(
    src: &str,
    canonical: &str,
    display_path: &str,
    is_entry: bool,
    loader: &dyn ModuleLoader,
    visited: &mut HashSet<String>,
    stack: &mut Vec<String>,
    out_items: &mut Vec<Item>,
    sources: &mut HashMap<String, String>,
) -> Result<(), FerriteError> {
    visited.insert(canonical.to_string());
    stack.push(canonical.to_string());

    let toks = lex(src, display_path).map_err(|e| {
        if is_entry {
            e
        } else {
            e.with_file(display_path)
        }
    })?;
    let parsed = Parser::new(toks).program().map_err(|e| {
        if is_entry {
            e
        } else {
            e.with_file(display_path)
        }
    })?;

    for item in parsed {
        match item {
            Item::Import(imp) => {
                let target = loader.resolve(canonical, &imp.path);
                if stack.contains(&target) {
                    let mut chain: Vec<String> = stack.clone();
                    chain.push(target);
                    return Err(FerriteError::new(
                        "E034",
                        format!("circular import detected: {}", chain.join(" -> ")),
                        imp.span.line,
                        imp.span.col,
                    )
                    .why("module imports must form a cycle-free graph")
                    .fix("move shared types/functions into a third helper file imported by both")
                    .rule("§11")
                    .with_file(display_path));
                }
                if visited.contains(&target) {
                    continue;
                }
                let mod_src = loader.read(&target).map_err(|_| {
                    FerriteError::new(
                        "E033",
                        format!("cannot find imported file {:?}", imp.path),
                        imp.span.line,
                        imp.span.col,
                    )
                    .why(format!("looked for `{}` relative to `{}`", target, display_path))
                    .fix("check the file path and make sure the `.fer` file exists")
                    .rule("§11")
                    .with_file(display_path)
                })?;
                sources.insert(target.clone(), mod_src.clone());
                load_recursive(
                    &mod_src,
                    &target,
                    &target,
                    false,
                    loader,
                    visited,
                    stack,
                    out_items,
                    sources,
                )?;
            }
            Item::Fn(mut f) => {
                if !is_entry && f.name == "main" {
                    return Err(FerriteError::new(
                        "E035",
                        format!("imported file `{}` cannot define `fn main()`", display_path),
                        f.span.line,
                        f.span.col,
                    )
                    .why("only the entry file may define `main`")
                    .fix("remove `fn main()` from the imported library file (use `test \"...\" { ... }` for library tests)")
                    .rule("§11")
                    .with_file(display_path));
                }
                if !is_entry {
                    f.file = Some(display_path.to_string());
                }
                out_items.push(Item::Fn(f));
            }
            Item::Struct(mut s) => {
                if !is_entry {
                    s.file = Some(display_path.to_string());
                }
                out_items.push(Item::Struct(s));
            }
            Item::Enum(mut e) => {
                if !is_entry {
                    e.file = Some(display_path.to_string());
                }
                out_items.push(Item::Enum(e));
            }
            Item::Test(mut t) => {
                if !is_entry {
                    t.file = Some(display_path.to_string());
                }
                out_items.push(Item::Test(t));
            }
        }
    }

    stack.pop();
    Ok(())
}
