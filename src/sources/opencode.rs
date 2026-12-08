//! OpenCode: `~/.local/share/opencode/opencode.db` (assistant messages carry a
//! JSON blob with model + token usage).

use super::{SourceResult, intern};
use crate::usage::{Cost, Provider, Record};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::path::PathBuf;

pub fn db_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".local").join("share")))?;
    Some(base.join("opencode").join("opencode.db"))
}

pub fn load() -> SourceResult {
    let mut res = SourceResult {
        provider: Provider::OpenCode,
        records: vec![],
        files: 0,
        errors: vec![],
    };
    let Some(path) = db_path().filter(|p| p.exists()) else {
        return res;
    };
    res.files = 1;
    match read(&path) {
        Ok(r) => res.records = r,
        Err(e) => res.errors.push(format!("{}: {e}", path.display())),
    }
    res
}

fn read(path: &std::path::Path) -> rusqlite::Result<Vec<Record>> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(std::time::Duration::from_secs(2))?;
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")?
        .query_map([], |r| r.get(0))?
        .flatten()
        .collect();
    let query = if tables.iter().any(|t| t == "session_message") {
        "SELECT session_id, time_created, data FROM session_message WHERE type='assistant'"
    } else if tables.iter().any(|t| t == "message") {
        "SELECT session_id, time_created, data FROM message"
    } else {
        return Ok(vec![]);
    };
    let mut out = Vec::new();
    let mut stmt = conn.prepare(query)?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let session: String = row.get(0).unwrap_or_default();
        let created: i64 = row.get(1).unwrap_or(0);
        let data: String = row.get(2).unwrap_or_default();
        let Ok(v) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        let t = &v["tokens"];
        if !t.is_object() {
            continue;
        }
        let g = |v: &Value| v.as_u64().unwrap_or(0);
        let input = g(&t["input"]);
        let output = g(&t["output"]);
        let reasoning = g(&t["reasoning"]);
        let cache_read = g(&t["cache"]["read"]);
        let cache_write = g(&t["cache"]["write"]);
        if input + output + reasoning + cache_read + cache_write == 0 {
            continue;
        }
        let model = v["model"]["id"]
            .as_str()
            .or_else(|| v["modelID"].as_str())
            .unwrap_or("unknown");
        let ts = v["time"]["created"].as_i64().unwrap_or(created);
        out.push(Record {
            ts,
            provider: Provider::OpenCode,
            model: intern(model),
            session: intern(&session),
            input,
            cache_read,
            cache_write,
            // OpenCode reports reasoning separately; it is billed as output.
            output: output + reasoning,
            reasoning,
            cost: Cost::default(),
        });
    }
    Ok(out)
}
