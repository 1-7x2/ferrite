//! Minimal `ferrite.toml` project manifest, `ferrite init` scaffolding, and test discovery.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Manifest {
    pub root: PathBuf,
    pub name: String,
    pub version: String,
    pub entry: String,
}

pub fn find_manifest(start: &Path) -> Option<Manifest> {
    let mut cur = start.to_path_buf();
    loop {
        let cand = cur.join("ferrite.toml");
        if cand.is_file() {
            if let Ok(text) = fs::read_to_string(&cand) {
                return Some(parse_manifest(&cur, &text));
            }
        }
        if !cur.pop() {
            return None;
        }
    }
}

fn parse_manifest(root: &Path, text: &str) -> Manifest {
    let mut name = root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ferrite_app".into());
    let mut version = "0.1.0".to_string();
    let mut entry = "src/main.fer".to_string();

    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
            match key {
                "name" if !val.is_empty() => name = val,
                "version" if !val.is_empty() => version = val,
                "entry" if !val.is_empty() => entry = val,
                _ => {}
            }
        }
    }
    Manifest {
        root: root.to_path_buf(),
        name,
        version,
        entry,
    }
}

pub fn init_project(target_dir: &Path, name_override: Option<&str>) -> Result<PathBuf, String> {
    fs::create_dir_all(target_dir.join("src")).map_err(|e| e.to_string())?;
    let pkg_name = name_override
        .map(|s| s.to_string())
        .or_else(|| {
            target_dir
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "ferrite_app".into());

    let toml_path = target_dir.join("ferrite.toml");
    if toml_path.exists() {
        return Err(format!("{} already exists", toml_path.display()));
    }

    let toml = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nentry = \"src/main.fer\"\n",
        pkg_name
    );
    let lib_src = r#"# Reusable library module (test with `ferrite test`).
fn greet(name: Str) -> Str {
    return "Hello, " + name + "!"
}

test "greet formats name" {
    try assert(greet("Ferrite") == "Hello, Ferrite!", "unexpected greeting")
}
"#;
    let main_src = format!(
        "import \"lib.fer\"\n\nfn main() {{\n    print(greet(\"{}\"))\n}}\n",
        pkg_name
    );

    fs::write(&toml_path, toml).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("src").join("lib.fer"), lib_src).map_err(|e| e.to_string())?;
    fs::write(target_dir.join("src").join("main.fer"), main_src).map_err(|e| e.to_string())?;
    Ok(toml_path)
}

pub fn discover_test_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_fer_files(root, &mut out);
    out.sort();
    out.into_iter()
        .filter(|p| {
            fs::read_to_string(p)
                .map(|s| has_test_block(&s))
                .unwrap_or(false)
        })
        .collect()
}

fn has_test_block(src: &str) -> bool {
    src.lines().any(|l| {
        let t = l.trim_start();
        t.starts_with("test \"")
    })
}

fn collect_fer_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if path.is_dir() {
            if matches!(
                name_str.as_ref(),
                ".git" | "target" | "node_modules" | "__pycache__" | "errors"
            ) {
                continue;
            }
            collect_fer_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("fer") {
            out.push(path);
        }
    }
}
