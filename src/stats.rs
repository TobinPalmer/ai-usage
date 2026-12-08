//! Aggregation of records into the numbers shown on screen.

use crate::usage::{Provider, Record};
use chrono::{DateTime, Duration, DurationRound, Local, TimeZone};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
    Month,
    Quarter,
}

impl Period {
    pub const ALL: [Period; 4] = [Period::Day, Period::Week, Period::Month, Period::Quarter];

    pub fn label(self) -> &'static str {
        match self {
            Period::Day => "Past 24h",
            Period::Week => "7 days",
            Period::Month => "30 days",
            Period::Quarter => "90 days",
        }
    }

    pub fn span(self) -> Duration {
        match self {
            Period::Day => Duration::hours(24),
            Period::Week => Duration::days(7),
            Period::Month => Duration::days(30),
            Period::Quarter => Duration::days(90),
        }
    }

    pub fn bucket(self) -> Duration {
        match self {
            Period::Day => Duration::hours(1),
            Period::Week => Duration::hours(4),
            Period::Month | Period::Quarter => Duration::days(1),
        }
    }

    pub fn bucket_name(self) -> &'static str {
        match self {
            Period::Day => "Hourly",
            Period::Week => "4-hourly",
            Period::Month | Period::Quarter => "Daily",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Totals {
    pub calls: u64,
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    pub reasoning: u64,
    pub cost_input: f64,
    pub cost_cache_read: f64,
    pub cost_cache_write: f64,
    pub cost_output: f64,
    pub no_cache: f64,
    pub unpriced_tokens: u64,
}

impl Totals {
    pub fn add(&mut self, r: &Record) {
        self.calls += 1;
        self.input += r.input;
        self.cache_read += r.cache_read;
        self.cache_write += r.cache_write;
        self.output += r.output;
        self.reasoning += r.reasoning;
        self.cost_input += r.cost.input;
        self.cost_cache_read += r.cost.cache_read;
        self.cost_cache_write += r.cost.cache_write;
        self.cost_output += r.cost.output;
        self.no_cache += r.cost.no_cache;
        if !r.cost.priced {
            self.unpriced_tokens += r.tokens();
        }
    }

    pub fn cost(&self) -> f64 {
        self.cost_input + self.cost_cache_read + self.cost_cache_write + self.cost_output
    }

    pub fn tokens(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    pub fn prompt(&self) -> u64 {
        self.input + self.cache_read + self.cache_write
    }

    /// Money saved by prompt caching versus paying full input price.
    pub fn savings(&self) -> f64 {
        self.no_cache - self.cost()
    }

    pub fn cache_hit_rate(&self) -> f64 {
        let p = self.prompt();
        if p == 0 {
            0.0
        } else {
            self.cache_read as f64 / p as f64
        }
    }
}

pub struct ProviderRow {
    pub provider: Provider,
    pub totals: Totals,
    pub sessions: usize,
}

pub struct ModelRow {
    pub provider: Provider,
    pub model: Arc<str>,
    pub totals: Totals,
    pub sessions: usize,
}

pub struct Bucket {
    pub start: DateTime<Local>,
    pub total: Totals,
    pub by_provider: Vec<(Provider, Totals)>,
}

pub struct Snapshot {
    pub period: Period,
    pub total: Totals,
    pub sessions: usize,
    pub providers: Vec<ProviderRow>,
    pub models: Vec<ModelRow>,
    pub buckets: Vec<Bucket>,
    /// Providers present anywhere in the data (for the filter cycle).
    pub available: Vec<Provider>,
}

pub fn compute(
    records: &[Record],
    period: Period,
    filter: Option<Provider>,
    now: DateTime<Local>,
) -> Snapshot {
    let bucket = period.bucket();
    // Align bucket edges to local hour/day boundaries; the last bucket
    // contains "now".
    let last_start = align(now, period);
    let n_buckets = (period.span().num_seconds() / bucket.num_seconds()) as i32;
    let first_start = last_start - bucket * (n_buckets - 1);
    let start = match period {
        Period::Day => now - period.span(),
        _ => first_start,
    };
    let start_ms = start.timestamp_millis().min(first_start.timestamp_millis());
    let end = now;

    let mut available: Vec<Provider> = records.iter().map(|r| r.provider).collect::<HashSet<_>>().into_iter().collect();
    available.sort();

    let mut total = Totals::default();
    let mut sessions: HashSet<(Provider, &str)> = HashSet::new();
    let mut prov: HashMap<Provider, (Totals, HashSet<&str>)> = HashMap::new();
    let mut models: HashMap<(Provider, Arc<str>), (Totals, HashSet<&str>)> = HashMap::new();
    let mut buckets: Vec<Bucket> = (0..n_buckets)
        .map(|i| Bucket {
            start: first_start + bucket * i,
            total: Totals::default(),
            by_provider: Vec::new(),
        })
        .collect();
    let bucket_ms = bucket.num_milliseconds();
    let first_ms = first_start.timestamp_millis();

    let lo = records.partition_point(|r| r.ts < start_ms);
    for r in &records[lo..] {
        if r.ts > end.timestamp_millis() + 60_000 {
            continue;
        }
        if filter.is_some_and(|f| f != r.provider) {
            continue;
        }
        total.add(r);
        sessions.insert((r.provider, &r.session));
        let p = prov.entry(r.provider).or_default();
        p.0.add(r);
        p.1.insert(&r.session);
        let m = models.entry((r.provider, r.model.clone())).or_default();
        m.0.add(r);
        m.1.insert(&r.session);

        let idx = (r.ts - first_ms).div_euclid(bucket_ms);
        if (0..n_buckets as i64).contains(&idx) {
            let b = &mut buckets[idx as usize];
            b.total.add(r);
            match b.by_provider.iter_mut().find(|(p, _)| *p == r.provider) {
                Some((_, t)) => t.add(r),
                None => {
                    let mut t = Totals::default();
                    t.add(r);
                    b.by_provider.push((r.provider, t));
                }
            }
        }
    }

    let mut providers: Vec<ProviderRow> = prov
        .into_iter()
        .map(|(provider, (totals, s))| ProviderRow {
            provider,
            totals,
            sessions: s.len(),
        })
        .collect();
    providers.sort_by(|a, b| {
        b.totals
            .cost()
            .total_cmp(&a.totals.cost())
            .then(b.totals.tokens().cmp(&a.totals.tokens()))
    });
    let mut models: Vec<ModelRow> = models
        .into_iter()
        .map(|((provider, model), (totals, s))| ModelRow {
            provider,
            model,
            totals,
            sessions: s.len(),
        })
        .collect();
    models.sort_by(|a, b| {
        b.totals
            .cost()
            .total_cmp(&a.totals.cost())
            .then(b.totals.tokens().cmp(&a.totals.tokens()))
    });

    Snapshot {
        period,
        total,
        sessions: sessions.len(),
        providers,
        models,
        buckets,
        available,
    }
}

fn align(now: DateTime<Local>, period: Period) -> DateTime<Local> {
    match period {
        Period::Day => now.duration_trunc(Duration::hours(1)).unwrap_or(now),
        Period::Week => {
            let midnight = local_midnight(now);
            let hours = (now - midnight).num_hours() / 4 * 4;
            midnight + Duration::hours(hours)
        }
        Period::Month | Period::Quarter => local_midnight(now),
    }
}

fn local_midnight(now: DateTime<Local>) -> DateTime<Local> {
    let naive = now.date_naive().and_hms_opt(0, 0, 0).unwrap();
    Local
        .from_local_datetime(&naive)
        .earliest()
        .unwrap_or(now)
}
