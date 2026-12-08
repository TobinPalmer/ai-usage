//! Antigravity (CLI, IDE and the T3 Code ACP bridge) conversations.
//!
//! Every conversation ("cascade") is an SQLite database whose `steps` table
//! holds protobuf blobs. Step metadata field 9 is the model usage record:
//!
//! ```text
//! 1: model enum   2: uncached input   3: output   4: cache write
//! 5: cache read   9: reasoning tokens 10: visible output
//! ```
//!
//! `gen_metadata` rows map the model enum to its API name (field 1 → 3/19).

use super::{SourceResult, intern};
use crate::protobuf as pb;
use crate::usage::{Cost, Provider, Record};
use rayon::prelude::*;
use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn patterns() -> Vec<String> {
    let mut v = Vec::new();
    if let Some(h) = dirs::home_dir() {
        let h = h.display();
        v.push(format!("{h}/.gemini/antigravity-cli/conversations/*.db"));
        v.push(format!("{h}/.gemini/antigravity/conversations/*.db"));
        v.push(format!(
            "{h}/.t3/userdata/providers/antigravity/*/antigravity-acp/conversations/*.db"
        ));
    }
    if let Some(extra) = std::env::var_os("ANTIGRAVITY_CONVERSATIONS") {
        for d in std::env::split_paths(&extra) {
            v.push(format!("{}/*.db", d.display()));
        }
    }
    v
}

/// Enum → name pairs seen in the wild, used when a database has no
/// `gen_metadata` row for the enum.
const KNOWN_MODELS: &[(u64, &str)] = &[
    (1026, "claude-opus-4-6-thinking"),
    (1318, "gemini-3.8-flash"),
    (1401, "claude-opus-5-5"),
    (1406, "claude-opus-5-5"),
    (1466, "gemini-4-neon"),
    (1467, "gemini-4-neon"),
    (1525, "gemini-4-hydrogen-high"),
    (1528, "gemini-4-hydrogen"),
];

struct Raw {
    ts: i64,
    model_enum: u64,
    input: u64,
    output: u64,
    cache_write: u64,
    cache_read: u64,
    reasoning: u64,
}

struct DbResult {
    session: String,
    models: HashMap<u64, String>,
    raws: Vec<Raw>,
}

pub fn load() -> SourceResult {
    let mut files: Vec<PathBuf> = Vec::new();
    for p in patterns() {
        if let Ok(paths) = glob::glob(&p) {
            files.extend(paths.flatten());
        }
    }
    files.sort();
    files.dedup();
    let n = files.len();
    let results: Vec<Result<DbResult, String>> = files
        .par_iter()
        .map(|p| parse_db(p).map_err(|e| format!("{}: {e}", p.display())))
        .collect();

    let mut global: HashMap<u64, String> = KNOWN_MODELS
        .iter()
        .map(|(k, v)| (*k, v.to_string()))
        .collect();
    let mut ok = Vec::new();
    let mut errors = Vec::new();
    for r in results {
        match r {
            Ok(db) => {
                for (k, v) in &db.models {
                    global.insert(*k, v.clone());
                }
                ok.push(db);
            }
            Err(e) => errors.push(e),
        }
    }

    let mut records = Vec::new();
    for db in ok {
        let session: Arc<str> = intern(&db.session);
        for raw in db.raws {
            let name = db
                .models
                .get(&raw.model_enum)
                .or_else(|| global.get(&raw.model_enum))
                .cloned()
                .unwrap_or_else(|| match raw.model_enum {
                    0 => "antigravity-unknown".to_string(),
                    e => format!("antigravity-model-{e}"),
                });
            records.push(Record {
                ts: raw.ts,
                provider: Provider::Antigravity,
                model: intern(&name),
                session: session.clone(),
                input: raw.input,
                cache_read: raw.cache_read,
                cache_write: raw.cache_write,
                output: raw.output,
                reasoning: raw.reasoning,
                cost: Cost::default(),
            });
        }
    }
    SourceResult {
        provider: Provider::Antigravity,
        records,
        files: n,
        errors,
    }
}

fn parse_db(path: &Path) -> rusqlite::Result<DbResult> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(std::time::Duration::from_secs(2))?;

    let mut session = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();

    // Model names (and the root conversation id, so sub-agents roll up into
    // the conversation that spawned them).
    let mut models = HashMap::new();
    let has_gen: bool = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name='gen_metadata'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|c| c > 0)
        .unwrap_or(false);
    if has_gen {
        let mut stmt = conn.prepare("SELECT data FROM gen_metadata")?;
        let mut rows = stmt.query([])?;
        let mut root_found = false;
        while let Some(row) = rows.next()? {
            let Ok(Some(data)) = row.get::<_, Option<Vec<u8>>>(0) else {
                continue;
            };
            let Some(gen_rec) = pb::get(&data, 1).and_then(|v| v.as_bytes()) else {
                continue;
            };
            let enum_id = pb::get_u64(gen_rec, 3);
            if let Some(name) = pb::get(gen_rec, 19).and_then(|v| v.as_str())
                && enum_id != 0
                && !name.is_empty()
            {
                models.insert(enum_id, name.to_string());
            }
            if !root_found {
                for (f, v) in pb::fields(gen_rec) {
                    if f != 20 {
                        continue;
                    }
                    let Some(kv) = v.as_bytes() else { continue };
                    if pb::get(kv, 1).and_then(|k| k.as_str()) == Some("root_cascade_id")
                        && let Some(root) = pb::get(kv, 2).and_then(|k| k.as_str())
                        && !root.is_empty()
                    {
                        session = root.to_string();
                        root_found = true;
                    }
                }
            }
        }
    }

    let mut raws = Vec::new();
    let mut stmt = conn.prepare("SELECT metadata FROM steps WHERE metadata IS NOT NULL")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Ok(Some(md)) = row.get::<_, Option<Vec<u8>>>(0) else {
            continue;
        };
        let mut usage = None;
        let (mut t7, mut t8, mut t6, mut t1) = (None, None, None, None);
        for (f, v) in pb::fields(&md) {
            match (f, v.as_bytes()) {
                (9, Some(b)) => usage = Some(b),
                (7, Some(b)) => t7 = pb::timestamp_ms(b),
                (8, Some(b)) => t8 = pb::timestamp_ms(b),
                (6, Some(b)) => t6 = pb::timestamp_ms(b),
                (1, Some(b)) => t1 = pb::timestamp_ms(b),
                _ => {}
            }
        }
        let Some(u) = usage else { continue };
        let Some(ts) = t7.or(t8).or(t6).or(t1) else {
            continue;
        };
        let raw = Raw {
            ts,
            model_enum: pb::get_u64(u, 1),
            input: pb::get_u64(u, 2),
            output: pb::get_u64(u, 3),
            cache_write: pb::get_u64(u, 4),
            cache_read: pb::get_u64(u, 5),
            reasoning: pb::get_u64(u, 9),
        };
        if raw.input + raw.output + raw.cache_read + raw.cache_write == 0 {
            continue;
        }
        raws.push(raw);
    }
    Ok(DbResult {
        session,
        models,
        raws,
    })
}
