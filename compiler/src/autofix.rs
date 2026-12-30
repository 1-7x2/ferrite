//! Deterministic auto-fixer for Ferrite.
//! Repeatedly applies safe, semantics-preserving `AutoFix` edits reported by the
//! compiler (missing `.clone()`, missing `mut`, stray `;`, `//` comments, `&&`/`||`/`!`,
//! unnecessary `.clone()` on Copy types, unambiguous method typos, redundant `try`).

use crate::checker::CompileMode;
use crate::compile_with_loader;
use crate::diagnostics::{AutoFix, FerriteError};
use crate::modules::ModuleLoader;

#[derive(Debug, Clone)]
pub struct AutoFixOutcome {
    pub source: String,
    pub applied: Vec<AutoFix>,
    pub remaining_error: Option<FerriteError>,
}

pub fn apply_edit(src: &str, af: &AutoFix) -> Option<String> {
    let norm = src.replace("\r\n", "\n").replace('\r', "\n");
    let start = line_col_to_byte(&norm, af.line, af.col)?;
    let end = line_col_to_byte(&norm, af.end_line, af.end_col)?;
    if start > end || end > norm.len() {
        return None;
    }
    let mut out = String::with_capacity(norm.len() + af.replacement.len());
    out.push_str(&norm[..start]);
    out.push_str(&af.replacement);
    out.push_str(&norm[end..]);
    Some(out)
}

fn line_col_to_byte(src: &str, target_line: usize, target_col: usize) -> Option<usize> {
    if target_line == 0 || target_col == 0 {
        return None;
    }
    let mut line = 1usize;
    let mut col = 1usize;
    for (idx, ch) in src.char_indices() {
        if line == target_line && col == target_col {
            return Some(idx);
        }
        if ch == '\n' {
            if line == target_line && col == target_col {
                return Some(idx);
            }
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    if line == target_line && col == target_col {
        Some(src.len())
    } else {
        None
    }
}

pub fn autofix_source(
    src: &str,
    path: &str,
    mode: CompileMode,
    loader: &dyn ModuleLoader,
    max_rounds: usize,
) -> AutoFixOutcome {
    let mut cur = src
        .strip_prefix('\u{feff}')
        .unwrap_or(src)
        .replace("\r\n", "\n");
    let mut applied = Vec::new();

    for _ in 0..max_rounds {
        match compile_with_loader(&cur, path, mode, loader) {
            Ok(_) => {
                return AutoFixOutcome {
                    source: cur,
                    applied,
                    remaining_error: None,
                };
            }
            Err(err) => {
                if let Some(af) = &err.auto_fix {
                    if let Some(next) = apply_edit(&cur, af) {
                        if next != cur {
                            applied.push(af.clone());
                            cur = next;
                            continue;
                        }
                    }
                }
                return AutoFixOutcome {
                    source: cur,
                    applied,
                    remaining_error: Some(err),
                };
            }
        }
    }

    let remaining = compile_with_loader(&cur, path, mode, loader).err();
    AutoFixOutcome {
        source: cur,
        applied,
        remaining_error: remaining,
    }
}
