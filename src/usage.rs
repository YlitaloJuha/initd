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
                t.write = number(v, "cacheWriteInputTokens", "cache_write_input_tokens")
                    .unwrap_or(0)
                    .min(t.input);
                t.input -= t.write;
                t.reasoning = number(v, "reasoningOutputTokens", "reasoning_output_tokens")
                    .unwrap_or(0)
                    .min(output);
            }
            Provider::Claude => {
                t.read = number(v, "cacheReadInputTokens", "cache_read_input_tokens").unwrap_or(0);
                t.write = number(v, "cacheCreationInputTokens", "cache_creation_input_tokens")
                    .unwrap_or(0);
                t.reasoning = v["output_tokens_details"]["thinking_tokens"]
                    .as_u64()
                    .unwrap_or(0)
                    .min(output);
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub freehand: bool,
    #[serde(default)]
    pub background: bool,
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
    /// Length of the window in minutes, when the provider names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<i64>,
    /// Used up, so that work waits for the reset. Says nothing after a restart.
    #[serde(skip)]
    pub spent: bool,
}

/// How spending compares with the share of the window that has passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    Ahead,
    On,
    Under,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Countdown {
    Passed,
    Soon,
    In(i64),
}

impl Window {
    /// Whole percent left, as the provider reported it.
    pub fn remaining(&self) -> Option<f64> {
        self.used.map(|n| (100. - n.clamp(0., 100.)).round())
    }
    /// Share of the window already elapsed, between 0 and 1.
    pub fn elapsed(&self, now: i64) -> Option<f64> {
        let length = self.minutes.filter(|m| *m > 0)?.checked_mul(60)?;
        let left = self.reset?.saturating_sub(now);
        Some((length.saturating_sub(left) as f64 / length as f64).clamp(0., 1.))
    }
    /// Where even spending would leave the remaining share right now.
    pub fn pace_mark(&self, now: i64) -> Option<f64> {
        self.elapsed(now).map(|e| ((1. - e) * 100.).round())
    }
    /// More than five points either side of even spending is ahead or under.
    pub fn pace(&self, now: i64) -> Option<Pace> {
        let gap = self.used? - self.elapsed(now)? * 100.;
        Some(if gap > 5. {
            Pace::Ahead
        } else if gap < -5. {
            Pace::Under
        } else {
            Pace::On
        })
    }
    pub fn countdown(&self, now: i64) -> Option<Countdown> {
        let left = self.reset?.saturating_sub(now);
        Some(match left {
            ..=0 => Countdown::Passed,
            1..60 => Countdown::Soon,
            _ => Countdown::In(left),
        })
    }
    /// The label without a leading provider name, which the heading already shows.
    pub fn title(&self, p: Provider) -> &str {
        self.label
            .split_once(" · ")
            .filter(|(name, rest)| name.eq_ignore_ascii_case(p.name()) && !rest.is_empty())
            .map_or(&self.label, |(_, rest)| rest)
    }
}

/// Days and hours, hours and minutes, or minutes. Time left under a minute
/// still reads as a minute.
pub fn duration(seconds: i64) -> String {
    let s = seconds.max(0);
    let (days, hours, minutes) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{}m", if s > 0 { minutes.max(1) } else { 0 })
    }
}

pub fn codex_windows(snapshot: &Value, now: i64) -> Vec<Window> {
    let name = snapshot["limitName"]
        .as_str()
        .or_else(|| snapshot["limitId"].as_str())
        .unwrap_or("Codex");
    // Other limits belong to a model, which need not be the one in use.
    let general = matches!(snapshot["limitId"].as_str(), None | Some("codex"));
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let v = &snapshot[key];
            let used = v["usedPercent"].as_f64().filter(|n| *n >= 0.)?;
            let minutes = v["windowDurationMins"]
                .as_i64()
                .filter(|m| (1..=i64::MAX / 60).contains(m));
            let window = match minutes {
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
                minutes,
                spent: general && used >= 100.,
            })
        })
        .collect()
}
pub fn claude_windows(v: &Value, now: i64) -> Vec<Window> {
    let Some(kind) = v["rateLimitType"].as_str() else {
        return vec![];
    };
    // The window's kind names its length; other kinds have no clock.
    let (label, minutes) = match kind {
        "five_hour" => ("5 h".into(), Some(300)),
        "seven_day" => ("Weekly".into(), Some(10080)),
        _ => (
            kind.replace('_', " "),
            kind.starts_with("seven_day").then_some(10080),
        ),
    };
    // Extra usage lets work go on past the limit.
    let extra = v["isUsingOverage"] == true
        || matches!(
            v["overageStatus"].as_str(),
            Some("allowed" | "allowed_warning")
        );
    vec![Window {
        label,
        used: v["utilization"]
            .as_f64()
            .map(|n| 100. * n)
            .filter(|n| n.is_finite() && *n >= 0.),
        state: v["status"].as_str().unwrap_or("").replace('_', " "),
        reset: v["resetsAt"].as_i64(),
        seen: now,
        minutes,
        spent: v["status"] == "rejected" && minutes.is_some() && !extra,
    }]
}

/// The limit that stopped a turn, in words, and when work can go on. `None`
/// when the provider did not report one.
pub fn limit_reached(p: Provider, limits: &[Window], now: i64) -> Option<(String, Option<i64>)> {
    let spent = limits.iter().filter(|w| w.spent);
    // The last one to reset is the one to wait for.
    let last = spent
        .filter(|w| w.reset.is_none_or(|at| at > now))
        .max_by_key(|w| w.reset.unwrap_or(i64::MAX))?;
    let title = last.label.rsplit(" · ").next().unwrap_or_default();
    let name = match title.rsplit_once(' ') {
        Some((n, "h")) => format!("{n}-hour"),
        Some((n, "days")) => format!("{n}-day"),
        Some(("seven day", model)) => format!("weekly {}", crate::model::effort_name(model)),
        Some(("seven day overage", _)) => "weekly model".into(),
        _ => title.to_lowercase(),
    };
    let text = format!("{} reached its {name} limit.", p.name());
    // To the next full minute, so that work never goes on before the time shown.
    let at = last.reset.map(|at| at.saturating_add(59) / 60 * 60);
    Some(match at.and_then(crate::model::at_time) {
        Some(time) => (format!("{text} It resets {time}."), at),
        None => (format!("{text} Check Usage before retrying."), None),
    })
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
    // Keep the original JSON keys for existing sessions. Each CLI thread
    // reports its own running totals, while account limits are shared.
    #[serde(flatten)]
    regular: Baseline,
    #[serde(default, skip_serializing_if = "Baseline::is_empty")]
    freehand: Baseline,
    pub limits: [Vec<Window>; 2],
}

#[derive(Default, Debug, Serialize, Deserialize)]
struct Baseline {
    codex_total: Option<Tokens>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    claude_totals: Vec<Charge>,
}

impl Baseline {
    fn is_empty(&self) -> bool {
        self.codex_total.is_none() && self.claude_totals.is_empty()
    }
}

#[derive(Debug)]
pub struct ClaudeReport {
    pub restored: bool,
    pub totals: Vec<Charge>,
    pub turn: Option<Tokens>,
    pub usd: Option<f64>,
}

impl ClaudeReport {
    fn charges(mut self, baseline: &mut Baseline, model: &str) -> Vec<Charge> {
        if self.totals.len() == 1 && self.totals[0].usd.is_none() {
            self.totals[0].usd = self.usd;
        }
        let fallback = || {
            vec![Charge {
                model: if model.is_empty() && self.totals.len() == 1 {
                    self.totals[0].model.clone()
                } else {
                    model.to_owned()
                },
                tokens: self.turn,
                usd: if self.restored { None } else { self.usd },
            }]
        };
        // Recent CLIs restore modelUsage and cost across --resume, while
        // usage covers this turn. Never charge the whole history on upgrade.
        let previous = std::mem::replace(&mut baseline.claude_totals, self.totals.clone());
        if self.totals.is_empty() || self.totals.iter().any(|c| c.tokens.is_none()) {
            return fallback();
        }
        if !self.restored {
            return self.totals;
        }
        if previous.is_empty()
            || previous
                .iter()
                .any(|old| !self.totals.iter().any(|new| new.model == old.model))
        {
            return fallback();
        }
        let mut charges = vec![];
        let mut sum = Tokens::default();
        for current in &self.totals {
            let mut charge = current.clone();
            if let Some(old) = previous.iter().find(|c| c.model == current.model) {
                let Some(delta) = old.tokens.and_then(|before| current.tokens?.delta(before))
                else {
                    return fallback();
                };
                charge.tokens = Some(delta);
                charge.usd = current
                    .usd
                    .zip(old.usd)
                    .map(|(a, b)| a - b)
                    .filter(|n| *n >= 0.);
            }
            let tokens = charge.tokens.unwrap();
            if tokens.total() > 0 || charge.usd.is_some_and(|n| n > 0.) {
                sum.add(tokens);
                charges.push(charge);
            }
        }
        if charges.is_empty()
            || self
                .turn
                .is_some_and(|t| t.all_input() > sum.all_input() || t.output > sum.output)
        {
            return fallback();
        }
        charges
    }
}

#[derive(Default)]
pub struct Meter {
    pub model: String,
    pub fast: bool,
    pub freehand: bool,
    pub background: bool,
    pub claude: Option<ClaudeReport>,
    total: Option<Tokens>,
    last: Option<Tokens>,
    pub resumed: bool,
    accumulated: Option<Tokens>,
}
impl Meter {
    pub fn measured(&self) -> bool {
        self.claude.is_some() || self.accumulated.is_some() || self.last.is_some()
    }

    pub fn codex_usage(&mut self, ledger: &Ledger, total: Option<Tokens>, last: Option<Tokens>) {
        if let Some(now) = total {
            let baseline = if self.freehand {
                &ledger.freehand
            } else {
                &ledger.regular
            };
            let previous = self
                .total
                .or_else(|| self.resumed.then_some(baseline.codex_total).flatten());
            let delta = match previous {
                _ if last.is_some_and(|t| t.total() == 0) => last,
                Some(before) => now.delta(before).or(last),
                None if self.resumed => last,
                None => Some(now),
            };
            if let Some(t) = delta {
                self.accumulated.get_or_insert_default().add(t);
            }
            self.total = Some(now);
        }
        if last.is_some() {
            self.last = last;
        }
    }

    pub fn finish(&mut self, p: Provider, ledger: &mut Ledger, ms: u64, failed: bool) {
        let baseline = if self.freehand {
            &mut ledger.freehand
        } else {
            &mut ledger.regular
        };
        let charges = if let Some(report) = self.claude.take() {
            report.charges(baseline, &self.model)
        } else {
            let tokens = self.accumulated.take().or(self.last);
            if p == Provider::Codex && (failed || self.total.is_some() || self.last.is_some()) {
                baseline.codex_total = self.total;
            }
            if p == Provider::Claude && failed {
                // An interrupted process may have recorded unseen usage.
                baseline.claude_totals.clear();
            }
            vec![Charge {
                model: self.model.clone(),
                tokens,
                usd: None,
            }]
        };
        ledger.records.push(Record {
            at: jiff::Timestamp::now().as_second(),
            provider: p,
            fast: self.fast,
            freehand: self.freehand,
            background: self.background,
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
    fn resumed_usage_isolated_by_mode_across_restarts() {
        let tokens = |input| Tokens {
            input,
            ..Default::default()
        };
        let charge = |n| Charge {
            model: "main".into(),
            tokens: Some(tokens(n)),
            usd: None,
        };
        // Most sessions use one provider, so each has to be saved without the other.
        for p in crate::model::BOTH {
            // A ledger saved by an earlier release has only regular totals.
            let mut ledger: Ledger = serde_json::from_value(json!({
                "codex_total": tokens(100), "claude_totals": [charge(100)], "limits": [[], []]
            }))
            .unwrap();
            for (freehand, resumed, total, delta) in [
                (true, false, 500, 500),
                (false, true, 110, 10),
                (true, true, 522, 22),
            ] {
                let mut m = Meter {
                    freehand,
                    resumed,
                    ..Default::default()
                };
                match p {
                    Provider::Claude => {
                        m.claude = Some(ClaudeReport {
                            restored: resumed,
                            totals: vec![charge(total)],
                            turn: Some(tokens(1)),
                            usd: None,
                        })
                    }
                    Provider::Codex => m.codex_usage(&ledger, Some(tokens(total)), Some(tokens(1))),
                }
                m.finish(p, &mut ledger, 10, false);
                let row = ledger.records.last().unwrap();
                assert_eq!(row.charges[0].tokens, Some(tokens(delta)));
                let saved = serde_json::to_value(row).unwrap();
                assert_eq!(saved.get("freehand").is_some(), freehand);
                assert_eq!(
                    serde_json::from_value::<Record>(saved).unwrap().freehand,
                    freehand
                );
                ledger = serde_json::from_value(serde_json::to_value(&ledger).unwrap()).unwrap();
            }
        }
    }

    #[test]
    fn token_categories_are_disjoint_and_repeated_totals_do_not_inflate_usage() {
        let t=Tokens::from_usage(Provider::Codex,&json!({"inputTokens":100,"cachedInputTokens":30,"outputTokens":40,"reasoningOutputTokens":7})).unwrap();
        assert_eq!((t.input, t.total(), t.reasoning), (70, 140, 7));
        let c=Tokens::from_usage(Provider::Claude,&json!({"input_tokens":70,"cache_read_input_tokens":20,"cache_creation_input_tokens":10,"output_tokens":40})).unwrap();
        assert_eq!((c.input, c.total()), (70, 140));
        let mut l = Ledger::default();
        let mut meter = Meter::default();
        meter.codex_usage(&l, Some(t), None);
        meter.finish(Provider::Codex, &mut l, 1000, false);
        assert_eq!(l.regular.codex_total, Some(t));
        let mut meter = Meter {
            resumed: true,
            ..Default::default()
        };
        let next = Tokens { output: 80, ..t };
        meter.codex_usage(&l, Some(next), Some(t));
        meter.codex_usage(&l, Some(next), Some(t));
        meter.finish(Provider::Codex, &mut l, 2000, false);
        assert_eq!(l.records[1].charges[0].tokens.unwrap().total(), 40);
        meter.codex_usage(&l, Some(next), Some(t));
        meter.finish(Provider::Codex, &mut l, 100, false);
        assert_eq!(l.records[2].charges[0].tokens.unwrap().total(), 0);
    }
    #[test]
    fn reset_keeps_earlier_codex_work_and_cache_writes_are_part_of_input() {
        let t = Tokens::from_usage(Provider::Codex, &json!({
            "inputTokens":100,"outputTokens":10,"cachedInputTokens":30,"cacheWriteInputTokens":20
        })).unwrap();
        assert_eq!((t.input, t.write, t.total()), (50, 20, 110));
        let mut meter = Meter::default();
        let mut ledger = Ledger::default();
        meter.codex_usage(&ledger, Some(t), Some(t));
        let smaller = Tokens {
            input: 5,
            ..Default::default()
        };
        meter.codex_usage(&ledger, Some(smaller), Some(smaller));
        meter.finish(Provider::Codex, &mut ledger, 1, false);
        assert_eq!(ledger.records[0].charges[0].tokens.unwrap().total(), 115);
    }
    #[test]
    fn a_context_marker_and_an_unseen_interruption_do_not_bill_the_next_turn() {
        let count = |input| Tokens {
            input,
            ..Default::default()
        };
        let mut ledger = Ledger::default();
        let mut meter = Meter::default();
        meter.codex_usage(&ledger, Some(count(40)), Some(count(40)));
        meter.codex_usage(&ledger, Some(count(400)), Some(count(0)));
        meter.finish(Provider::Codex, &mut ledger, 1, false);
        assert_eq!(ledger.records[0].charges[0].tokens, Some(count(40)));
        assert_eq!(ledger.regular.codex_total, Some(count(400)));
        Meter::default().finish(Provider::Codex, &mut ledger, 1, true);
        let mut resumed = Meter {
            resumed: true,
            ..Default::default()
        };
        resumed.codex_usage(&ledger, Some(count(600)), Some(count(50)));
        resumed.finish(Provider::Codex, &mut ledger, 1, false);
        assert_eq!(ledger.records[2].charges[0].tokens, Some(count(50)));
    }

    #[test]
    fn restored_claude_ledger_does_not_charge_old_work() {
        let mut ledger = Baseline::default();
        let report = |n, cost, restored| ClaudeReport {
            restored,
            totals: vec![Charge {
                model: "main".into(),
                tokens: Some(Tokens {
                    input: n,
                    ..Default::default()
                }),
                usd: Some(cost),
            }],
            turn: Some(Tokens {
                input: 4,
                ..Default::default()
            }),
            usd: Some(cost),
        };
        let missing = report(100, 1., true).charges(&mut ledger, "main");
        assert_eq!(missing[0].tokens.unwrap().input, 4);
        assert_eq!(missing[0].usd, None);
        let resumed = report(110, 1.5, true).charges(&mut ledger, "main");
        assert_eq!(resumed[0].tokens.unwrap().input, 10);
        assert_eq!(resumed[0].usd, Some(0.5));
        let reset = report(10, 0.1, true).charges(&mut ledger, "main");
        assert_eq!(reset[0].tokens.unwrap().input, 4);
        let old = report(300, 3., false).charges(&mut ledger, "main");
        assert_eq!(old[0].tokens.unwrap().input, 300);
    }
    #[test]
    fn a_resumed_claude_turn_is_charged_by_model_or_from_its_own_counters() {
        let input = |input| Tokens {
            input,
            ..Default::default()
        };
        let row = |model: &str, n: Option<u64>, usd| Charge {
            model: model.into(),
            tokens: n.map(input),
            usd,
        };
        let mut saved = Baseline::default();
        let mut turn = |totals: Vec<Charge>, usd| {
            let report = ClaudeReport {
                restored: true,
                totals,
                turn: Some(input(4)),
                usd: Some(usd),
            };
            let charges = report.charges(&mut saved, "main");
            charges
                .into_iter()
                .map(|c| (c.model, c.tokens.unwrap().input, c.usd))
                .collect::<Vec<_>>()
        };
        let main = |n, usd| ("main".to_owned(), n, usd);
        let own_counters = [main(4, None)];
        let idle = || row("idle", Some(20), None);
        let first = vec![row("main", Some(100), Some(1.)), idle()];
        assert_eq!(turn(first, 1.), own_counters);
        // A model that did nothing adds no charge, and a new one is not lost.
        let helper = || row("helper", Some(5), Some(0.25));
        let next = vec![row("main", Some(130), Some(1.5)), idle(), helper()];
        assert_eq!(
            turn(next, 1.75),
            [main(30, Some(0.5)), ("helper".into(), 5, Some(0.25))]
        );
        // The CLI's own total can start over. That is unknown, never a refund.
        let cheaper = vec![row("main", Some(140), Some(0.1)), idle(), helper()];
        assert_eq!(turn(cheaper, 0.35), [main(10, None)]);
        // A model gone from the totals means they no longer continue the old ones.
        let only_main = |n| row("main", Some(n), None);
        assert_eq!(turn(vec![only_main(150)], 2.), own_counters);
        // With one model, the session total is that model's cost.
        assert_eq!(turn(vec![only_main(160)], 2.25), [main(10, Some(0.25))]);
        let uncounted = vec![only_main(170), row("helper", None, Some(0.25))];
        assert_eq!(turn(uncounted, 2.5), own_counters);
    }
    #[test]
    fn an_unseen_interruption_only_breaks_its_own_providers_totals() {
        let mut ledger = Ledger::default();
        let claude = |ledger: &mut Ledger, total| {
            let input = |input| {
                Some(Tokens {
                    input,
                    ..Default::default()
                })
            };
            let mut meter = Meter {
                claude: Some(ClaudeReport {
                    restored: true,
                    totals: vec![Charge {
                        model: "main".into(),
                        tokens: input(total),
                        usd: None,
                    }],
                    turn: input(4),
                    usd: None,
                }),
                ..Default::default()
            };
            meter.finish(Provider::Claude, ledger, 1, false);
            ledger.records.last().unwrap().charges[0]
                .tokens
                .unwrap()
                .input
        };
        claude(&mut ledger, 100);
        Meter::default().finish(Provider::Codex, &mut ledger, 1, true);
        assert_eq!(claude(&mut ledger, 110), 10);
        Meter::default().finish(Provider::Claude, &mut ledger, 1, true);
        assert_eq!(claude(&mut ledger, 200), 4);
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
        let newer = codex_windows(
            &json!({"primary":{"usedPercent":60,"windowDurationMins":300}}),
            51,
        );
        merge_windows(&mut windows, newer);
        let used = windows.iter().map(|w| w.used.unwrap()).collect::<Vec<_>>();
        assert_eq!(used, [60., 40.]);
        let claude = claude_windows(
            &json!({"utilization":0.45,"rateLimitType":"five_hour","resetsAt":90}),
            80,
        );
        assert_eq!(claude[0].used, Some(45.));
        assert_eq!(claude[0].reset, Some(90));
    }
    #[test]
    fn a_limit_is_named_only_from_what_the_provider_said_about_it() {
        let now = jiff::Timestamp::now().as_second() / 60 * 60;
        let (soon, later) = (now + 90, now + 6 * 86400);
        let claude = |reports: &[Value]| {
            let mut limits = vec![];
            for report in reports {
                merge_windows(&mut limits, claude_windows(report, now));
            }
            limit_reached(Provider::Claude, &limits, now)
        };
        let codex = |snapshot| {
            let limits = codex_windows(&snapshot, now);
            limit_reached(Provider::Codex, &limits, now)
        };
        let hit = |kind, at: Value| json!({"status":"rejected","rateLimitType":kind,"resetsAt":at});
        let known = |name: &str, at: i64| {
            let when = crate::model::at_time(at).unwrap();
            Some((format!("{name} limit. It resets {when}."), Some(at)))
        };
        let unknown = |name: &str| {
            let text = format!("Claude reached its {name} limit. Check Usage before retrying.");
            Some((text, None))
        };
        assert!(crate::model::at_time(now).unwrap().starts_with("at "));
        assert!(crate::model::at_time(later).unwrap().starts_with("on "));
        // The clock shows whole minutes, so the next one is the first that is right.
        let five = hit("five_hour", json!(soon));
        let hour = known("Claude reached its 5-hour", now + 120);
        assert_eq!(claude(std::slice::from_ref(&five)), hour);
        let week = hit("seven_day_opus", json!(later));
        let opus = known("Claude reached its weekly Opus", later);
        assert_eq!(claude(&[week.clone(), five.clone()]), opus);
        for at in [Value::Null, json!(now * 1000)] {
            let said = claude(&[hit("seven_day", at), five.clone()]);
            assert_eq!(said, unknown("weekly"));
        }
        let [mut paid, mut using] = [five.clone(), five.clone()];
        paid["overageStatus"] = json!("allowed");
        using["isUsingOverage"] = json!(true);
        let ok = json!({"status":"allowed","rateLimitType":"five_hour","resetsAt":soon});
        let past = hit("five_hour", json!(now));
        let overage = hit("overage", json!(later));
        for quiet in [paid, using, past, overage, ok.clone(), json!({})] {
            assert_eq!(claude(&[quiet]), None);
        }
        assert_eq!(claude(&[five, ok]), None);

        let window =
            |used, mins, at| json!({"usedPercent":used,"windowDurationMins":mins,"resetsAt":at});
        let snapshot = |first, second| json!({"limitId":"codex","primary":window(first, 300, soon),"secondary":window(second, 10080, later)});
        let both = known("Codex reached its weekly", later);
        assert_eq!(codex(snapshot(100, 100)), both);
        let hour = known("Codex reached its 5-hour", now + 120);
        assert_eq!(codex(snapshot(100, 99)), hour);
        assert_eq!(codex(snapshot(99, 99)), None);
        let mut other = snapshot(100, 100);
        other["limitId"] = json!("codex_other");
        assert_eq!(codex(other), None);
    }
    #[test]
    fn window_lengths_come_from_the_provider_report() {
        let codex = codex_windows(
            &json!({"primary":{"usedPercent":10,"windowDurationMins":300},"secondary":{"usedPercent":40}}),
            0,
        );
        assert_eq!(codex[0].minutes, Some(300));
        assert_eq!(codex[1].minutes, None);
        let length =
            |kind| claude_windows(&json!({"rateLimitType":kind,"utilization":0.1}), 0)[0].minutes;
        assert_eq!(length("five_hour"), Some(300));
        assert_eq!(length("seven_day"), Some(10080));
        assert_eq!(length("seven_day_opus"), Some(10080));
        assert_eq!(length("overage"), None);
        let saved: Window = serde_json::from_value(json!({
            "label":"5 h","used":20.0,"reset":100,"seen":1,"state":""
        }))
        .unwrap();
        assert_eq!(saved.minutes, None);
    }
    #[test]
    fn remaining_pace_and_marker_follow_the_elapsed_window() {
        let hour = 3600;
        let window = |used: f64| Window {
            label: "5 h".into(),
            used: Some(used),
            reset: Some(10 * hour),
            minutes: Some(300),
            ..Default::default()
        };
        // Two of five hours have passed: even spending has used 40%.
        let now = 7 * hour;
        assert_eq!(window(40.).elapsed(now), Some(0.4));
        assert_eq!(window(40.).pace_mark(now), Some(60.));
        assert_eq!(window(40.).pace(now), Some(Pace::On));
        assert_eq!(window(45.).pace(now), Some(Pace::On));
        assert_eq!(window(46.).pace(now), Some(Pace::Ahead));
        assert_eq!(window(34.).pace(now), Some(Pace::Under));
        assert_eq!(window(47.4).remaining(), Some(53.));
        assert_eq!(window(130.).remaining(), Some(0.));
        let unclocked = Window {
            minutes: None,
            ..window(40.)
        };
        assert_eq!(unclocked.pace(now), None);
        assert_eq!(unclocked.pace_mark(now), None);
        // A reading from before the window began never reports negative time.
        assert_eq!(window(0.).elapsed(0), Some(0.));
        assert_eq!(window(0.).elapsed(11 * hour), Some(1.));
    }
    #[test]
    fn extreme_provider_values_do_not_break_quota_clocks() {
        let limits = codex_windows(
            &json!({"primary":{"usedPercent":130,"windowDurationMins":i64::MAX},"secondary":{"usedPercent":-1}}),
            0,
        );
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].used, Some(130.));
        assert_eq!(limits[0].minutes, None);
        for n in [-0.5, f64::MAX] {
            assert_eq!(
                claude_windows(&json!({"rateLimitType":"five_hour","utilization":n}), 0)[0].used,
                None
            );
        }
        let mut saved = Window {
            minutes: Some(i64::MAX),
            reset: Some(i64::MIN),
            ..Default::default()
        };
        assert_eq!(saved.elapsed(1), None);
        saved.minutes = Some(300);
        assert_eq!(saved.elapsed(1), Some(1.));
        assert_eq!(saved.countdown(1), Some(Countdown::Passed));
        saved.reset = Some(i64::MAX);
        assert_eq!(saved.elapsed(-1), Some(0.));
        assert_eq!(saved.countdown(-1), Some(Countdown::In(i64::MAX)));
    }
    #[test]
    fn reset_countdown_reads_in_days_hours_or_minutes() {
        let at = |reset| Window {
            reset: Some(reset),
            ..Default::default()
        };
        assert_eq!(at(100).countdown(100), Some(Countdown::Passed));
        assert_eq!(at(130).countdown(100), Some(Countdown::Soon));
        assert_eq!(at(400).countdown(100), Some(Countdown::In(300)));
        assert_eq!(Window::default().countdown(100), None);
        assert_eq!(duration(4 * 86400 + 17 * 3600 + 59 * 60), "4d 17h");
        assert_eq!(duration(3 * 3600 + 52 * 60 + 10), "3h 52m");
        assert_eq!(duration(12 * 60 + 5), "12m");
        assert_eq!(duration(20), "1m");
        assert_eq!(duration(0), "0m");
    }
    #[test]
    fn limit_titles_drop_the_provider_name_shown_in_the_heading() {
        let named = |label: &str| Window {
            label: label.into(),
            ..Default::default()
        };
        assert_eq!(named("Codex · Weekly").title(Provider::Codex), "Weekly");
        // The CLI names its main limit only by ID.
        let main = json!({"limitId":"codex","limitName":null,"primary":{"usedPercent":13,"windowDurationMins":300}});
        assert_eq!(codex_windows(&main, 0)[0].title(Provider::Codex), "5 h");
        assert_eq!(named("Weekly").title(Provider::Claude), "Weekly");
        assert_eq!(
            named("GPT-Spark · 5 h").title(Provider::Codex),
            "GPT-Spark · 5 h"
        );
    }
}
