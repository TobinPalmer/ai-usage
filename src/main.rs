mod app;
mod fmt;
mod pricing;
mod protobuf;
mod sources;
mod stats;
mod ui;
mod usage;

use app::App;
use chrono::Local;
use stats::Period;

const HELP: &str = "\
ai-usage — terminal dashboard of local AI coding-agent usage and API cost estimates

USAGE:
    ai-usage [OPTIONS]

OPTIONS:
    -p, --period <24h|7d|30d|90d>   Initial period (default 24h)
    -s, --summary                   Print a text summary instead of the TUI
        --offline                   Don't refresh the API price list from the network
    -h, --help                      Show this help

DATA SOURCES:
    Antigravity  ~/.gemini/antigravity-cli/conversations/*.db (+ T3 Code ACP bridge)
    Codex        ~/.codex/sessions/**/*.jsonl          ($CODEX_HOME)
    Claude Code  ~/.claude/projects/**/*.jsonl         ($CLAUDE_CONFIG_DIR)
    OpenCode     ~/.local/share/opencode/opencode.db

PRICES:
    LiteLLM model_prices_and_context_window.json, cached 24h in ~/.cache/ai-usage
";

fn parse_period(s: &str) -> Option<Period> {
    match s.trim().to_lowercase().as_str() {
        "24h" | "1d" | "day" | "24" => Some(Period::Day),
        "7d" | "7" | "week" => Some(Period::Week),
        "30d" | "30" | "month" => Some(Period::Month),
        "90d" | "90" | "quarter" => Some(Period::Quarter),
        _ => None,
    }
}

fn main() -> anyhow::Result<()> {
    let mut period = Period::Day;
    let mut summary = false;
    let mut offline = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(());
            }
            "-s" | "--summary" => summary = true,
            "--offline" => offline = true,
            "-p" | "--period" => {
                let v = args.next().unwrap_or_default();
                period = parse_period(&v).ok_or_else(|| {
                    anyhow::anyhow!("invalid period '{v}' (use 24h, 7d, 30d, 90d)")
                })?;
            }
            other => {
                if let Some(v) = other.strip_prefix("--period=")
                    && let Some(p) = parse_period(v)
                {
                    period = p;
                    continue;
                }
                anyhow::bail!("unknown argument '{other}' (see --help)");
            }
        }
    }

    if summary {
        return print_summary(period, offline);
    }

    let mut terminal = ratatui::init();
    crossterm::execute!(std::io::stdout(), crossterm::event::EnableMouseCapture).ok();
    let result = App::new(period, offline).run(&mut terminal);
    crossterm::execute!(std::io::stdout(), crossterm::event::DisableMouseCapture).ok();
    ratatui::restore();
    result
}

fn print_summary(period: Period, offline: bool) -> anyhow::Result<()> {
    let (report, prices, elapsed) = app::load(offline, None, &|s| eprintln!("{s}"));
    eprintln!(
        "Loaded {} requests in {:.2}s · prices: {} ({} models)",
        report.records.len(),
        elapsed.as_secs_f64(),
        prices.source,
        prices.len()
    );
    for (p, files, n) in &report.sources {
        eprintln!("  {:<12} {:>5} files  {:>8} requests", p.name(), files, n);
    }
    for e in report.errors.iter().take(5) {
        eprintln!("  warning: {e}");
    }
    let snap = stats::compute(&report.records, period, None, Local::now());
    let t = &snap.total;
    println!();
    println!(
        "{} — {} · {} sessions · API estimate",
        period.label(),
        fmt::money(t.cost()),
        snap.sessions
    );
    for p in &snap.providers {
        println!(
            "  {:<12} {:>3} sessions  {:>12}  {:>7} tokens",
            p.provider.name(),
            p.sessions,
            fmt::money(p.totals.cost()),
            fmt::tokens(p.totals.tokens())
        );
    }
    println!(
        "\nTokens: {} processed · {} cached ({:.0}%) · {} uncached · {} output",
        fmt::tokens(t.tokens()),
        fmt::tokens(t.cache_read),
        t.cache_hit_rate() * 100.0,
        fmt::tokens(t.input + t.cache_write),
        fmt::tokens(t.output)
    );
    println!(
        "Cost:   input {} · cache read {} · cache write {} · output {}",
        fmt::money(t.cost_input),
        fmt::money(t.cost_cache_read),
        fmt::money(t.cost_cache_write),
        fmt::money(t.cost_output)
    );
    println!(
        "        without caching {} · saved {}\n",
        fmt::money(t.no_cache),
        fmt::money(t.savings())
    );
    println!(
        "{:<3} {:<30} {:<12} {:>7} {:>9} {:>9} {:>9} {:>12} {:>12} {:>7}",
        "#", "Model", "Provider", "Calls", "Input", "Cached", "Output", "API cost", "No cache", "Share"
    );
    let total = t.cost().max(f64::MIN_POSITIVE);
    for (i, m) in snap.models.iter().enumerate() {
        let mt = &m.totals;
        let priced = prices.lookup(&m.model).is_some();
        let money = |v: f64| if priced { fmt::money(v) } else { "—".into() };
        println!(
            "{:<3} {:<30} {:<12} {:>7} {:>9} {:>9} {:>9} {:>12} {:>12} {:>7}",
            i + 1,
            m.model,
            m.provider.name(),
            mt.calls,
            fmt::tokens(mt.input + mt.cache_write),
            fmt::tokens(mt.cache_read),
            fmt::tokens(mt.output),
            money(mt.cost()),
            money(mt.no_cache),
            fmt::pct(mt.cost() / total)
        );
    }
    Ok(())
}
