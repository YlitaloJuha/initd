//! Per-index activity. Totals live as long as the service. Only a small
//! window of validated symbol names is retained, never paths or source text.
use super::{Index, Mode, Results, Service, valid_name};
use crate::model::Provider;
use std::{collections::VecDeque, sync::Arc, time::Duration};

pub(crate) const HISTORY: usize = 32;

#[derive(Clone, Default)]
pub(crate) struct Activity {
    pub checked: Option<i64>,
    pub updated: Option<i64>,
    pub scan_time: Duration,
    pub reused: usize,
    pub searches: usize,
    pub calls: [usize; 2],
    pub recent: VecDeque<Lookup>,
}

#[derive(Clone)]
pub(crate) struct Lookup {
    pub at: jiff::Timestamp,
    pub agent: Option<Provider>,
    pub mode: Mode,
    pub symbol: String,
    pub elapsed: Duration,
    pub outcome: String,
    pub matches: Option<usize>,
}

impl Lookup {
    pub fn new(
        agent: Option<Provider>,
        mode: Mode,
        symbol: &str,
        elapsed: Duration,
        results: Option<&Results>,
    ) -> Self {
        let outcome = match results {
            None => "Unavailable".to_owned(),
            Some(r) => {
                let n = r.hits.len();
                let suffix = if r.limited { "+" } else { "" };
                let unit = if n == 1 { "match" } else { "matches" };
                format!("{n}{suffix} {unit}")
            }
        };
        Self {
            at: jiff::Timestamp::now(),
            agent,
            mode,
            elapsed,
            outcome,
            matches: results.map(|r| r.hits.len()),
            symbol: if valid_name(symbol) {
                symbol.to_owned()
            } else if symbol.is_empty() {
                "File impact".to_owned()
            } else {
                "Search".to_owned()
            },
        }
    }
}

impl Activity {
    pub(super) fn scanned(&mut self, index: &Index, changed: bool) {
        self.checked = Some(jiff::Timestamp::now().as_second());
        if changed {
            self.updated = self.checked;
        }
        self.scan_time = index.elapsed;
        self.reused = index.file_count().saturating_sub(index.parsed);
    }

    pub(super) fn record(&mut self, event: Lookup) {
        if let Some(agent) = event.agent {
            self.calls[agent as usize] += 1;
        } else {
            self.searches += 1;
        }
        // A live search can settle after a newer tool call was recorded.
        let position = self.recent.partition_point(|other| other.at > event.at);
        self.recent.insert(position, event);
        self.recent.truncate(HISTORY);
    }
}

impl super::State {
    pub(super) fn record(&mut self, event: Lookup) {
        self.lifetime.lookup(&event);
        Arc::make_mut(&mut self.activity).record(event);
    }
}

impl Service {
    pub fn activity(&self) -> Arc<Activity> {
        self.state.lock().unwrap().activity.clone()
    }

    pub fn record_search(&self, event: Lookup) {
        self.state.lock().unwrap().record(event);
    }
}
