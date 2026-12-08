//! API price table. Uses LiteLLM's community-maintained price list
//! (`model_prices_and_context_window.json`), cached for a day under the user
//! cache dir, falling back to T3 Code's local copy and finally to a small
//! built-in table.

use crate::usage::{Cost, Record};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const LITELLM_URL: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";

#[derive(Clone, Copy, Debug, Default)]
pub struct Rates {
    /// USD per token.
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

#[derive(Clone, Debug)]
pub struct Price {
    pub key: String,
    pub base: Rates,
    /// Long-context tier: (prompt-token threshold, rates above it).
    pub tier: Option<(u64, Rates)>,
}

impl Price {
    pub fn rates_for(&self, prompt_tokens: u64) -> Rates {
        match self.tier {
            Some((threshold, r)) if prompt_tokens > threshold => r,
            _ => self.base,
        }
    }
}

pub struct PriceTable {
    by_name: HashMap<String, (u8, Price)>,
    pub source: String,
    cache: std::sync::Mutex<HashMap<String, Option<Price>>>,
}

fn cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("ai-usage"))
}

fn provider_rank(provider: &str) -> u8 {
    match provider {
        "openai" | "anthropic" | "gemini" | "vertex_ai-language-models" => 0,
        "vertex_ai" | "vertex_ai-anthropic_models" => 1,
        "azure" | "bedrock" | "bedrock_converse" => 3,
        "openrouter" => 4,
        _ => 5,
    }
}

impl PriceTable {
    /// Load prices. `offline` skips the network refresh.
    pub fn load(offline: bool) -> PriceTable {
        let cached = cache_dir().map(|d| d.join("litellm-prices.json"));
        let fresh = cached
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok())
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age < Duration::from_secs(24 * 3600));

        if !fresh
            && !offline
            && let Some(path) = &cached
            && let Some(body) = fetch(LITELLM_URL)
            && serde_json::from_str::<Value>(&body).is_ok()
        {
            let _ = std::fs::create_dir_all(path.parent().unwrap());
            let _ = std::fs::write(path, &body);
        }

        if let Some(path) = &cached
            && let Ok(body) = std::fs::read_to_string(path)
            && let Ok(v) = serde_json::from_str::<Value>(&body)
        {
            return Self::from_json(&v, "LiteLLM prices".into());
        }

        // T3 Code keeps its own copy of the same document.
        if let Some(h) = dirs::home_dir() {
            let p = h.join(".t3/userdata/usage-model-rates.json");
            if let Ok(body) = std::fs::read_to_string(&p)
                && let Ok(v) = serde_json::from_str::<Value>(&body)
            {
                let doc = v.get("document").unwrap_or(&v);
                return Self::from_json(doc, "T3 Code prices".into());
            }
        }
        Self::builtin()
    }

    fn from_json(doc: &Value, source: String) -> PriceTable {
        let mut by_name: HashMap<String, (u8, Price)> = HashMap::new();
        let Some(obj) = doc.as_object() else {
            return Self::builtin();
        };
        for (key, v) in obj {
            let Some(price) = parse_entry(key, v) else {
                continue;
            };
            let provider = v
                .get("litellm_provider")
                .and_then(Value::as_str)
                .unwrap_or("");
            let mut rank = provider_rank(provider);
            if key.contains('/') {
                rank = rank.saturating_add(1);
            }
            let bare = key.rsplit('/').next().unwrap_or(key).to_lowercase();
            // Strip region prefixes like "us.anthropic." used by Bedrock.
            let bare = bare
                .rsplit_once("anthropic.")
                .map(|(_, b)| b.to_string())
                .unwrap_or(bare);
            match by_name.get(&bare) {
                Some((r, _)) if *r <= rank => {}
                _ => {
                    by_name.insert(bare, (rank, price));
                }
            }
        }
        let mut t = PriceTable {
            by_name,
            source,
            cache: Default::default(),
        };
        for (k, p) in builtin_prices() {
            t.by_name.entry(k).or_insert((9, p));
        }
        t
    }

    fn builtin() -> PriceTable {
        PriceTable {
            by_name: builtin_prices().into_iter().map(|(k, p)| (k, (9, p))).collect(),
            source: "built-in prices".into(),
            cache: Default::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Find the price for a model name as reported by a coding agent, e.g.
    /// `claude-opus-5-5-max`, `gemini-4-neon-high`, `gpt-6.2-sol`.
    pub fn lookup(&self, model: &str) -> Option<Price> {
        if let Some(hit) = self.cache.lock().unwrap().get(model) {
            return hit.clone();
        }
        let res = self.lookup_uncached(model);
        self.cache
            .lock()
            .unwrap()
            .insert(model.to_string(), res.clone());
        res
    }

    fn lookup_uncached(&self, model: &str) -> Option<Price> {
        let m = model.trim().to_lowercase();
        let m = m.rsplit('/').next().unwrap_or(&m).to_string();
        let mut candidates = vec![m.clone()];
        // claude-opus-4.6 → claude-opus-4-6
        candidates.push(m.replace('.', "-"));
        // Strip a trailing -YYYYMMDD date.
        for c in candidates.clone() {
            if let Some((head, tail)) = c.rsplit_once('-')
                && tail.len() == 8
                && tail.chars().all(|ch| ch.is_ascii_digit())
            {
                candidates.push(head.to_string());
            }
        }
        for c in &candidates {
            if let Some((_, p)) = self.by_name.get(c) {
                return Some(p.clone());
            }
        }
        // Peel off effort / variant suffixes: -high, -max, -thinking, ...
        const SUFFIXES: &[&str] = &[
            "high", "xhigh", "medium", "low", "minimal", "none", "max", "thinking", "n", "fast",
            "latest", "preview", "exp", "think", "nothink", "1m", "200k",
        ];
        for c in &candidates {
            let mut cur = c.as_str();
            while let Some((head, tail)) = cur.rsplit_once('-') {
                if !SUFFIXES.contains(&tail) || head.is_empty() {
                    break;
                }
                cur = head;
                if let Some((_, p)) = self.by_name.get(cur) {
                    return Some(p.clone());
                }
            }
        }
        // Last resort: progressively shorter prefixes (keep ≥ 2 segments).
        for c in &candidates {
            let mut cur = c.as_str();
            while let Some((head, _)) = cur.rsplit_once('-') {
                if !head.contains('-') {
                    break;
                }
                cur = head;
                if let Some((_, p)) = self.by_name.get(cur) {
                    return Some(p.clone());
                }
            }
        }
        None
    }

    /// Attach an API cost estimate to every record.
    pub fn apply(&self, records: &mut [Record]) {
        for r in records {
            r.cost = match self.lookup(&r.model) {
                Some(p) => cost_of(&p, r),
                None => Cost::default(),
            };
        }
    }
}

pub fn cost_of(p: &Price, r: &Record) -> Cost {
    let prompt = r.input + r.cache_read + r.cache_write;
    let rates = p.rates_for(prompt);
    let input = r.input as f64 * rates.input;
    let cache_read = r.cache_read as f64 * rates.cache_read;
    let cache_write = r.cache_write as f64 * rates.cache_write;
    let output = r.output as f64 * rates.output;
    Cost {
        input,
        cache_read,
        cache_write,
        output,
        no_cache: prompt as f64 * rates.input + output,
        priced: true,
    }
}

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64)
}

fn parse_entry(key: &str, v: &Value) -> Option<Price> {
    let input = num(v, "input_cost_per_token")?;
    let output = num(v, "output_cost_per_token").unwrap_or(0.0);
    if input == 0.0 && output == 0.0 {
        return None;
    }
    if let Some(mode) = v.get("mode").and_then(Value::as_str)
        && !matches!(mode, "chat" | "responses" | "completion")
    {
        return None;
    }
    let provider = v
        .get("litellm_provider")
        .and_then(Value::as_str)
        .unwrap_or("");
    let anthropic = provider.contains("anthropic") || key.contains("claude");
    let cache_read = num(v, "cache_read_input_token_cost").unwrap_or(input);
    let cache_write = num(v, "cache_creation_input_token_cost")
        .unwrap_or(if anthropic { input * 1.25 } else { input });
    let base = Rates {
        input,
        output,
        cache_read,
        cache_write,
    };

    // Long-context tiers, e.g. input_cost_per_token_above_200k_tokens.
    let mut tier = None;
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            let Some(rest) = k.strip_prefix("input_cost_per_token_above_") else {
                continue;
            };
            let Some(num_k) = rest.strip_suffix("k_tokens") else {
                continue;
            };
            let Ok(thousands) = num_k.parse::<u64>() else {
                continue;
            };
            let Some(tin) = val.as_f64() else { continue };
            let sfx = format!("above_{num_k}k_tokens");
            let tout = num(v, &format!("output_cost_per_token_{sfx}")).unwrap_or(output);
            let tcr = num(v, &format!("cache_read_input_token_cost_{sfx}"))
                .unwrap_or(cache_read * tin / input.max(f64::MIN_POSITIVE));
            let tcw = num(v, &format!("cache_creation_input_token_cost_{sfx}"))
                .unwrap_or(cache_write * tin / input.max(f64::MIN_POSITIVE));
            let t = (
                thousands * 1000,
                Rates {
                    input: tin,
                    output: tout,
                    cache_read: tcr,
                    cache_write: tcw,
                },
            );
            // Use the lowest threshold tier.
            if tier.is_none_or(|(th, _)| t.0 < th) {
                tier = Some(t);
            }
        }
    }
    Some(Price {
        key: key.to_string(),
        base,
        tier,
    })
}

fn builtin_prices() -> Vec<(String, Price)> {
    // (name, input $/M, output $/M, cache read $/M, cache write $/M)
    let table: &[(&str, f64, f64, f64, f64)] = &[
        ("claude-opus-5-5", 4.0, 20.0, 0.2, 5.0),
        ("claude-opus-5", 5.0, 25.0, 0.5, 6.25),
        ("claude-opus-4-6", 5.0, 25.0, 0.5, 6.25),
        ("claude-sonnet-4-5", 3.0, 15.0, 0.3, 3.75),
        ("claude-haiku-4-5", 1.0, 5.0, 0.1, 1.25),
        ("gemini-4-neon", 3.0, 15.0, 0.15, 3.0),
        ("gemini-4-argon", 4.0, 20.0, 0.2, 4.0),
        ("gemini-4-carbon", 4.0, 20.0, 0.2, 4.0),
        ("gemini-4-hydrogen", 1.5, 7.5, 0.075, 1.5),
        ("gemini-3.8-flash", 0.75, 3.75, 0.075, 0.75),
        ("gpt-6.2-sol", 2.0, 10.0, 0.1, 2.5),
        ("gpt-6.1-sol", 2.0, 10.0, 0.1, 2.5),
        ("gpt-6-sol", 2.0, 10.0, 0.2, 2.5),
        ("gpt-6-luna", 0.1, 0.5, 0.01, 0.125),
        ("gpt-6-astra", 10.0, 50.0, 1.0, 12.5),
        ("gpt-5.6-terra", 2.0, 12.0, 0.2, 2.5),
        ("gpt-5.6", 5.0, 30.0, 0.5, 6.25),
        ("gpt-5", 1.25, 10.0, 0.125, 1.25),
    ];
    table
        .iter()
        .map(|(k, i, o, cr, cw)| {
            (
                k.to_string(),
                Price {
                    key: format!("builtin:{k}"),
                    base: Rates {
                        input: i / 1e6,
                        output: o / 1e6,
                        cache_read: cr / 1e6,
                        cache_write: cw / 1e6,
                    },
                    tier: None,
                },
            )
        })
        .collect()
}

fn fetch(url: &str) -> Option<String> {
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "8", url])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> PriceTable {
        PriceTable::builtin()
    }

    #[test]
    fn strips_variant_suffixes() {
        let t = table();
        assert!(t.lookup("claude-opus-5-5-max").is_some());
        assert!(t.lookup("gemini-4-neon-high").is_some());
        assert!(t.lookup("gemini-4-hydrogen-xhigh").is_some());
        assert!(t.lookup("gemini-3.8-flash-n").is_some());
        assert!(t.lookup("totally-unknown-model").is_none());
    }

    #[test]
    fn cached_tokens_are_cheaper() {
        let t = table();
        let p = t.lookup("claude-opus-5-5").unwrap();
        let mut r = Record {
            ts: 0,
            provider: crate::usage::Provider::ClaudeCode,
            model: "claude-opus-5-5".into(),
            session: "s".into(),
            input: 1_000_000,
            cache_read: 1_000_000,
            cache_write: 0,
            output: 0,
            reasoning: 0,
            cost: Cost::default(),
        };
        r.cost = cost_of(&p, &r);
        assert!((r.cost.input - 4.0).abs() < 1e-9);
        assert!((r.cost.cache_read - 0.2).abs() < 1e-9);
        assert!((r.cost.no_cache - 8.0).abs() < 1e-9);
    }
}
