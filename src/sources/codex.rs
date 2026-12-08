//! Codex CLI / Codex app-server rollouts: `~/.codex/sessions/**/rollout-*.jsonl`.
//!
//! Each model call emits an `event_msg` of type `token_count` carrying both the
//! cumulative session usage and the usage of the last request. The model in use
//! is announced by `turn_context` lines.

use super::{SourceResult, intern};
use crate::usage::{Cost, Provider, Record};
use memchr::memmem;
use rayon::prelude::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn roots() -> Vec<PathBuf> {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".codex")));
    let Some(home) = home else { return vec![] };
    vec![home.join("sessions"), home.join("archived_sessions")]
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
    let records: Vec<Record> = files
        .par_iter()
        .flat_map_iter(|p| parse_file(p).unwrap_or_default())
        .collect();
    SourceResult {
        provider: Provider::Codex,
        records,
        files: n,
        errors: vec![],
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Usage {
    input: u64,
    cached: u64,
    cache_write: u64,
    output: u64,
    reasoning: u64,
    total: u64,
}

fn usage(v: &Value) -> Option<Usage> {
    let g = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
    if !v.is_object() {
        return None;
    }
    Some(Usage {
        input: g("input_tokens"),
        cached: g("cached_input_tokens").max(g("cache_read_input_tokens")),
        cache_write: g("cache_write_input_tokens").max(g("cache_creation_input_tokens")),
        output: g("output_tokens"),
        reasoning: g("reasoning_output_tokens"),
        total: g("total_tokens"),
    })
}

fn parse_ts(v: &Value) -> Option<i64> {
    let s = v.get("timestamp")?.as_str()?;
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.timestamp_millis())
}

fn parse_file(path: &Path) -> std::io::Result<Vec<Record>> {
    let data = std::fs::read(path)?;
    let tc = memmem::Finder::new(b"\"token_count\"");
    let ctx = memmem::Finder::new(b"\"turn_context\"");
    let meta = memmem::Finder::new(b"\"session_meta\"");

    let fallback_session = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_start_matches("rollout-").to_string())
        .unwrap_or_default();
    let mut session: Arc<str> = intern(&fallback_session);
    let mut model: Arc<str> = intern("gpt-5");
    let mut prev_total: Option<Usage> = None;
    let mut out = Vec::new();

    for line in data.split(|b| *b == b'\n') {
        if line.len() < 20 {
            continue;
        }
        // Only the first ~200 bytes contain the record type; avoid scanning
        // huge tool outputs.
        let head = &line[..line.len().min(256)];
        let is_tc = tc.find(head).is_some();
        let is_ctx = !is_tc && ctx.find(head).is_some();
        let is_meta = !is_tc && !is_ctx && meta.find(head).is_some();
        if !(is_tc || is_ctx || is_meta) {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let payload = &v["payload"];
        if is_meta {
            if let Some(id) = payload
                .get("id")
                .or_else(|| payload.get("session_id"))
                .and_then(Value::as_str)
            {
                session = intern(id);
            }
            if let Some(m) = payload.get("model").and_then(Value::as_str) {
                model = intern(m);
            }
            continue;
        }
        if is_ctx {
            if let Some(m) = payload.get("model").and_then(Value::as_str) {
                model = intern(m);
            }
            continue;
        }
        if payload.get("type").and_then(Value::as_str) != Some("token_count") {
            continue;
        }
        let info = &payload["info"];
        if info.is_null() {
            continue;
        }
        let total = usage(&info["total_token_usage"]);
        let last = usage(&info["last_token_usage"]);
        // Codex re-emits the same token_count several times per turn; only a
        // change in the cumulative counter marks a new request.
        if total.is_some() && total == prev_total {
            continue;
        }
        prev_total = total;
        let Some(last) = last else { continue };
        if last.total == 0 && last.input == 0 && last.output == 0 {
            continue;
        }
        let Some(ts) = parse_ts(&v) else { continue };
        // OpenAI reports input_tokens *including* cached (and cache-write)
        // tokens.
        let cached = last.cached.min(last.input);
        let write = last.cache_write.min(last.input - cached);
        out.push(Record {
            ts,
            provider: Provider::Codex,
            model: model.clone(),
            session: session.clone(),
            input: last.input - cached - write,
            cache_read: cached,
            cache_write: write,
            output: last.output,
            reasoning: last.reasoning,
            cost: Cost::default(),
        });
    }
    Ok(out)
}
