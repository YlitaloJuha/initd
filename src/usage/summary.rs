use super::{
    Provider, Record, Tokens,
    prices::{Cost, Prices, estimate},
};
use jiff::{ToSpan, ZonedDateTime};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Filter {
    pub days: i64,
    pub provider: Option<Provider>,
    pub current: bool,
    pub fast: Option<bool>,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            days: 7,
            provider: None,
            current: false,
            fast: None,
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Metric {
    Cost,
    #[default]
    Tokens,
}

/// Where a record came from: an initd session or one imported transcript.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Origin {
    Session(usize),
    Imported(Provider, u32),
}

#[derive(Default, Clone, Copy)]
pub struct Sum {
    pub tokens: Tokens,
    pub measured: u64,
    pub missing: u64,
    pub cost: Cost,
    pub requests: u64,
}
impl Sum {
    fn add(&mut self, t: Option<Tokens>, c: Cost) {
        if let Some(t) = t {
            self.tokens.add(t);
            self.measured += 1;
        } else {
            self.missing += 1;
        }
        self.cost.add(c);
    }
    pub fn add_sum(&mut self, other: &Self) {
        self.tokens.add(other.tokens);
        self.measured += other.measured;
        self.missing += other.missing;
        self.cost.add(other.cost);
        self.requests += other.requests;
    }
    pub fn hit_rate(self) -> Option<f64> {
        let input = self.tokens.all_input();
        (input > 0).then(|| 100. * self.tokens.read as f64 / input as f64)
    }
    pub fn amount(&self, metric: Metric) -> f64 {
        match metric {
            Metric::Cost => self.cost.total(),
            Metric::Tokens => self.tokens.total() as f64,
        }
    }
    /// True when nothing in this sum could be priced.
    pub fn unpriced(&self) -> bool {
        self.cost.priced == 0 && self.cost.missing > 0
    }
    /// There were records, but none supplied a value for this metric.
    /// Empty intervals and measured zeroes still belong at zero.
    pub fn unknown(&self, metric: Metric) -> bool {
        match metric {
            Metric::Cost => self.unpriced(),
            Metric::Tokens => self.measured == 0 && self.missing > 0,
        }
    }
    /// This sum's part of `whole`, between 0 and 1, when reported.
    pub fn share(&self, whole: &Self, metric: Metric) -> Option<f64> {
        if self.unknown(metric) {
            return None;
        }
        let all = whole.amount(metric);
        Some(if all > 0. {
            self.amount(metric) / all
        } else {
            0.
        })
    }
}

/// The end of the reporting window: the next local hour for the past 24
/// hours, otherwise the next local midnight, so each bar is a whole hour or day.
pub fn period_end(now: &ZonedDateTime, days: i64) -> ZonedDateTime {
    if days == 1 {
        return now + (3600 - i64::from(now.minute()) * 60 - i64::from(now.second())).seconds();
    }
    (now + 1.day()).start_of_day().expect("a date in range")
}

/// Three significant figures with K, M or B, as in 142M, 1.02M or 254K.
pub fn compact(n: f64) -> String {
    if !n.is_finite() || n.abs() < 1. {
        return if n.abs() < 0.5 || !n.is_finite() {
            "0".into()
        } else {
            "1".into()
        };
    }
    let units = [(1e9, "B"), (1e6, "M"), (1e3, "K"), (1., "")];
    let mut index = units.iter().position(|(u, _)| n.abs() >= *u).unwrap_or(3);
    loop {
        let (unit, suffix) = units[index];
        let v = n / unit;
        let digits = (2 - v.abs().log10().floor() as i32).clamp(0, 2) as usize;
        let digits = if suffix.is_empty() { 0 } else { digits };
        let text = format!("{v:.digits$}");
        // 999.95K rounds up to the next unit.
        if index > 0 && text.trim_start_matches('-').starts_with("1000") {
            index -= 1;
            continue;
        }
        let text = if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        };
        return format!("{text}{suffix}");
    }
}

/// US dollars with cents and thousands separators. Amounts under a cent keep
/// four decimals so small charges do not read as free.
pub fn usd(n: f64) -> String {
    let n = if n.is_finite() { n } else { 0. };
    if n > 0. && n < 0.01 {
        return format!("${n:.4}");
    }
    let cents = format!("{:.2}", n.abs());
    let (whole, fraction) = cents.split_once('.').unwrap_or((&cents, "00"));
    let sign = if n < 0. && cents != "0.00" { "-" } else { "" };
    format!("{sign}${}.{fraction}", grouped(whole))
}

/// Digits with thousands separators.
pub fn grouped(digits: &str) -> String {
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(c);
    }
    text
}

/// A share between 0 and 1 as a percentage with at most one decimal.
pub fn percent(share: f64) -> String {
    let text = format!("{:.1}", share * 100.);
    format!("{}%", text.strip_suffix(".0").unwrap_or(&text))
}

/// One part of a stacked bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub label: &'static str,
    pub value: f64,
}

/// Token types, splitting thinking out of output when the provider reported it.
pub fn token_segments(t: Tokens) -> Vec<Segment> {
    let thinking = t.reasoning.min(t.output);
    visible(&[
        ("Input", t.input as f64),
        ("Cache read", t.read as f64),
        ("Cache write", t.write as f64),
        ("Thinking", thinking as f64),
        (
            if thinking > 0 {
                "Other output"
            } else {
                "Output"
            },
            (t.output - thinking) as f64,
        ),
    ])
}
/// Cost by type. Under half a cent of unsplit CLI totals is rounding noise.
pub fn cost_segments(c: Cost) -> Vec<Segment> {
    visible(&[
        ("Input", c.input),
        ("Cache read", c.read),
        ("Cache write", c.write),
        ("Output", c.output),
        ("Other", if c.reported >= 0.005 { c.reported } else { 0. }),
    ])
}
/// Standard and Fast cost, or nothing when no Fast request had a cost.
pub fn speed_segments(c: Cost) -> Vec<Segment> {
    let (standard, fast) = c.by_speed();
    if fast <= 0. {
        return vec![];
    }
    visible(&[("Standard", standard), ("Fast", fast)])
}
fn visible(parts: &[(&'static str, f64)]) -> Vec<Segment> {
    parts
        .iter()
        .filter(|(_, v)| *v > 0.)
        .map(|&(label, value)| Segment { label, value })
        .collect()
}

/// Rounded axis steps of 1, 2, 5 or 10 times a power of ten, aiming at
/// `count` intervals. Returns the axis maximum and its ticks from zero.
pub fn nice_scale(peak: f64, count: usize, min_step: f64) -> (f64, Vec<f64>) {
    if peak <= 0. || !peak.is_finite() {
        return (0., vec![0.]);
    }
    let raw = peak / count as f64;
    let magnitude = 10_f64.powi(raw.log10().floor() as i32);
    let normal = raw / magnitude;
    let unit = if normal > 5. {
        10.
    } else if normal > 2. {
        5.
    } else if normal > 1. {
        2.
    } else {
        1.
    };
    let step = (unit * magnitude).max(min_step);
    let max = (peak / step).ceil() * step;
    let ticks = (0..)
        .map(|i| i as f64 * step)
        .take_while(|v| *v <= max + step * 1e-6)
        .collect();
    (max, ticks)
}

/// Tangents for a monotone cubic through the points, so a smooth curve
/// never overshoots between days, nor dips below zero.
pub fn monotone_tangents(points: &[(f32, f32)]) -> Vec<f32> {
    let n = points.len();
    if n < 2 {
        return vec![0.; n];
    }
    let slopes = points
        .windows(2)
        .map(|w| {
            let dx = w[1].0 - w[0].0;
            if dx == 0. { 0. } else { (w[1].1 - w[0].1) / dx }
        })
        .collect::<Vec<_>>();
    let mut tangents = vec![0.; n];
    tangents[0] = slopes[0];
    tangents[n - 1] = slopes[n - 2];
    for i in 1..n - 1 {
        let (before, after) = (slopes[i - 1], slopes[i]);
        tangents[i] = if before * after <= 0. {
            0.
        } else {
            (before + after) / 2.
        };
    }
    for (i, &slope) in slopes.iter().enumerate() {
        if slope == 0. {
            tangents[i] = 0.;
            tangents[i + 1] = 0.;
            continue;
        }
        let (a, b) = (tangents[i] / slope, tangents[i + 1] / slope);
        let magnitude = a * a + b * b;
        if magnitude > 9. {
            let scale = 3. / magnitude.sqrt();
            tangents[i] = scale * a * slope;
            tangents[i + 1] = scale * b * slope;
        }
    }
    tangents
}

/// One period of the breakdown by day or hour.
pub struct Period {
    pub start: i64,
    pub providers: [Sum; 2],
    pub total: Sum,
}

pub struct Report {
    pub total: Sum,
    pub providers: [Sum; 2],
    pub models: BTreeMap<(Provider, String), Sum>,
    pub sessions: BTreeMap<usize, Sum>,
    pub buckets: Vec<[Sum; 2]>,
    /// Where each bucket starts, then where the last one ends. A day with a
    /// clock change has 23 or 25 hours.
    pub edges: Vec<i64>,
    pub filter: Filter,
    pub fast: u64,
    pub freehand: u64,
    pub background: u64,
    pub failures: u64,
    pub ms: u64,
    pub measured_ms: u64,
    pub imported: u64,
    origins: BTreeSet<(Provider, Origin)>,
}
impl Report {
    pub fn new(filter: Filter, end: &ZonedDateTime) -> Self {
        let count = if filter.days == 1 { 24 } else { filter.days };
        let edge = |ago: i64| match filter.days {
            1 => end - ago.hours(),
            _ => (end - ago.days()).start_of_day().expect("a date in range"),
        };
        Self {
            total: Default::default(),
            providers: Default::default(),
            models: BTreeMap::new(),
            sessions: BTreeMap::new(),
            buckets: vec![Default::default(); count as usize],
            edges: (0..=count)
                .rev()
                .map(|ago| edge(ago).timestamp().as_second())
                .collect(),
            filter,
            fast: 0,
            freehand: 0,
            background: 0,
            failures: 0,
            ms: 0,
            measured_ms: 0,
            imported: 0,
            origins: BTreeSet::new(),
        }
    }
    pub fn add(&mut self, prices: &Prices, row: &Record, origin: Origin) {
        let external = matches!(origin, Origin::Imported(..));
        let after = self.edges.partition_point(|edge| *edge < row.at);
        if after == 0
            || after == self.edges.len()
            || self.filter.provider.is_some_and(|p| p != row.provider)
            || self.filter.fast.is_some_and(|f| f != row.fast)
            || (external && self.filter.current)
        {
            return;
        }
        let i = row.provider as usize;
        let slice = &mut self.buckets[after - 1][i];
        self.origins.insert((row.provider, origin));
        self.total.requests += 1;
        self.providers[i].requests += 1;
        slice.requests += 1;
        self.imported += external as u64;
        let session = match origin {
            Origin::Session(id) => Some(id),
            Origin::Imported(..) => None,
        };
        if let Some(id) = session {
            self.sessions.entry(id).or_default().requests += 1;
        }
        self.fast += row.fast as u64;
        self.freehand += row.freehand as u64;
        self.background += row.background as u64;
        self.failures += row.failed as u64;
        if row.ms > 0 {
            self.ms = self.ms.saturating_add(row.ms);
            self.measured_ms += 1;
        }
        for c in &row.charges {
            let cost = estimate(prices, row.provider, row.fast, c);
            self.total.add(c.tokens, cost);
            self.providers[i].add(c.tokens, cost);
            slice.add(c.tokens, cost);
            if let Some(id) = session {
                self.sessions.entry(id).or_default().add(c.tokens, cost);
            }
            let unit = self
                .models
                .entry((row.provider, c.model.clone()))
                .or_default();
            unit.requests += 1;
            unit.add(c.tokens, cost);
        }
    }
    /// Distinct sessions with activity.
    pub fn session_count(&self) -> usize {
        self.origins
            .iter()
            .map(|(_, o)| *o)
            .collect::<BTreeSet<_>>()
            .len()
    }
    pub fn sessions_for(&self, p: Provider) -> usize {
        self.origins.iter().filter(|(q, _)| *q == p).count()
    }
    /// Providers with activity, largest first.
    pub fn ranked_providers(&self, metric: Metric) -> Vec<Provider> {
        let mut active = [Provider::Claude, Provider::Codex]
            .into_iter()
            .filter(|p| self.providers[*p as usize].requests > 0)
            .collect::<Vec<_>>();
        active.sort_by(|a, b| {
            self.providers[*b as usize]
                .amount(metric)
                .total_cmp(&self.providers[*a as usize].amount(metric))
        });
        active
    }
    /// Models by the chosen figure, then by the other.
    pub fn ranked_models(&self, metric: Metric) -> Vec<(&(Provider, String), &Sum)> {
        let other = match metric {
            Metric::Cost => Metric::Tokens,
            Metric::Tokens => Metric::Cost,
        };
        let mut rows = self.models.iter().collect::<Vec<_>>();
        rows.sort_by(|a, b| {
            b.1.amount(metric)
                .total_cmp(&a.1.amount(metric))
                .then(b.1.amount(other).total_cmp(&a.1.amount(other)))
        });
        rows
    }
    /// Initd sessions by the chosen figure.
    pub fn ranked_sessions(&self, metric: Metric) -> Vec<(usize, &Sum)> {
        let mut rows = self
            .sessions
            .iter()
            .map(|(i, s)| (*i, s))
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| b.1.amount(metric).total_cmp(&a.1.amount(metric)));
        rows
    }
    /// Periods with activity, newest first.
    pub fn periods(&self) -> Vec<Period> {
        self.buckets
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, b)| b[0].requests + b[1].requests > 0)
            .map(|(i, b)| {
                let mut total = b[0];
                total.add_sum(&b[1]);
                Period {
                    start: self.edges[i],
                    providers: *b,
                    total,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::Charge;
    fn at(seconds: i64, utc_offset: i8) -> ZonedDateTime {
        jiff::Timestamp::from_second(seconds)
            .unwrap()
            .to_zoned_datetime(jiff::tz::offset(utc_offset).to_time_zone())
    }
    #[test]
    fn exact_boundaries_and_multi_model_costs() {
        let mut r = Report::new(
            Filter {
                days: 1,
                ..Default::default()
            },
            &at(90_000, 0),
        );
        let mut row = Record {
            at: r.edges[0],
            provider: Provider::Codex,
            freehand: false,
            background: false,
            fast: false,
            failed: false,
            ms: 20,
            charges: vec![
                Charge {
                    model: "a".into(),
                    tokens: Some(Tokens {
                        input: 80,
                        read: 20,
                        output: 12,
                        ..Default::default()
                    }),
                    usd: Some(0.25),
                },
                Charge {
                    model: "b".into(),
                    tokens: None,
                    usd: None,
                },
            ],
        };
        let prices = Prices::default();
        r.add(&prices, &row, Origin::Session(0));
        assert!(r.models.is_empty());
        row.at += 1;
        row.freehand = true;
        row.background = true;
        row.fast = true;
        row.failed = true;
        r.add(&prices, &row, Origin::Session(0));
        row.at = 90_000;
        row.freehand = false;
        row.background = false;
        row.fast = false;
        row.failed = false;
        // Transcripts have no duration, which must not shorten the mean turn.
        row.ms = 0;
        r.add(&prices, &row, Origin::Imported(Provider::Codex, 0));
        assert_eq!((r.background, r.freehand, r.fast, r.failures), (1, 1, 1, 1));
        assert_eq!((r.ms, r.measured_ms), (20, 1));
        assert_eq!(r.total.requests, 2);
        assert_eq!((r.total.measured, r.total.missing), (2, 2));
        assert_eq!(r.total.hit_rate(), Some(20.));
        assert_eq!(r.total.tokens.total(), 224);
        assert_eq!(r.total.cost.total(), 0.5);
        assert_eq!(r.total.cost.missing, 2);
        assert_eq!(r.models.len(), 2);
        assert_eq!(r.imported, 1);
        assert_eq!(r.buckets[0][1].requests, 1);
        assert_eq!(r.buckets[23][1].requests, 1);
        let count = |filter| {
            let mut r = Report::new(filter, &at(2 * DAY, 0));
            r.add(&prices, &row, Origin::Imported(Provider::Codex, 0));
            r.total.requests
        };
        let all = Filter::default();
        assert_eq!(count(all), 1);
        for f in [
            Filter {
                provider: Some(Provider::Claude),
                ..all
            },
            Filter {
                current: true,
                ..all
            },
            Filter {
                fast: Some(true),
                ..all
            },
        ] {
            assert_eq!(count(f), 0);
        }
    }

    const DAY: i64 = 86400;
    fn record(p: Provider, at: i64, model: &str, tokens: Tokens, usd: Option<f64>) -> Record {
        Record {
            at,
            provider: p,
            fast: false,
            freehand: false,
            background: false,
            ms: 0,
            failed: false,
            charges: vec![Charge {
                model: model.into(),
                tokens: Some(tokens),
                usd,
            }],
        }
    }
    fn input(n: u64) -> Tokens {
        Tokens {
            input: n,
            ..Default::default()
        }
    }
    fn week() -> Report {
        let now = 10 * DAY;
        let mut r = Report::new(Filter::default(), &at(now, 0));
        let prices = Prices::default();
        let claude = Provider::Claude;
        let codex = Provider::Codex;
        r.add(
            &prices,
            &record(claude, now - 100, "claude-a", input(600), Some(3.)),
            Origin::Session(0),
        );
        r.add(
            &prices,
            &record(codex, now - 200, "gpt-a", input(300), Some(1.)),
            Origin::Session(0),
        );
        r.add(
            &prices,
            &record(claude, now - 2 * DAY, "claude-b", input(100), None),
            Origin::Session(1),
        );
        r.add(
            &prices,
            &record(claude, now - 3 * DAY, "claude-a", input(0), None),
            Origin::Imported(claude, 4),
        );
        r.add(
            &prices,
            &record(claude, now - 3 * DAY - 50, "claude-a", input(0), None),
            Origin::Imported(claude, 4),
        );
        r
    }
    #[test]
    fn sessions_count_once_across_providers_records_and_imports() {
        let r = week();
        // Session 0 used both providers, session 1 and one imported transcript used Claude.
        assert_eq!(r.session_count(), 3);
        assert_eq!(r.sessions_for(Provider::Claude), 3);
        assert_eq!(r.sessions_for(Provider::Codex), 1);
        assert_eq!(r.sessions.len(), 2);
    }
    #[test]
    fn a_reported_price_does_not_make_an_unknown_token_share_zero() {
        let mut missing = Sum::default();
        missing.add(
            None,
            Cost {
                reported: 1.,
                priced: 1,
                ..Default::default()
            },
        );
        let mut whole = missing;
        whole.add(
            Some(Tokens {
                input: 5,
                ..Default::default()
            }),
            Cost::default(),
        );
        assert_eq!(missing.share(&whole, Metric::Cost), Some(1.));
        assert_eq!(missing.share(&whole, Metric::Tokens), None);
        missing.add(Some(Tokens::default()), Cost::default());
        assert_eq!(missing.share(&whole, Metric::Tokens), Some(0.));
    }

    #[test]
    fn shares_divide_by_the_whole_and_unpriced_cost_has_no_share() {
        let r = week();
        let claude = &r.providers[0];
        assert_eq!(claude.share(&r.total, Metric::Tokens), Some(0.7));
        assert_eq!(claude.share(&r.total, Metric::Cost), Some(0.75));
        let unpriced = &r.models[&(Provider::Claude, "claude-b".into())];
        assert_eq!(unpriced.share(&r.total, Metric::Cost), None);
        assert_eq!(unpriced.share(&r.total, Metric::Tokens), Some(0.1));
        assert_eq!(
            Sum::default().share(&Sum::default(), Metric::Tokens),
            Some(0.)
        );
    }
    #[test]
    fn breakdown_by_model_ranks_by_the_chosen_figure() {
        let mut r = week();
        // Few tokens at a high price.
        r.add(
            &Prices::default(),
            &record(Provider::Codex, 9 * DAY, "gpt-b", input(50), Some(5.)),
            Origin::Session(1),
        );
        let names = |metric| {
            r.ranked_models(metric)
                .into_iter()
                .map(|((_, m), _)| m.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(Metric::Tokens),
            ["claude-a", "gpt-a", "claude-b", "gpt-b"]
        );
        assert_eq!(
            names(Metric::Cost),
            ["gpt-b", "claude-a", "gpt-a", "claude-b"]
        );
        assert_eq!(
            r.ranked_providers(Metric::Tokens),
            [Provider::Claude, Provider::Codex]
        );
        assert_eq!(
            r.ranked_providers(Metric::Cost),
            [Provider::Codex, Provider::Claude]
        );
        assert_eq!(r.ranked_sessions(Metric::Tokens)[0].0, 0);
        assert_eq!(r.ranked_sessions(Metric::Cost)[0].0, 1);
    }
    #[test]
    fn breakdown_by_day_lists_active_days_newest_first() {
        let r = week();
        let days = r.periods();
        assert_eq!(days.len(), 3);
        assert_eq!(days[0].start, r.edges[6]);
        assert_eq!(days[0].total.tokens.total(), 900);
        assert_eq!(days[0].providers[1].cost.total(), 1.);
        assert_eq!(days[0].total.cost.total(), 4.);
        assert_eq!(days[1].start, r.edges[4]);
        assert_eq!(days[2].total.requests, 2);
    }
    #[test]
    fn segments_split_types_and_hide_empty_parts() {
        let t = Tokens {
            input: 5,
            read: 10,
            write: 0,
            output: 8,
            reasoning: 3,
        };
        let parts = token_segments(t);
        let labels = parts.iter().map(|s| s.label).collect::<Vec<_>>();
        assert_eq!(labels, ["Input", "Cache read", "Thinking", "Other output"]);
        assert_eq!(parts.iter().map(|s| s.value).sum::<f64>(), 23.);
        assert_eq!(
            token_segments(Tokens {
                output: 4,
                ..Default::default()
            })[0]
                .label,
            "Output"
        );
        let cost = Cost {
            input: 1.,
            output: 2.,
            reported: 0.004,
            ..Default::default()
        };
        assert_eq!(cost_segments(cost).len(), 2);
        let with_other = Cost {
            reported: 0.5,
            ..cost
        };
        assert_eq!(cost_segments(with_other)[2].label, "Other");
        assert!(speed_segments(cost).is_empty());
        let fast = Cost {
            fast: 2.,
            reported: 0.,
            ..cost
        };
        assert_eq!(
            speed_segments(fast),
            [
                Segment {
                    label: "Standard",
                    value: 1.
                },
                Segment {
                    label: "Fast",
                    value: 2.
                }
            ]
        );
    }
    #[test]
    fn figures_read_like_the_t3_usage_view() {
        assert_eq!(compact(142_400_000.), "142M");
        assert_eq!(compact(1_020_000.), "1.02M");
        assert_eq!(compact(21_100_000.), "21.1M");
        assert_eq!(compact(254_000.), "254K");
        assert_eq!(compact(1_500.), "1.5K");
        assert_eq!(compact(999_950.), "1M");
        assert_eq!(compact(2_970_000_000.), "2.97B");
        assert_eq!(compact(999.), "999");
        assert_eq!(compact(0.), "0");
        assert_eq!(usd(74.824), "$74.82");
        assert_eq!(usd(1234.5), "$1,234.50");
        assert_eq!(usd(0.0042), "$0.0042");
        assert_eq!(usd(0.), "$0.00");
        assert_eq!(percent(0.851), "85.1%");
        assert_eq!(percent(1.), "100%");
        assert_eq!(percent(0.), "0%");
    }
    #[test]
    fn windows_end_on_the_next_local_hour_or_midnight() {
        let hour = 3600;
        // 10:30 UTC is 12:30 at UTC+2.
        let now = 10 * hour + 1800;
        let end = |now, days, offset| period_end(&at(now, offset), days).timestamp().as_second();
        assert_eq!(end(now, 1, 2), 11 * hour);
        assert_eq!(end(now, 7, 0), DAY);
        assert_eq!(end(now, 7, 2), DAY - 2 * hour);
        // Exactly midnight starts a new day.
        assert_eq!(end(DAY, 30, 0), 2 * DAY);
        let r = Report::new(
            Filter {
                days: 7,
                ..Default::default()
            },
            &period_end(&at(now, 0), 7),
        );
        assert_eq!((r.edges[0], r.buckets.len()), (DAY - 7 * DAY, 7));
    }
    #[test]
    fn axis_steps_are_round_and_cover_the_peak() {
        assert_eq!(
            nice_scale(120e6, 4, 1.),
            (150e6, vec![0., 50e6, 100e6, 150e6])
        );
        assert_eq!(
            nice_scale(60.33, 4, 0.01),
            (80., vec![0., 20., 40., 60., 80.])
        );
        assert_eq!(nice_scale(3., 4, 1.).0, 3.);
        assert_eq!(nice_scale(0., 4, 1.), (0., vec![0.]));
    }
    #[test]
    fn smooth_curves_stay_flat_at_zero_and_never_overshoot() {
        let points = [(0., 0.), (1., 0.), (2., 10.), (3., 0.)];
        let t = monotone_tangents(&points);
        assert_eq!((t[0], t[1]), (0., 0.));
        // The peak is a turning point, so the curve is level there.
        assert_eq!(t[2], 0.);
        let rising = monotone_tangents(&[(0., 0.), (1., 1.), (2., 2.)]);
        assert_eq!(rising, [1., 1., 1.]);
        assert!(monotone_tangents(&[(0., 1.)]) == [0.]);
        // A slow day next to a busy one, both ways round.
        for points in [
            [(0., 0.), (1., 1.), (2., 10.)],
            [(0., 10.), (1., 1.), (2., 0.)],
        ] {
            let t = monotone_tangents(&points);
            for (i, day) in points.windows(2).enumerate() {
                let (from, to) = (day[0].1, day[1].1);
                for step in 1..20 {
                    let (s, u) = (step as f32 / 20., 1. - step as f32 / 20.);
                    let (c1, c2) = (from + t[i] / 3., to - t[i + 1] / 3.);
                    let y = u * u * u * from
                        + 3. * u * u * s * c1
                        + 3. * u * s * s * c2
                        + s * s * s * to;
                    assert!((y - from) * (y - to) <= 1e-4, "{y} between {from} and {to}");
                }
            }
        }
    }
}
