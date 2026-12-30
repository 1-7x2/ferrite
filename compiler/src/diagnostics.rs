pub const VERSION: &str = "0.4.0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoFix {
    pub kind: String,
    pub description: String,
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub replacement: String,
}

#[derive(Debug, Clone)]
pub struct FerriteError {
    pub code: String,
    pub message: String,
    pub file: Option<String>,
    pub line: usize,
    pub col: usize,
    pub why: String,
    pub fix: String,
    pub rule: String,
    pub auto_fix: Option<AutoFix>,
}

impl FerriteError {
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        line: usize,
        col: usize,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            file: None,
            line,
            col,
            why: String::new(),
            fix: String::new(),
            rule: String::new(),
            auto_fix: None,
        }
    }

    pub fn why(mut self, why: impl Into<String>) -> Self {
        self.why = why.into();
        self
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = fix.into();
        self
    }

    pub fn rule(mut self, rule: impl Into<String>) -> Self {
        self.rule = rule.into();
        self
    }

    pub fn with_file(mut self, file: impl Into<String>) -> Self {
        self.file = Some(file.into());
        self
    }

    pub fn with_auto_fix(mut self, af: AutoFix) -> Self {
        self.auto_fix = Some(af);
        self
    }

    pub fn render(&self, default_path: &str, source: &str) -> String {
        let path = self.file.as_deref().unwrap_or(default_path);
        let lines: Vec<&str> = source.lines().collect();
        let src = if self.line > 0 && self.line <= lines.len() {
            lines[self.line - 1]
        } else {
            ""
        };
        let pad = " ".repeat(self.col.saturating_sub(1));
        let numw = self.line.to_string().len();
        let sp = " ".repeat(numw);
        let mut out = vec![
            format!("error[{}]: {}", self.code, self.message),
            format!("{}--> {}:{}:{}", sp, path, self.line, self.col),
            format!("{} |", sp),
            format!("{} | {}", self.line, src),
            format!("{} | {}^", sp, pad),
        ];
        if !self.why.is_empty() {
            out.push(format!("{} = why: {}", sp, self.why));
        }
        if !self.fix.is_empty() {
            out.push(format!("{} = fix: {}", sp, self.fix));
        }
        if !self.rule.is_empty() {
            out.push(format!("{} = rule: SPEC.md {}", sp, self.rule));
        }
        out.join("\n")
    }

    pub fn to_json(&self, default_path: &str, source: Option<&str>) -> String {
        let path = self.file.as_deref().unwrap_or(default_path);
        let src_line = source.and_then(|s| {
            if self.line > 0 {
                s.lines().nth(self.line - 1)
            } else {
                None
            }
        });
        let mut s = String::new();
        s.push('{');
        s.push_str(&format!("\"code\": {}, ", json_str(&self.code)));
        s.push_str(&format!("\"file\": {}, ", json_str(path)));
        s.push_str(&format!("\"line\": {}, ", self.line));
        s.push_str(&format!("\"col\": {}, ", self.col));
        if let Some(sl) = src_line {
            s.push_str(&format!("\"source_line\": {}, ", json_str(sl)));
        }
        s.push_str(&format!("\"message\": {}, ", json_str(&self.message)));
        s.push_str(&format!("\"why\": {}, ", json_str(&self.why)));
        s.push_str(&format!("\"fix\": {}, ", json_str(&self.fix)));
        s.push_str(&format!("\"rule\": {}", json_str(&self.rule)));
        if let Some(af) = &self.auto_fix {
            s.push_str(", \"auto_fix\": {");
            s.push_str(&format!("\"kind\": {}, ", json_str(&af.kind)));
            s.push_str(&format!("\"description\": {}, ", json_str(&af.description)));
            s.push_str(&format!("\"line\": {}, ", af.line));
            s.push_str(&format!("\"col\": {}, ", af.col));
            s.push_str(&format!("\"end_line\": {}, ", af.end_line));
            s.push_str(&format!("\"end_col\": {}, ", af.end_col));
            s.push_str(&format!("\"replacement\": {}", json_str(&af.replacement)));
            s.push('}');
        }
        s.push('}');
        s
    }
}

pub fn json_str(s: &str) -> String {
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

/// Similarity score in [0.0, 1.0] using normalized Levenshtein + longest common substring blend,
/// closely matching Python's difflib.get_close_matches behavior.
pub fn similarity(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let (m, n) = (ac.len(), bc.len());
    if m == 0 || n == 0 {
        return 0.0;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = if ac[i - 1] == bc[j - 1] { 0 } else { 1 };
            let mut best = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            // Damerau transposition bonus for adjacent swaps like "lenght" -> "length"
            if i > 1 && j > 1 && ac[i - 1] == bc[j - 2] && ac[i - 2] == bc[j - 1] {
                let mut pp = vec![0; n + 1];
                let _ = &mut pp;
                if cost == 1 {
                    best = best.min(prev[j - 1]);
                }
            }
            curr[j] = best;
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let dist = prev[n] as f64;
    let max_len = m.max(n) as f64;
    let lev_score = 1.0 - (dist / max_len);

    // Prefix / common character ratio (helps short names like "len" vs "lenght")
    let mut common = 0usize;
    let mut used = vec![false; n];
    for &c in &ac {
        for (j, &d) in bc.iter().enumerate() {
            if !used[j] && c == d {
                used[j] = true;
                common += 1;
                break;
            }
        }
    }
    let dice = (2.0 * common as f64) / ((m + n) as f64);
    let prefix_bonus = if ac[0] == bc[0] { 0.08 } else { 0.0 };
    (0.6 * lev_score + 0.4 * dice + prefix_bonus).min(1.0)
}

pub fn close_matches(name: &str, candidates: &[String], max_n: usize, cutoff: f64) -> Vec<String> {
    let mut scored: Vec<(f64, &String)> = candidates
        .iter()
        .map(|c| (similarity(name, c), c))
        .filter(|(score, _)| *score >= cutoff)
        .collect();
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.cmp(b.1))
    });
    let mut out = Vec::new();
    for (_, c) in scored {
        if !out.contains(c) {
            out.push(c.clone());
            if out.len() >= max_n {
                break;
            }
        }
    }
    out
}

pub fn suggest(name: &str, candidates: &[String]) -> String {
    let hits = close_matches(name, candidates, 3, 0.52);
    if hits.is_empty() {
        String::new()
    } else {
        format!(" did you mean: {}?", hits.join(", "))
    }
}
