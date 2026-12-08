pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod opencode;

use crate::usage::{Provider, Record};
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

pub struct SourceResult {
    pub provider: Provider,
    pub records: Vec<Record>,
    pub files: usize,
    pub errors: Vec<String>,
}

/// Cheap string interning so millions of records share model/session names.
pub fn intern(s: &str) -> Arc<str> {
    static POOL: OnceLock<Mutex<HashSet<Arc<str>>>> = OnceLock::new();
    let pool = POOL.get_or_init(|| Mutex::new(HashSet::new()));
    let mut pool = pool.lock().unwrap();
    if let Some(v) = pool.get(s) {
        return v.clone();
    }
    let v: Arc<str> = Arc::from(s);
    pool.insert(v.clone());
    v
}

pub struct LoadReport {
    pub records: Vec<Record>,
    pub sources: Vec<(Provider, usize, usize)>,
    pub errors: Vec<String>,
}

pub fn load_all(progress: &dyn Fn(&str)) -> LoadReport {
    let loaders: [(&str, fn() -> SourceResult); 4] = [
        ("Antigravity conversations", antigravity::load),
        ("Codex sessions", codex::load),
        ("Claude Code transcripts", claude::load),
        ("OpenCode database", opencode::load),
    ];
    let mut records = Vec::new();
    let mut sources = Vec::new();
    let mut errors = Vec::new();
    for (label, f) in loaders {
        progress(&format!("Scanning {label}…"));
        let r = f();
        sources.push((r.provider, r.files, r.records.len()));
        errors.extend(r.errors);
        records.extend(r.records);
    }

    // Guard against the same request being logged twice (copied/forked
    // session files).
    let mut seen = HashSet::with_capacity(records.len());
    records.retain(|r| {
        seen.insert((
            r.provider,
            r.ts,
            r.input,
            r.cache_read,
            r.output,
            r.model.clone(),
        ))
    });
    records.sort_by_key(|r| r.ts);
    LoadReport {
        records,
        sources,
        errors,
    }
}
