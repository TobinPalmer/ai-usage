use crate::app::{App, Breakdown, Metric};
use crate::fmt;
use crate::stats::{Period, Snapshot, Totals};
use crate::usage::Provider;
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Cell, Clear, Paragraph, Row, Table, Wrap};

const FG: Color = Color::Rgb(232, 232, 236);
const MUTED: Color = Color::Rgb(150, 150, 158);
const DIM: Color = Color::Rgb(96, 96, 104);
const GRID: Color = Color::Rgb(48, 48, 54);
const PANEL: Color = Color::Rgb(30, 30, 36);
const ACCENT: Color = Color::Rgb(139, 124, 246);
const GOOD: Color = Color::Rgb(110, 200, 140);

const C_INPUT: Color = Color::Rgb(110, 110, 120);
const C_CACHE_READ: Color = Color::Rgb(60, 60, 68);
const C_CACHE_WRITE: Color = Color::Rgb(150, 130, 200);
const C_OUTPUT: Color = Color::Rgb(200, 200, 206);

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let [header, rule, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_header(f, app, header);
    f.render_widget(
        Paragraph::new("─".repeat(rule.width as usize)).fg(GRID),
        rule,
    );
    draw_footer(f, app, footer);

    let Some(snap) = app.snapshot.take() else {
        draw_loading(f, app, body);
        return;
    };
    draw_body(f, app, &snap, body);
    if app.show_detail {
        draw_detail(f, app, &snap, area);
    }
    app.snapshot = Some(snap);
    if app.show_help {
        draw_help(f, area);
    }
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let mut left = vec![
        Span::raw(" "),
        Span::styled("Usage", Style::new().fg(MUTED)),
        Span::styled("  /  ", Style::new().fg(DIM)),
    ];
    match app.filter {
        None => left.push(Span::styled("All providers", Style::new().fg(FG).bold())),
        Some(p) => {
            left.push(Span::styled(format!("{} ", p.icon()), Style::new().fg(p.color())));
            left.push(Span::styled(p.name(), Style::new().fg(FG).bold()));
        }
    }
    left.push(Span::styled(" ▾", Style::new().fg(DIM)));
    if let Some(msg) = &app.loading {
        let s = SPINNER[(app.tick as usize) % SPINNER.len()];
        left.push(Span::styled(format!("   {s} {msg}"), Style::new().fg(DIM)));
    }

    let mut right: Vec<Span> = Vec::new();
    for p in Period::ALL {
        right.push(tab(p.label(), p == app.period));
        right.push(Span::raw(" "));
    }
    right.push(Span::styled(" │ ", Style::new().fg(GRID)));
    right.push(tab("Cost", app.metric == Metric::Cost));
    right.push(Span::raw(" "));
    right.push(tab("Tokens", app.metric == Metric::Tokens));
    right.push(Span::raw(" "));
    let rw: usize = right.iter().map(|s| s.width()).sum();
    let [l, r] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(rw as u16)]).areas(area);
    f.render_widget(Paragraph::new(Line::from(left)), l);
    f.render_widget(Paragraph::new(Line::from(right)), r);
}

fn tab(label: &str, active: bool) -> Span<'static> {
    if active {
        Span::styled(
            format!(" {label} "),
            Style::new().fg(FG).bg(Color::Rgb(52, 52, 60)).bold(),
        )
    } else {
        Span::styled(format!(" {label} "), Style::new().fg(MUTED))
    }
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let key = |k: &'static str| Span::styled(k, Style::new().fg(FG).bold());
    let txt = |t: &'static str| Span::styled(t, Style::new().fg(DIM));
    let mut spans = vec![
        Span::raw(" "),
        key("←/→"),
        txt(" period  "),
        key("c/t"),
        txt(" cost/tokens  "),
        key("p"),
        txt(" provider  "),
        key("b"),
        txt(" model/time  "),
        key("↑↓"),
        txt(" select  "),
        key("⏎"),
        txt(" details  "),
        key("r"),
        txt(" refresh  "),
        key("?"),
        txt(" help  "),
        key("q"),
        txt(" quit"),
    ];
    let mut info = String::new();
    if let Some(p) = &app.prices {
        info.push_str(&format!("{} ", p.source));
    }
    if let Some(t) = app.loaded_at {
        info.push_str(&format!("· updated {} ", t.format("%-I:%M %p")));
    }
    let lw: usize = spans.iter().map(|s| s.width()).sum();
    if lw + info.len() + 2 < area.width as usize {
        let pad = area.width as usize - lw - info.chars().count();
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(info, Style::new().fg(DIM)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_loading(f: &mut Frame, app: &App, area: Rect) {
    let s = SPINNER[(app.tick as usize) % SPINNER.len()];
    let msg = app.loading.clone().unwrap_or_default();
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(format!("{s} "), Style::new().fg(ACCENT)),
            Span::styled("Reading local AI usage logs", Style::new().fg(FG).bold()),
        ]),
        Line::from(Span::styled(msg, Style::new().fg(MUTED))),
    ];
    let y = area.y + area.height / 3;
    let r = Rect::new(area.x, y, area.width, 4.min(area.height.saturating_sub(y - area.y)));
    f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), r);
}

fn metric_value(t: &Totals, m: Metric) -> f64 {
    match m {
        Metric::Cost => t.cost(),
        Metric::Tokens => t.tokens() as f64,
    }
}

fn draw_body(f: &mut Frame, app: &mut App, snap: &Snapshot, area: Rect) {
    let area = Rect {
        x: area.x + 2,
        width: area.width.saturating_sub(4),
        ..area
    };
    let n_prov = snap.providers.len().max(1) as u16;
    let compact = area.height < 34;
    let top_h = (5 + n_prov * 2).clamp(11, 15).min(area.height / 2);
    let gap = if compact { 0 } else { 1 };
    let by_type_h = if area.height < 28 { 0 } else { 3 };
    let [top, _, totals, _, by_type, _, table] = Layout::vertical([
        Constraint::Length(top_h),
        Constraint::Length(gap),
        Constraint::Length(3),
        Constraint::Length(gap),
        Constraint::Length(by_type_h),
        Constraint::Length(if by_type_h > 0 { gap } else { 0 }),
        Constraint::Min(4),
    ])
    .areas(area);

    let [summary, _, chart] = Layout::horizontal([
        Constraint::Length((area.width * 32 / 100).max(36)),
        Constraint::Length(2),
        Constraint::Min(20),
    ])
    .areas(top);

    draw_summary(f, app, snap, summary);
    draw_chart(f.buffer_mut(), chart, snap, app.metric);
    draw_totals(f, snap, totals);
    if by_type.height > 0 {
        draw_by_type(f, snap, app.metric, by_type);
    }
    draw_table(f, app, snap, table);
}

// ───────────────────────────── summary ──────────────────────────────

const BIG: &[(char, [&str; 3])] = &[
    ('0', ["█▀█", "█ █", "▀▀▀"]),
    ('1', ["▀█ ", " █ ", "▀▀▀"]),
    ('2', ["▀▀█", "█▀▀", "▀▀▀"]),
    ('3', ["▀▀█", " ▀█", "▀▀▀"]),
    ('4', ["█ █", "▀▀█", "  ▀"]),
    ('5', ["█▀▀", "▀▀█", "▀▀▀"]),
    ('6', ["█▀▀", "█▀█", "▀▀▀"]),
    ('7', ["▀▀█", "  █", "  ▀"]),
    ('8', ["█▀█", "█▀█", "▀▀▀"]),
    ('9', ["█▀█", "▀▀█", "▀▀▀"]),
    ('$', ["▄█▀", "▀█▄", "▀▀ "]),
    ('.', [" ", " ", "▀"]),
    (',', [" ", " ", "▄"]),
    ('<', [" ▄▀", "▀▄ ", "  ▀"]),
    ('K', ["█ █", "██ ", "▀ ▀"]),
    ('M', ["█▄█", "█ █", "▀ ▀"]),
    ('B', ["█▀▄", "█▀▄", "▀▀ "]),
    ('T', ["▀█▀", " █ ", " ▀ "]),
];

fn big_text(s: &str) -> Option<[String; 3]> {
    let mut rows = [String::new(), String::new(), String::new()];
    for (i, ch) in s.chars().enumerate() {
        let glyph = BIG.iter().find(|(c, _)| *c == ch)?.1;
        for r in 0..3 {
            if i > 0 {
                rows[r].push(' ');
            }
            rows[r].push_str(glyph[r]);
        }
    }
    Some(rows)
}

fn draw_summary(f: &mut Frame, app: &App, snap: &Snapshot, area: Rect) {
    let total = &snap.total;
    let headline = match app.metric {
        Metric::Cost => fmt::money(total.cost()),
        Metric::Tokens => fmt::tokens(total.tokens()),
    };
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(""));
    match big_text(&headline).filter(|r| r[0].chars().count() <= area.width as usize) {
        Some(rows) => {
            for r in rows {
                lines.push(Line::from(Span::styled(r, Style::new().fg(FG).bold())));
            }
        }
        None => lines.push(Line::from(Span::styled(
            headline,
            Style::new().fg(FG).bold(),
        ))),
    }
    let sub = match app.metric {
        Metric::Cost => "API estimate".to_string(),
        Metric::Tokens => format!("{} est.", fmt::money(total.cost())),
    };
    lines.push(Line::from(vec![
        Span::styled(
            format!("{} session{} · ", snap.sessions, if snap.sessions == 1 { "" } else { "s" }),
            Style::new().fg(DIM),
        ),
        Span::styled(sub, Style::new().fg(MUTED)),
    ]));
    lines.push(Line::from(""));

    let total_metric = metric_value(total, app.metric).max(f64::MIN_POSITIVE);
    let w = area.width as usize;
    for p in &snap.providers {
        let val = metric_value(&p.totals, app.metric);
        let right = match app.metric {
            Metric::Cost => fmt::money(val),
            Metric::Tokens => fmt::tokens(p.totals.tokens()),
        };
        let name = p.provider.name();
        let mut sess = format!(" {} session{}", p.sessions, if p.sessions == 1 { "" } else { "s" });
        if 5 + name.chars().count() + sess.chars().count() + right.chars().count() > w {
            sess = format!(" {}", p.sessions);
        }
        let used = 4 + name.chars().count() + sess.chars().count() + right.chars().count();
        let pad = w.saturating_sub(used).max(1);
        lines.push(Line::from(vec![
            Span::styled("● ", Style::new().fg(p.provider.color())),
            Span::styled(format!("{} ", p.provider.icon()), Style::new().fg(p.provider.color())),
            Span::styled(name, Style::new().fg(FG).bold()),
            Span::styled(sess, Style::new().fg(DIM)),
            Span::raw(" ".repeat(pad)),
            Span::styled(right, Style::new().fg(MUTED).bold()),
        ]));
        let second = match app.metric {
            Metric::Cost => format!(
                "{} of cost · {} tokens",
                fmt::pct(val / total_metric),
                fmt::tokens(p.totals.tokens())
            ),
            Metric::Tokens => format!(
                "{} of tokens · {}",
                fmt::pct(val / total_metric),
                fmt::money(p.totals.cost())
            ),
        };
        lines.push(Line::from(Span::styled(
            format!("    {second}"),
            Style::new().fg(DIM),
        )));
    }
    if snap.providers.is_empty() {
        lines.push(Line::from(Span::styled(
            "No usage in this period",
            Style::new().fg(DIM),
        )));
    }
    f.render_widget(Paragraph::new(lines), area);
}

// ────────────────────────────── chart ───────────────────────────────

const EIGHTHS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

fn dim(c: Color, k: f32) -> Color {
    match c {
        Color::Rgb(r, g, b) => Color::Rgb(
            (r as f32 * k) as u8,
            (g as f32 * k) as u8,
            (b as f32 * k) as u8,
        ),
        other => other,
    }
}

fn x_label(snap: &Snapshot, i: usize) -> String {
    let Some(b) = snap.buckets.get(i) else {
        return String::new();
    };
    match snap.period {
        Period::Day => b.start.format("%-I %p").to_string(),
        Period::Week => b.start.format("%a %-I%P").to_string(),
        Period::Month | Period::Quarter => b.start.format("%b %-d").to_string(),
    }
}

/// Resample per-bucket stacked series to `pw` screen columns: linear
/// interpolation when zooming in, averaging when there are more buckets than
/// columns.
fn columns(series: &[Vec<f64>], n: usize, pw: usize) -> Vec<Vec<f64>> {
    (0..pw)
        .map(|col| {
            if n == 0 {
                return vec![0.0; series.len()];
            }
            if n >= pw {
                let lo = col * n / pw;
                let hi = (((col + 1) * n) / pw).max(lo + 1).min(n);
                return series
                    .iter()
                    .map(|s| s[lo..hi].iter().sum::<f64>() / (hi - lo) as f64)
                    .collect();
            }
            let t = if pw > 1 {
                col as f64 * (n - 1) as f64 / (pw - 1) as f64
            } else {
                0.0
            };
            let i0 = t.floor() as usize;
            let i1 = (i0 + 1).min(n - 1);
            let fr = t - i0 as f64;
            series
                .iter()
                .map(|s| s[i0] * (1.0 - fr) + s[i1] * fr)
                .collect()
        })
        .collect()
}

fn draw_chart(buf: &mut Buffer, area: Rect, snap: &Snapshot, metric: Metric) {
    if area.height < 5 || area.width < 20 {
        return;
    }
    let n = snap.buckets.len();
    let what = match metric {
        Metric::Cost => "cost",
        Metric::Tokens => "tokens",
    };
    let fmt_v = |v: f64| match metric {
        Metric::Cost => fmt::money_short(v),
        Metric::Tokens => {
            if v == 0.0 {
                "0".into()
            } else {
                fmt::tokens(v as u64)
            }
        }
    };

    // Stack order: biggest provider at the bottom.
    let order: Vec<Provider> = snap.providers.iter().map(|p| p.provider).collect();
    let series: Vec<Vec<f64>> = order
        .iter()
        .map(|prov| {
            snap.buckets
                .iter()
                .map(|b| {
                    b.by_provider
                        .iter()
                        .find(|(p, _)| p == prov)
                        .map(|(_, t)| metric_value(t, metric))
                        .unwrap_or(0.0)
                })
                .collect()
        })
        .collect();

    // Title with the peak bucket.
    let (peak_i, peak_v) = snap
        .buckets
        .iter()
        .enumerate()
        .map(|(i, b)| (i, metric_value(&b.total, metric)))
        .fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    let mut title = vec![Span::styled(
        format!("{} {}", snap.period.bucket_name(), what),
        Style::new().fg(FG).bold(),
    )];
    if peak_v > 0.0 {
        title.push(Span::styled(
            format!(
                "   peak {} · {}",
                match metric {
                    Metric::Cost => fmt::money(peak_v),
                    Metric::Tokens => fmt::tokens(peak_v as u64),
                },
                x_label(snap, peak_i)
            ),
            Style::new().fg(DIM),
        ));
    }
    buf.set_line(area.x, area.y, &Line::from(title), area.width);

    let plot_h = area.height.saturating_sub(3) as usize;
    let plot_top = area.y + 2;
    let plot_bottom = plot_top + plot_h as u16 - 1;

    // Axis scaled to the tallest bucket (interpolated/averaged columns never
    // exceed it).
    let max_v = snap
        .buckets
        .iter()
        .map(|b| metric_value(&b.total, metric))
        .fold(0.0, f64::max);
    let ticks = if plot_h >= 6 { 3 } else { 2 };
    let (top, step) = fmt::nice_axis(max_v, ticks);
    let labels: Vec<(usize, String)> = (0..=ticks)
        .map(|k| {
            let v = step * k as f64;
            let row = ((v / top) * (plot_h as f64 - 1.0)).round() as usize;
            (row, fmt_v(v))
        })
        .collect();
    let label_w = labels.iter().map(|(_, s)| s.len()).max().unwrap_or(1) as u16 + 1;
    let px = area.x + label_w + 1;
    let pw = (area.x + area.width).saturating_sub(px) as usize;
    let cols = columns(&series, n, pw);

    for (row, label) in &labels {
        let y = plot_bottom - (*row as u16).min(plot_h as u16 - 1);
        let lx = area.x + label_w - label.len() as u16;
        buf.set_string(lx, y, label, Style::new().fg(DIM));
        for x in 0..pw as u16 {
            buf[(px + x, y)].set_symbol("─").set_fg(GRID);
        }
    }

    // Area fill.
    let units = (plot_h * 8) as f64;
    for (ci, col) in cols.iter().enumerate() {
        let x = px + ci as u16;
        let mut bounds = Vec::with_capacity(col.len());
        let mut acc = 0.0;
        for v in col {
            acc += v;
            bounds.push(((acc / top) * units).round() as usize);
        }
        let total_e = *bounds.last().unwrap_or(&0);
        if total_e == 0 {
            continue;
        }
        let owner = |e: usize| -> Color {
            let i = bounds.iter().position(|b| *b > e).unwrap_or(bounds.len() - 1);
            order.get(i).map(|p| p.color()).unwrap_or(ACCENT)
        };
        let top_row = (total_e - 1) / 8;
        for r in 0..plot_h {
            let lo = r * 8;
            if total_e <= lo {
                break;
            }
            let y = plot_bottom - r as u16;
            let filled = (total_e - lo).min(8);
            let color = if r == top_row {
                owner(total_e - 1)
            } else {
                dim(owner(lo + 4), 0.42)
            };
            buf[(x, y)].set_symbol(EIGHTHS[filled]).set_fg(color);
        }
    }

    // X labels: first, middle, last.
    let ly = plot_bottom + 1;
    if n > 0 && ly < area.y + area.height {
        let first = x_label(snap, 0);
        let mid = x_label(snap, n / 2);
        let last = x_label(snap, n - 1);
        buf.set_string(px, ly, &first, Style::new().fg(DIM));
        let mx = px + (pw as u16 / 2).saturating_sub(mid.len() as u16 / 2);
        if mx > px + first.len() as u16 + 1 {
            buf.set_string(mx, ly, &mid, Style::new().fg(DIM));
        }
        let lx = (px + pw as u16).saturating_sub(last.len() as u16);
        if lx > mx + mid.len() as u16 {
            buf.set_string(lx, ly, &last, Style::new().fg(DIM));
        }
    }
}

// ────────────────────────────── totals ──────────────────────────────

fn draw_totals(f: &mut Frame, snap: &Snapshot, area: Rect) {
    let t = &snap.total;
    let items: Vec<(&str, String, Color)> = vec![
        ("Processed tokens", fmt::tokens(t.tokens()), MUTED),
        (
            "Cached input",
            format!("{} ({:.0}%)", fmt::tokens(t.cache_read), t.cache_hit_rate() * 100.0),
            MUTED,
        ),
        ("Uncached input", fmt::tokens(t.input + t.cache_write), MUTED),
        ("Output", fmt::tokens(t.output), MUTED),
        ("Cost w/o caching", fmt::money(t.no_cache), MUTED),
        ("Cache savings", fmt::money(t.savings()), GOOD),
    ];
    let mut items = items;
    while items.len() > 3 && area.width as usize / items.len() < 18 {
        // Drop the least important columns first on narrow terminals.
        let drop = if items.len() == 6 { 4 } else { 2 };
        items.remove(drop);
    }
    let mut lines = vec![Line::from(Span::styled("Totals", Style::new().fg(FG).bold()))];
    let n = items.len();
    let cw = area.width as usize / n;
    let mut l1 = Vec::new();
    let mut l2 = Vec::new();
    for (label, value, color) in items {
        let label: String = label.chars().take(cw.saturating_sub(1)).collect();
        l1.push(Span::styled(format!("{label:<cw$}"), Style::new().fg(MUTED)));
        l2.push(Span::styled(
            format!("{value:<cw$}"),
            Style::new().fg(color).add_modifier(Modifier::BOLD),
        ));
    }
    lines.push(Line::from(l1));
    lines.push(Line::from(l2));
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_by_type(f: &mut Frame, snap: &Snapshot, metric: Metric, area: Rect) {
    let t = &snap.total;
    let parts: Vec<(&str, f64, Color)> = match metric {
        Metric::Cost => vec![
            ("Input", t.cost_input, C_INPUT),
            ("Cache read", t.cost_cache_read, C_CACHE_READ),
            ("Cache write", t.cost_cache_write, C_CACHE_WRITE),
            ("Output", t.cost_output, C_OUTPUT),
        ],
        Metric::Tokens => vec![
            ("Input", t.input as f64, C_INPUT),
            ("Cache read", t.cache_read as f64, C_CACHE_READ),
            ("Cache write", t.cache_write as f64, C_CACHE_WRITE),
            ("Output", t.output as f64, C_OUTPUT),
        ],
    };
    let title = match metric {
        Metric::Cost => "Cost by type",
        Metric::Tokens => "Tokens by type",
    };
    let sum: f64 = parts.iter().map(|p| p.1).sum();
    let bar_w = (area.width as usize * 2 / 3).max(10);
    let mut bar = Vec::new();
    let mut used = 0usize;
    let mut acc = 0.0;
    for (_, v, c) in &parts {
        if sum <= 0.0 {
            break;
        }
        acc += v;
        let end = ((acc / sum) * bar_w as f64).round() as usize;
        let w = end.saturating_sub(used);
        used = end;
        if w > 0 {
            bar.push(Span::styled("▆".repeat(w), Style::new().fg(*c)));
        }
    }
    if used < bar_w {
        bar.push(Span::styled("▆".repeat(bar_w - used), Style::new().fg(GRID)));
    }
    let mut legend = Vec::new();
    for (label, v, c) in &parts {
        if *v == 0.0 && *label == "Cache write" {
            continue;
        }
        legend.push(Span::styled("■ ", Style::new().fg(*c)));
        legend.push(Span::styled(format!("{label} "), Style::new().fg(DIM)));
        let s = match metric {
            Metric::Cost => fmt::money(*v),
            Metric::Tokens => fmt::tokens(*v as u64),
        };
        legend.push(Span::styled(format!("{s}   "), Style::new().fg(MUTED).bold()));
    }
    if t.unpriced_tokens > 0 && metric == Metric::Cost {
        legend.push(Span::styled(
            format!("⚠ {} tokens from unpriced models", fmt::tokens(t.unpriced_tokens)),
            Style::new().fg(Color::Rgb(220, 170, 80)),
        ));
    }
    let lines = vec![
        Line::from(Span::styled(title, Style::new().fg(FG).bold())),
        Line::from(bar),
        Line::from(legend),
    ];
    f.render_widget(Paragraph::new(lines), area);
}

// ────────────────────────────── table ───────────────────────────────

fn share_bar(share: f64, width: usize, color: Color) -> Vec<Span<'static>> {
    let eighths = (share.clamp(0.0, 1.0) * (width * 8) as f64).round() as usize;
    let full = eighths / 8;
    let rem = eighths % 8;
    const PART: [&str; 8] = ["", "▏", "▎", "▍", "▌", "▋", "▊", "▉"];
    let mut s = "█".repeat(full);
    s.push_str(PART[rem]);
    let used = full + usize::from(rem > 0);
    vec![
        Span::styled(s, Style::new().fg(color)),
        Span::styled("·".repeat(width.saturating_sub(used)), Style::new().fg(GRID)),
    ]
}

fn draw_table(f: &mut Frame, app: &mut App, snap: &Snapshot, area: Rect) {
    let [head, body] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    let right = Line::from(vec![
        tab("Model", app.breakdown == Breakdown::Model),
        Span::raw(" "),
        tab(
            match snap.period {
                Period::Day => "Hour",
                Period::Week => "Time",
                _ => "Day",
            },
            app.breakdown == Breakdown::Time,
        ),
    ]);
    let rw = right.width() as u16;
    let [hl, hr] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(rw)]).areas(head);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("Breakdown", Style::new().fg(FG).bold()),
            Span::styled(
                if hl.width > 100 {
                    "   API cost uses cached-token rates; “No cache” bills every input token at full price"
                } else {
                    ""
                },
                Style::new().fg(DIM),
            ),
        ])),
        hl,
    );
    f.render_widget(Paragraph::new(right), hr);

    let total_metric = metric_value(&snap.total, app.metric).max(f64::MIN_POSITIVE);
    let num = |s: String| Cell::from(Line::from(s).alignment(Alignment::Right));
    let wide = if body.width >= 132 {
        Density::Wide
    } else if body.width >= 104 {
        Density::Medium
    } else {
        Density::Narrow
    };
    let header_cells: Vec<&str> = match wide {
        Density::Wide => vec![
            "Input", "Cached", "Output", "Tokens", "Hit %", "API cost", "No cache", "Saved", "Share",
        ],
        Density::Medium => vec!["Input", "Cached", "Output", "API cost", "No cache", "Share"],
        Density::Narrow => vec!["Tokens", "API cost", "No cache", "Share"],
    };
    let bar_w = if wide == Density::Narrow { 5usize } else { 10usize };

    let (first_cols, rows): (Vec<&str>, Vec<Row>) = match app.breakdown {
        Breakdown::Model => {
            let rows = snap
                .models
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let t = &m.totals;
                    let share = metric_value(t, app.metric) / total_metric;
                    let priced = t.unpriced_tokens < t.tokens() || t.tokens() == 0;
                    let money = |v: f64| if priced { fmt::money(v) } else { "—".into() };
                    let mut cells = vec![
                        Cell::from(Line::from(format!("{}", i + 1)).alignment(Alignment::Right))
                            .fg(DIM),
                        Cell::from(Line::from(vec![
                            Span::styled(
                                format!("{} ", m.provider.icon()),
                                Style::new().fg(m.provider.color()),
                            ),
                            Span::styled(m.model.to_string(), Style::new().fg(FG).bold()),
                        ])),
                        num(format!("{}", t.calls)).fg(MUTED),
                    ];
                    cells.extend(stat_cells(t, wide, &money, &num));
                    let mut bar = share_bar(share, bar_w, m.provider.color());
                    bar.push(Span::styled(
                        format!(" {:>6}", fmt::pct(share)),
                        Style::new().fg(MUTED),
                    ));
                    cells.push(Cell::from(Line::from(bar)));
                    Row::new(cells)
                })
                .collect();
            (vec!["#", "Model", "Calls"], rows)
        }
        Breakdown::Time => {
            let rows = snap
                .buckets
                .iter()
                .rev()
                .enumerate()
                .map(|(i, b)| {
                    let t = &b.total;
                    let share = metric_value(t, app.metric) / total_metric;
                    let label = match snap.period {
                        Period::Day => b.start.format("%a %-I:00 %p").to_string(),
                        Period::Week => b.start.format("%a %b %-d, %-I %p").to_string(),
                        _ => b.start.format("%a %b %-d").to_string(),
                    };
                    let money = |v: f64| fmt::money(v);
                    let color = b
                        .by_provider
                        .iter()
                        .max_by(|a, b| metric_value(&a.1, app.metric).total_cmp(&metric_value(&b.1, app.metric)))
                        .map(|(p, _)| p.color())
                        .unwrap_or(ACCENT);
                    let fg = if t.calls == 0 { DIM } else { FG };
                    let mut cells = vec![
                        Cell::from(Line::from(format!("{}", i + 1)).alignment(Alignment::Right))
                            .fg(DIM),
                        Cell::from(Span::styled(label, Style::new().fg(fg))),
                        num(format!("{}", t.calls)).fg(MUTED),
                    ];
                    cells.extend(stat_cells(t, wide, &money, &num));
                    let mut bar = share_bar(share, bar_w, color);
                    bar.push(Span::styled(
                        format!(" {:>6}", fmt::pct(share)),
                        Style::new().fg(MUTED),
                    ));
                    cells.push(Cell::from(Line::from(bar)));
                    Row::new(cells)
                })
                .collect();
            (vec!["#", "Time", "Calls"], rows)
        }
    };

    let mut header: Vec<Cell> = first_cols
        .iter()
        .enumerate()
        .map(|(i, h)| {
            if i == 0 || i == 2 {
                Cell::from(Line::from(*h).alignment(Alignment::Right))
            } else {
                Cell::from(*h)
            }
        })
        .collect();
    for h in &header_cells {
        if *h == "Share" {
            header.push(Cell::from(*h));
        } else {
            header.push(Cell::from(Line::from(*h).alignment(Alignment::Right)));
        }
    }
    let mut widths = vec![
        Constraint::Length(3),
        Constraint::Min(18),
        Constraint::Length(6),
    ];
    for h in &header_cells {
        widths.push(match *h {
            "Share" => Constraint::Length(bar_w as u16 + 7),
            "Hit %" => Constraint::Length(6),
            "API cost" | "No cache" | "Saved" => Constraint::Length(11),
            _ => Constraint::Length(8),
        });
    }

    let empty = rows.is_empty();
    let table = Table::new(rows, widths)
        .header(
            Row::new(header)
                .style(Style::new().fg(MUTED))
                .bottom_margin(0),
        )
        .column_spacing(2)
        .row_highlight_style(Style::new().bg(PANEL))
        .highlight_symbol("▌")
        .block(
            Block::new()
                .borders(ratatui::widgets::Borders::TOP)
                .border_style(Style::new().fg(GRID)),
        );
    f.render_stateful_widget(table, body, &mut app.table);
    if empty {
        let r = Rect::new(body.x, body.y + 3, body.width, 1);
        f.render_widget(
            Paragraph::new("No usage recorded in this period")
                .fg(DIM)
                .alignment(Alignment::Center),
            r,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Density {
    Narrow,
    Medium,
    Wide,
}

fn stat_cells<'a>(
    t: &Totals,
    density: Density,
    money: &dyn Fn(f64) -> String,
    num: &dyn Fn(String) -> Cell<'a>,
) -> Vec<Cell<'a>> {
    let mut v = Vec::new();
    if density != Density::Narrow {
        v.push(num(fmt::tokens(t.input + t.cache_write)).fg(MUTED));
        v.push(num(fmt::tokens(t.cache_read)).fg(MUTED));
        v.push(num(fmt::tokens(t.output)).fg(MUTED));
    }
    if density != Density::Medium {
        v.push(num(fmt::tokens(t.tokens())).fg(MUTED));
    }
    if density == Density::Wide {
        v.push(num(format!("{:.0}%", t.cache_hit_rate() * 100.0)).fg(DIM));
    }
    v.push(num(money(t.cost())).fg(FG).bold());
    v.push(num(money(t.no_cache)).fg(DIM));
    if density == Density::Wide {
        v.push(num(money(t.savings())).fg(GOOD));
    }
    v
}

// ───────────────────────────── popups ───────────────────────────────

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width.saturating_sub(2));
    let h = h.min(area.height.saturating_sub(2));
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

fn draw_detail(f: &mut Frame, app: &App, snap: &Snapshot, area: Rect) {
    let Some(m) = app.table.selected().and_then(|i| snap.models.get(i)) else {
        return;
    };
    let t = &m.totals;
    let price = app.prices.as_ref().and_then(|p| p.lookup(&m.model));
    let per_m = |v: f64| format!("${:.3}", v * 1e6);
    let kv = |k: &str, v: String, c: Color| {
        Line::from(vec![
            Span::styled(format!("  {k:<22}"), Style::new().fg(MUTED)),
            Span::styled(v, Style::new().fg(c).bold()),
        ])
    };
    let mut lines = vec![
        Line::from(vec![
            Span::styled(format!(" {} ", m.provider.icon()), Style::new().fg(m.provider.color())),
            Span::styled(m.model.to_string(), Style::new().fg(FG).bold()),
            Span::styled(format!("  · {}", m.provider.name()), Style::new().fg(DIM)),
        ]),
        Line::from(""),
        Line::from(Span::styled(" Usage", Style::new().fg(FG).bold())),
        kv("Sessions / calls", format!("{} / {}", m.sessions, t.calls), FG),
        kv("Uncached input", fmt::tokens(t.input), FG),
        kv("Cache read", fmt::tokens(t.cache_read), FG),
        kv("Cache write", fmt::tokens(t.cache_write), FG),
        kv(
            "Output (reasoning)",
            format!("{} ({})", fmt::tokens(t.output), fmt::tokens(t.reasoning)),
            FG,
        ),
        kv("Cache hit rate", format!("{:.1}%", t.cache_hit_rate() * 100.0), FG),
        kv(
            "Avg tokens / call",
            fmt::tokens(t.tokens() / t.calls.max(1)),
            FG,
        ),
        Line::from(""),
        Line::from(Span::styled(" API price (per 1M tokens)", Style::new().fg(FG).bold())),
    ];
    match &price {
        Some(p) => {
            lines.push(kv("Matched price entry", p.key.clone(), ACCENT));
            lines.push(kv(
                "Input / cached",
                format!("{} / {}", per_m(p.base.input), per_m(p.base.cache_read)),
                FG,
            ));
            lines.push(kv(
                "Cache write / output",
                format!("{} / {}", per_m(p.base.cache_write), per_m(p.base.output)),
                FG,
            ));
            if let Some((th, r)) = p.tier {
                lines.push(kv(
                    &format!("Above {}K prompt", th / 1000),
                    format!("{} in / {} out", per_m(r.input), per_m(r.output)),
                    FG,
                ));
            }
        }
        None => lines.push(kv("No price found", "cost not estimated".into(), Color::Rgb(220, 170, 80))),
    }
    lines.extend([
        Line::from(""),
        Line::from(Span::styled(" Cost estimate", Style::new().fg(FG).bold())),
        kv("Input", fmt::money(t.cost_input), FG),
        kv("Cache read", fmt::money(t.cost_cache_read), FG),
        kv("Cache write", fmt::money(t.cost_cache_write), FG),
        kv("Output", fmt::money(t.cost_output), FG),
        kv("API cost (with cache)", fmt::money(t.cost()), FG),
        kv("Without caching", fmt::money(t.no_cache), MUTED),
        kv("Saved by caching", fmt::money(t.savings()), GOOD),
    ]);
    let h = lines.len() as u16 + 2;
    let r = centered(area, 64, h);
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(Style::new().fg(GRID))
                .title(Span::styled(" Model details ", Style::new().fg(MUTED)))
                .title_bottom(Span::styled(" esc to close ", Style::new().fg(DIM))),
        ),
        r,
    );
}

fn draw_help(f: &mut Frame, area: Rect) {
    let rows = [
        ("1 2 3 4", "Past 24h / 7 / 30 / 90 days"),
        ("← → / h l / tab", "Previous / next period"),
        ("c / t / m", "Show cost / tokens / toggle"),
        ("p", "Cycle provider filter"),
        ("b", "Breakdown by model or time"),
        ("↑ ↓ / j k / PgUp PgDn", "Move selection"),
        ("enter", "Model price & cost details"),
        ("r / F5", "Rescan logs"),
        ("q / esc", "Quit"),
    ];
    let mut lines: Vec<Line> = rows
        .iter()
        .map(|(k, v)| {
            Line::from(vec![
                Span::styled(format!("  {k:<24}"), Style::new().fg(FG).bold()),
                Span::styled(*v, Style::new().fg(MUTED)),
            ])
        })
        .collect();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Costs are estimates at public API list prices, using each model's cached-input rate for cache hits.",
        Style::new().fg(DIM),
    )));
    let r = centered(area, 72, lines.len() as u16 + 2);
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: false }).block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(Style::new().fg(GRID))
                .title(Span::styled(" Keys ", Style::new().fg(MUTED))),
        ),
        r,
    );
}
