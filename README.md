# ai-usage

Terminal dashboard (ratatui) for local AI coding-agent usage, modelled on T3 Code's Usage panel.
It reads local session logs, works out cost per model at API list prices (using cached-token
rates), and compares that with what the same tokens would cost without caching.

Prebuilt binaries for Linux, macOS and Windows (x86_64 + arm64) are on the
[Releases](https://github.com/TobinPalmer/ai-usage/releases) page. Every push to `master` updates the
`latest` pre-release, and pushing a `v*` tag publishes a versioned release.

```
cargo install --path .     # or: cargo run --release
ai-usage                   # TUI
ai-usage -p 7d             # start on a period: 24h | 7d | 30d | 90d
ai-usage --summary         # plain-text report
ai-usage --offline         # don't refresh the price list
```

## Data sources (read-only)
| Provider    | Location |
|-------------|----------|
| Antigravity | `~/.gemini/antigravity*/conversations/*.db`, T3 Code's `~/.t3/userdata/providers/antigravity/*/antigravity-acp/conversations/*.db` (`$ANTIGRAVITY_CONVERSATIONS`) |
| Codex       | `~/.codex/sessions/**/*.jsonl`, `archived_sessions` (`$CODEX_HOME`) |
| Claude Code | `~/.claude/projects`, `~/.config/claude/projects` (`$CLAUDE_CONFIG_DIR`) |
| OpenCode    | `~/.local/share/opencode/opencode.db` |

## Pricing
1. LiteLLM `model_prices_and_context_window.json`, cached in `~/.cache/ai-usage/` and refreshed daily
2. T3 Code's `~/.t3/userdata/usage-model-rates.json`
3. Built-in table

Each request is billed as uncached input × input rate + cache reads × cache-read rate +
cache writes × cache-write rate + output (including reasoning) × output rate. Long-context tiers
apply per request. "No cache" bills every prompt token at the full input rate. Models with no
price (e.g. local models) show as `—` and are flagged.

## Keys
`1-4` / `←→` period · `c`/`t` cost/tokens · `p` provider filter · `b` model/time breakdown ·
`↑↓ PgUp PgDn g G` select · `Enter` model details · `r` reload · `?` help · `q` quit
