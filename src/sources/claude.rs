//! Claude Code transcripts: `~/.claude/projects/**/*.jsonl` (and the XDG
//! location `~/.config/claude/projects`).

use super::{SourceResult, intern};
use crate::usage::{Cost, Provider, Record};
use memchr::memmem;
use rayon::prelude::*;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn roots() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(dirs) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        for d in std::env::split_paths(&dirs) {
            v.push(d.join("projects"));
        }
    }
    if let Some(h) = dirs::home_dir() {
        v.push(h.join(".claude").join("projects"));
        v.push(h.join(".config").join("claude").join("projects"));
    }
    v
}

pub fn load() -> SourceResult {
    let mut files = Vec::new();
    for root in roots() {
        let pattern = format!("{}/**/*.jsonl", root.display());
        if let Ok(paths) = glob::glob(&pattern) {
            files.extend(paths.flatten());
        }
    }
    let n = files.len();
    let parsed: Vec<(String, Record)> = files
        .par_iter()
        .flat_map_iter(|p| parse_file(p).unwrap_or_default())
        .collect();

    // The same API response is written several times while streaming and is
    // copied into resumed sessions. Keep one record per message/request id,
    // preferring the one with the most output (the final one).
    let mut dedup: HashMap<String, Record> = HashMap::with_capacity(parsed.len());
    let mut records = Vec::new();
    for (key, r) in parsed {
        if key.is_empty() {
            records.push(r);
            continue;
        }
        match dedup.get_mut(&key) {
            Some(existing) if existing.output >= r.output => {}
            Some(existing) => *existing = r,
            None => {
                dedup.insert(key, r);
            }
        }
    }
    records.extend(dedup.into_values());
    SourceResult {
        provider: Provider::ClaudeCode,
        records,
        files: n,
        errors: vec![],
    }
}

fn parse_file(path: &Path) -> std::io::Result<Vec<(String, Record)>> {
    let data = std::fs::read(path)?;
    let finder = memmem::Finder::new(b"\"usage\"");
    let fallback_session = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    let mut out = Vec::new();
    for line in data.split(|b| *b == b'\n') {
        if finder.find(line).is_none() {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let msg = &v["message"];
        let u = &msg["usage"];
        if !u.is_object() {
            continue;
        }
        let g = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
        let input = g("input_tokens");
        let cache_write = g("cache_creation_input_tokens");
        let cache_read = g("cache_read_input_tokens");
        let output = g("output_tokens");
        if input + cache_write + cache_read + output == 0 {
            continue;
        }
        let Some(ts) = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.timestamp_millis())
        else {
            continue;
        };
        let model = msg
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("claude-unknown");
        if model == "<synthetic>" {
            continue;
        }
        let session = v
            .get("sessionId")
            .and_then(Value::as_str)
            .unwrap_or(&fallback_session);
        let key = match (
            msg.get("id").and_then(Value::as_str),
            v.get("requestId").and_then(Value::as_str),
        ) {
            (Some(m), Some(r)) => format!("{m}:{r}"),
            (Some(m), None) => m.to_string(),
            _ => String::new(),
        };
        out.push((
            key,
            Record {
                ts,
                provider: Provider::ClaudeCode,
                model: intern(model),
                session: intern(session),
                input,
                cache_read,
                cache_write,
                output,
                reasoning: 0,
                cost: Cost::default(),
            },
        ));
    }
    Ok(out)
}
