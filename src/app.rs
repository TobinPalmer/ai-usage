use crate::pricing::PriceTable;
use crate::sources::{self, LoadReport};
use crate::stats::{self, Period, Snapshot};
use crate::usage::{Provider, Record};
use chrono::{DateTime, Local};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind};
use ratatui::DefaultTerminal;
use ratatui::widgets::TableState;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    Cost,
    Tokens,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Breakdown {
    Model,
    Time,
}

pub enum Msg {
    Progress(String),
    Loaded(Box<LoadReport>, Arc<PriceTable>, Duration),
}

pub struct App {
    pub records: Arc<Vec<Record>>,
    pub prices: Option<Arc<PriceTable>>,
    pub period: Period,
    pub metric: Metric,
    pub filter: Option<Provider>,
    pub breakdown: Breakdown,
    pub table: TableState,
    pub snapshot: Option<Snapshot>,
    pub loading: Option<String>,
    pub loaded_at: Option<DateTime<Local>>,
    pub load_time: Duration,
    pub sources: Vec<(Provider, usize, usize)>,
    pub errors: Vec<String>,
    pub show_detail: bool,
    pub show_help: bool,
    pub tick: u64,
    offline: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    last_refresh: Instant,
    quit: bool,
}

const AUTO_REFRESH: Duration = Duration::from_secs(120);

impl App {
    pub fn new(period: Period, offline: bool) -> App {
        let (tx, rx) = channel();
        let mut app = App {
            records: Arc::new(Vec::new()),
            prices: None,
            period,
            metric: Metric::Cost,
            filter: None,
            breakdown: Breakdown::Model,
            table: TableState::default().with_selected(Some(0)),
            snapshot: None,
            loading: None,
            loaded_at: None,
            load_time: Duration::ZERO,
            sources: Vec::new(),
            errors: Vec::new(),
            show_detail: false,
            show_help: false,
            tick: 0,
            offline,
            tx,
            rx,
            last_refresh: Instant::now(),
            quit: false,
        };
        app.reload();
        app
    }

    pub fn reload(&mut self) {
        if self.loading.is_some() {
            return;
        }
        self.loading = Some("Starting…".into());
        self.last_refresh = Instant::now();
        let tx = self.tx.clone();
        let offline = self.offline;
        let cached_prices = self.prices.clone();
        std::thread::spawn(move || {
            let (report, prices, elapsed) = load(offline, cached_prices, &|s| {
                let _ = tx.send(Msg::Progress(s.to_string()));
            });
            let _ = tx.send(Msg::Loaded(Box::new(report), prices, elapsed));
        });
    }

    pub fn recompute(&mut self) {
        if self.loaded_at.is_none() {
            return;
        }
        let snap = stats::compute(&self.records, self.period, self.filter, Local::now());
        let len = self.table_len_for(&snap);
        let sel = self.table.selected().unwrap_or(0).min(len.saturating_sub(1));
        self.table.select(Some(sel));
        self.snapshot = Some(snap);
    }

    fn table_len_for(&self, snap: &Snapshot) -> usize {
        match self.breakdown {
            Breakdown::Model => snap.models.len(),
            Breakdown::Time => snap.buckets.len(),
        }
    }

    pub fn run(mut self, terminal: &mut DefaultTerminal) -> anyhow::Result<()> {
        while !self.quit {
            while let Ok(msg) = self.rx.try_recv() {
                match msg {
                    Msg::Progress(s) => self.loading = Some(s),
                    Msg::Loaded(report, prices, elapsed) => {
                        self.records = Arc::new(report.records);
                        self.sources = report.sources;
                        self.errors = report.errors;
                        self.prices = Some(prices);
                        self.loaded_at = Some(Local::now());
                        self.load_time = elapsed;
                        self.loading = None;
                        if self
                            .filter
                            .is_some_and(|f| !self.records.iter().any(|r| r.provider == f))
                        {
                            self.filter = None;
                        }
                        self.recompute();
                    }
                }
            }
            if self.loading.is_none() && self.last_refresh.elapsed() > AUTO_REFRESH {
                self.reload();
            }
            terminal.draw(|f| crate::ui::draw(f, &mut self))?;
            self.tick += 1;
            if event::poll(Duration::from_millis(120))? {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => {
                        self.on_key(k.code, k.modifiers)
                    }
                    Event::Mouse(m) => match m.kind {
                        MouseEventKind::ScrollDown => self.move_sel(1),
                        MouseEventKind::ScrollUp => self.move_sel(-1),
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn move_sel(&mut self, delta: i64) {
        let Some(snap) = &self.snapshot else { return };
        let len = self.table_len_for(snap) as i64;
        if len == 0 {
            return;
        }
        let cur = self.table.selected().unwrap_or(0) as i64;
        self.table.select(Some((cur + delta).clamp(0, len - 1) as usize));
    }

    fn set_period(&mut self, p: Period) {
        self.period = p;
        self.recompute();
    }

    fn on_key(&mut self, code: KeyCode, mods: KeyModifiers) {
        if self.show_help {
            self.show_help = false;
            return;
        }
        if self.show_detail {
            match code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.show_detail = false,
                KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
                KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
                _ => {}
            }
            return;
        }
        let idx = Period::ALL.iter().position(|p| *p == self.period).unwrap_or(0);
        match code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Char('c') if mods.contains(KeyModifiers::CONTROL) => self.quit = true,
            KeyCode::Char('1') => self.set_period(Period::Day),
            KeyCode::Char('2') => self.set_period(Period::Week),
            KeyCode::Char('3') => self.set_period(Period::Month),
            KeyCode::Char('4') => self.set_period(Period::Quarter),
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => {
                self.set_period(Period::ALL[(idx + 1) % 4])
            }
            KeyCode::Left | KeyCode::Char('h') | KeyCode::BackTab => {
                self.set_period(Period::ALL[(idx + 3) % 4])
            }
            KeyCode::Char('c') => self.metric = Metric::Cost,
            KeyCode::Char('t') => self.metric = Metric::Tokens,
            KeyCode::Char('m') => {
                self.metric = match self.metric {
                    Metric::Cost => Metric::Tokens,
                    Metric::Tokens => Metric::Cost,
                }
            }
            KeyCode::Char('p') => {
                let avail = self
                    .snapshot
                    .as_ref()
                    .map(|s| s.available.clone())
                    .unwrap_or_default();
                self.filter = match self.filter {
                    None => avail.first().copied(),
                    Some(cur) => {
                        let i = avail.iter().position(|p| *p == cur);
                        i.and_then(|i| avail.get(i + 1).copied())
                    }
                };
                self.table.select(Some(0));
                self.recompute();
            }
            KeyCode::Char('b') => {
                self.breakdown = match self.breakdown {
                    Breakdown::Model => Breakdown::Time,
                    Breakdown::Time => Breakdown::Model,
                };
                self.table.select(Some(0));
                self.recompute();
            }
            KeyCode::Char('r') | KeyCode::F(5) => self.reload(),
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::PageDown => self.move_sel(10),
            KeyCode::PageUp => self.move_sel(-10),
            KeyCode::Home | KeyCode::Char('g') => self.table.select(Some(0)),
            KeyCode::End | KeyCode::Char('G') => self.move_sel(i64::MAX / 2),
            KeyCode::Enter => {
                if self.breakdown == Breakdown::Model {
                    self.show_detail = true
                }
            }
            KeyCode::Char('?') => self.show_help = true,
            _ => {}
        }
    }
}

/// Scan every source and price the records. Prices are fetched on a separate
/// thread while the logs are scanned.
pub fn load(
    offline: bool,
    cached_prices: Option<Arc<PriceTable>>,
    progress: &dyn Fn(&str),
) -> (LoadReport, Arc<PriceTable>, Duration) {
    let started = Instant::now();
    let price_thread = std::thread::spawn(move || {
        cached_prices.unwrap_or_else(|| Arc::new(PriceTable::load(offline)))
    });
    let mut report = sources::load_all(progress);
    progress("Loading API prices…");
    let prices = price_thread
        .join()
        .unwrap_or_else(|_| Arc::new(PriceTable::load(true)));
    progress("Estimating costs…");
    prices.apply(&mut report.records);
    (report, prices, started.elapsed())
}
