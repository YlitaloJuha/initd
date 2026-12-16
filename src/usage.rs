//! Only count numbers the provider actually returned. Context occupancy, token
//! consumption and account limits have different units and lifetimes.
use crate::model::Provider;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod history;
pub mod prices;
pub mod summary;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    /// New input, excluding cache reads and writes.
    pub input: u64,
    pub read: u64,
    pub write: u64,
    /// Reasoning is a subset of output.
    pub output: u64,
    pub reasoning: u64,
}
fn number(v: &Value, a: &str, b: &str) -> Option<u64> {
    v[a].as_u64().or_else(|| v[b].as_u64())
}
impl Tokens {
    pub fn from_usage(p: Provider, v: &Value) -> Option<Self> {
        let input = number(v, "inputTokens", "input_tokens")?;
        let output = number(v, "outputTokens", "output_tokens")?;
        let mut t = Self {
            input,
            output,
            ..Self::default()
        };
        match p {
            Provider::Codex => {
                t.read = number(v, "cachedInputTokens", "cached_input_tokens")
                    .unwrap_or(0)
                    .min(input);
                t.input -= t.read;
                t.reasoning = number(v, "reasoningOutputTokens", "reasoning_output_tokens")
                    .unwrap_or(0)
                    .min(output);
            }
            Provider::Claude => {
                t.read = number(v, "cacheReadInputTokens", "cache_read_input_tokens").unwrap_or(0);
                t.write = number(v, "cacheCreationInputTokens", "cache_creation_input_tokens")
                    .unwrap_or(0);
            }
        }
        Some(t)
    }
    pub fn all_input(self) -> u64 {
        self.input
            .saturating_add(self.read)
            .saturating_add(self.write)
    }
    pub fn total(self) -> u64 {
        self.all_input().saturating_add(self.output)
    }
    pub fn add(&mut self, other: Self) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.read = self.read.saturating_add(other.read);
        self.write = self.write.saturating_add(other.write);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
    }
    pub fn delta(self, before: Self) -> Option<Self> {
        Some(Self {
            input: self.input.checked_sub(before.input)?,
            output: self.output.checked_sub(before.output)?,
            read: self.read.checked_sub(before.read)?,
            write: self.write.checked_sub(before.write)?,
            reasoning: self.reasoning.checked_sub(before.reasoning)?,
        })
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Charge {
    pub model: String,
    pub tokens: Option<Tokens>,
    pub usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub at: i64,
    pub provider: Provider,
    pub fast: bool,
    pub duet: bool,
    pub ms: u64,
    pub failed: bool,
    pub charges: Vec<Charge>,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Window {
    pub label: String,
    pub used: Option<f64>,
    pub reset: Option<i64>,
    pub seen: i64,
    pub state: String,
}

pub fn codex_windows(snapshot: &Value, now: i64) -> Vec<Window> {
    let name = snapshot["limitName"]
        .as_str()
        .or_else(|| snapshot["limitId"].as_str())
        .unwrap_or("Codex");
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let v = &snapshot[key];
            let used = v["usedPercent"].as_f64()?;
            let window = match v["windowDurationMins"].as_i64() {
                Some(10080) => "Weekly".to_owned(),
                Some(m) if m % 1440 == 0 => format!("{} days", m / 1440),
                Some(m) if m % 60 == 0 => format!("{} h", m / 60),
                Some(m) => format!("{m} min"),
                None => key.into(),
            };
            Some(Window {
                label: format!("{name} · {window}"),
                used: Some(used),
                reset: v["resetsAt"].as_i64(),
                seen: now,
                state: String::new(),
            })
        })
        .collect()
}
pub fn claude_windows(v: &Value, now: i64) -> Vec<Window> {
    let mut windows = vec![];
    if let Some(kind) = v["rateLimitType"].as_str() {
        let label = match kind {
            "five_hour" => "5 h".into(),
            "seven_day" => "Weekly".into(),
            _ => kind.replace('_', " "),
        };
        windows.push(Window {
            label,
            used: v["utilization"].as_f64().map(|n| 100. * n),
            state: v["status"].as_str().unwrap_or("").replace('_', " "),
            reset: v["resetsAt"].as_i64(),
            seen: now,
        });
    }
    windows
}

pub fn merge_windows(dest: &mut Vec<Window>, incoming: impl IntoIterator<Item = Window>) {
    for item in incoming {
        if let Some(old) = dest.iter_mut().find(|w| w.label == item.label) {
            if item.seen >= old.seen {
                *old = item;
            }
        } else if dest.len() < 32 {
            dest.push(item);
        }
    }
}

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(skip)]
    pub records: Vec<Record>,
    pub codex_total: Option<Tokens>,
    pub limits: [Vec<Window>; 2],
}

#[derive(Default)]
pub struct Meter {
    pub model: String,
    pub fast: bool,
    pub claude: Vec<Charge>,
    pub total: Option<Tokens>,
    pub last: Option<Tokens>,
    pub resumed: bool,
}
impl Meter {
    pub fn finish(&mut self, p: Provider, ledger: &mut Ledger, duet: bool, ms: u64, failed: bool) {
        let charges = if p == Provider::Claude && !self.claude.is_empty() {
            std::mem::take(&mut self.claude)
        } else {
            // Codex totals are thread-wide. Emit exactly one delta per turn
            // even if the same snapshot arrives more than once.
            let tokens = match (self.total, ledger.codex_total) {
                (Some(t), Some(last)) if !duet && self.resumed => t.delta(last).or(self.last),
                (Some(_), None) if !duet && self.resumed => self.last,
                (total, _) => total.or(self.last),
            };
            if p == Provider::Codex && !duet && self.total.is_some() {
                ledger.codex_total = self.total;
            }
            vec![Charge {
                model: self.model.clone(),
                tokens,
                usd: None,
            }]
        };
        ledger.records.push(Record {
            at: chrono::Utc::now().timestamp(),
            provider: p,
            fast: self.fast,
            duet,
            ms,
            failed,
            charges,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn token_categories_are_disjoint_and_duet_does_not_change_the_thread_baseline() {
        let t=Tokens::from_usage(Provider::Codex,&json!({"inputTokens":100,"cachedInputTokens":30,"outputTokens":40,"reasoningOutputTokens":7})).unwrap();
        assert_eq!((t.input, t.total(), t.reasoning), (70, 140, 7));
        let c=Tokens::from_usage(Provider::Claude,&json!({"input_tokens":70,"cache_read_input_tokens":20,"cache_creation_input_tokens":10,"output_tokens":40})).unwrap();
        assert_eq!((c.input, c.total()), (70, 140));
        let mut l = Ledger::default();
        let mut meter = Meter {
            total: Some(t),
            ..Default::default()
        };
        meter.finish(Provider::Codex, &mut l, false, 1000, false);
        meter.total = Some(c);
        meter.finish(Provider::Codex, &mut l, true, 1200, false);
        assert_eq!(l.codex_total, Some(t));
        meter.total = Some(Tokens { output: 80, ..t });
        meter.resumed = true;
        meter.finish(Provider::Codex, &mut l, false, 2000, false);
        assert_eq!(l.records[2].charges[0].tokens.unwrap().total(), 40);
        meter.finish(Provider::Codex, &mut l, false, 100, false);
        assert_eq!(l.records[3].charges[0].tokens.unwrap().total(), 0);
    }
    #[test]
    fn rate_limit_units_and_stale_snapshots() {
        let mut windows = codex_windows(
            &json!({"primary":{"usedPercent":35,"resetsAt":111,"windowDurationMins":300},"secondary":{"usedPercent":40,"windowDurationMins":10080}}),
            50,
        );
        let old = codex_windows(
            &json!({"primary":{"usedPercent":2,"windowDurationMins":300}}),
            49,
        );
        merge_windows(&mut windows, old);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].used, Some(35.));
        let claude = claude_windows(
            &json!({"utilization":0.45,"rateLimitType":"five_hour","resetsAt":90}),
            80,
        );
        assert_eq!(claude[0].used, Some(45.));
        assert_eq!(claude[0].reset, Some(90));
    }
}
