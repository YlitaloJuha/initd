use super::{
    Provider, Record, Tokens,
    prices::{Cost, Prices, estimate},
};
use std::collections::BTreeMap;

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
    pub fn hit_rate(self) -> Option<f64> {
        let input = self.tokens.all_input();
        (input > 0).then(|| 100. * self.tokens.read as f64 / input as f64)
    }
}
pub struct Report {
    pub total: Sum,
    pub providers: [Sum; 2],
    pub models: BTreeMap<(Provider, String), Sum>,
    pub sessions: BTreeMap<usize, Sum>,
    pub buckets: Vec<[Sum; 2]>,
    pub start: i64,
    pub interval: i64,
    pub filter: Filter,
    pub fast: u64,
    pub duet: u64,
    pub background: u64,
    pub failures: u64,
    pub ms: u64,
    pub measured_ms: u64,
    pub imported: u64,
}
impl Report {
    pub fn new(filter: Filter, now: i64) -> Self {
        let interval = if filter.days == 1 { 3600 } else { 86400 };
        let count = if filter.days == 1 {
            24
        } else {
            filter.days as usize
        };
        Self {
            total: Default::default(),
            providers: Default::default(),
            models: BTreeMap::new(),
            sessions: BTreeMap::new(),
            buckets: vec![Default::default(); count],
            interval,
            start: now - interval * count as i64,
            filter,
            fast: 0,
            duet: 0,
            background: 0,
            failures: 0,
            ms: 0,
            measured_ms: 0,
            imported: 0,
        }
    }
    pub fn add(&mut self, prices: &Prices, row: &Record, external: bool) {
        self.add_row(prices, row, external, None);
    }
    pub fn session_row(&mut self, prices: &Prices, row: &Record, session: usize) {
        self.add_row(prices, row, false, Some(session));
    }
    fn add_row(&mut self, prices: &Prices, row: &Record, external: bool, session: Option<usize>) {
        if row.at <= self.start
            || row.at > self.start + self.interval * self.buckets.len() as i64
            || self.filter.provider.is_some_and(|p| p != row.provider)
            || self.filter.fast.is_some_and(|f| f != row.fast)
            || (external && self.filter.current)
        {
            return;
        }
        let i = row.provider as usize;
        let bucket = ((row.at - self.start - 1) / self.interval) as usize;
        let slice = &mut self.buckets[bucket][i];
        self.total.requests += 1;
        self.providers[i].requests += 1;
        slice.requests += 1;
        self.imported += external as u64;
        if let Some(id) = session {
            self.sessions.entry(id).or_default().requests += 1;
        }
        self.fast += row.fast as u64;
        self.duet += row.duet as u64;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::Charge;
    #[test]
    fn exact_boundaries_and_multi_model_costs() {
        let mut r = Report::new(
            Filter {
                days: 1,
                ..Default::default()
            },
            90_000,
        );
        let mut row = Record {
            at: r.start,
            provider: Provider::Codex,
            duet: true,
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
        r.add(&prices, &row, false);
        assert!(r.models.is_empty());
        row.at += 1;
        row.duet = false;
        row.background = true;
        r.add(&prices, &row, false);
        row.at = 90_000;
        row.background = false;
        r.add(&prices, &row, true);
        assert_eq!(r.background, 1);
        assert_eq!(r.total.requests, 2);
        assert_eq!(r.total.hit_rate(), Some(20.));
        assert_eq!(r.total.tokens.total(), 224);
        assert_eq!(r.total.cost.total(), 0.5);
        assert_eq!(r.total.cost.missing, 2);
        assert_eq!(r.models.len(), 2);
        assert_eq!(r.imported, 1);
        assert_eq!(r.buckets[0][1].requests, 1);
        assert_eq!(r.buckets[23][1].requests, 1);
        for f in [
            Filter {
                provider: Some(Provider::Claude),
                ..Default::default()
            },
            Filter {
                current: true,
                ..Default::default()
            },
            Filter {
                fast: Some(true),
                ..Default::default()
            },
        ] {
            let mut r = Report::new(f, 90_000);
            r.add(&prices, &row, true);
            assert_eq!(r.total.requests, 0);
        }
    }
}
