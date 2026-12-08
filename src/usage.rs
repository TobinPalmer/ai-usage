use ratatui::style::Color;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Provider {
    Antigravity,
    ClaudeCode,
    Codex,
    OpenCode,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Provider::Antigravity => "Antigravity",
            Provider::ClaudeCode => "Claude Code",
            Provider::Codex => "Codex",
            Provider::OpenCode => "OpenCode",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Provider::Antigravity => "▲",
            Provider::ClaudeCode => "✻",
            Provider::Codex => "◎",
            Provider::OpenCode => "◆",
        }
    }

    pub fn color(self) -> Color {
        match self {
            Provider::Antigravity => Color::Rgb(139, 124, 246),
            Provider::ClaudeCode => Color::Rgb(217, 119, 87),
            Provider::Codex => Color::Rgb(220, 220, 220),
            Provider::OpenCode => Color::Rgb(94, 196, 150),
        }
    }
}

/// One model request (one API call) worth of token usage.
#[derive(Clone, Debug)]
pub struct Record {
    /// Unix timestamp in milliseconds.
    pub ts: i64,
    pub provider: Provider,
    pub model: Arc<str>,
    pub session: Arc<str>,
    /// Input tokens that were *not* served from cache.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Output tokens (including reasoning).
    pub output: u64,
    pub reasoning: u64,
    /// Filled in by the pricing pass.
    pub cost: Cost,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Cost {
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub output: f64,
    /// What the request would have cost with every input token billed at the
    /// uncached rate.
    pub no_cache: f64,
    pub priced: bool,
}

impl Record {
    pub fn tokens(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }
}
