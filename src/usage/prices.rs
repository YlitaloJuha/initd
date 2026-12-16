use super::{Charge, Provider};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Prices = [BTreeMap<String, Rate>; 2];

/// USD per million tokens. A zero multiplier means that Fast pricing is
/// unknown. It should never turn an unpriced request into a free one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub input: f64,
    pub read: f64,
    pub write: f64,
    pub output: f64,
    pub fast: f64,
}

#[derive(Default, Clone, Copy)]
pub struct Cost {
    pub input: f64,
    pub read: f64,
    pub write: f64,
    pub output: f64,
    pub premium: f64,
    pub reported: f64,
    pub cache_savings: f64,
    pub cache_estimates: u64,
    pub priced: u64,
    pub missing: u64,
}
impl Cost {
    pub fn total(self) -> f64 {
        self.input + self.read + self.write + self.output + self.premium + self.reported
    }
    pub fn add(&mut self, other: Self) {
        self.input += other.input;
        self.read += other.read;
        self.write += other.write;
        self.output += other.output;
        self.premium += other.premium;
        self.reported += other.reported;
        self.cache_savings += other.cache_savings;
        self.cache_estimates += other.cache_estimates;
        self.priced += other.priced;
        self.missing += other.missing;
    }
}
// Standard, short-context reference rates checked 2026-12-16.
// https://developers.openai.com/api/docs/pricing/
// https://platform.claude.com/docs/en/about-claude/pricing
// Exact IDs only. Never assign a price to a floating CLI alias or a new model.
pub fn reference(p: Provider, id: &str) -> Option<Rate> {
    let (input, read, write, output, fast) = match (p, id) {
        (Provider::Codex, "gpt-6.3-astra") => (8., 0.4, 10., 40., 2.),
        (Provider::Codex, "gpt-6.2-astra") => (8., 0.4, 10., 40., 0.),
        (Provider::Codex, "gpt-6.2-sol") => (2., 0.1, 2.5, 10., 2.),
        (Provider::Codex, "gpt-6.1-terra") => (1., 0.05, 1.25, 5., 2.),
        (Provider::Codex, "gpt-6-luna") => (0.1, 0.01, 0.125, 0.5, 2.),
        (Provider::Codex, "gpt-6-astra") => (10., 1., 12.5, 50., 0.),
        (Provider::Codex, "gpt-5.5") => (5., 0.5, 0., 30., 0.),
        (Provider::Codex, "gpt-5.4") => (2.5, 0.25, 0., 15., 0.),
        (Provider::Codex, "gpt-5.4-mini") => (0.75, 0.075, 0., 4.5, 0.),
        (Provider::Codex, "gpt-5.3-codex") => (1.75, 0.175, 0., 14., 0.),
        (Provider::Claude, "claude-opus-5-5") => (4., 0.2, 5., 20., 0.),
        (Provider::Claude, "claude-sonnet-5-5") => (2., 0.1, 2.5, 10., 0.),
        (Provider::Claude, "claude-haiku-5-5") => (0.1, 0.01, 0.125, 0.5, 0.),
        (
            Provider::Claude,
            "claude-opus-5" | "claude-opus-4-8" | "claude-opus-4-7" | "claude-opus-4-6"
            | "claude-opus-4-5",
        ) => (5., 0.5, 6.25, 25., 0.),
        (Provider::Claude, "claude-sonnet-4-6" | "claude-sonnet-4-5") => (3., 0.3, 3.75, 15., 0.),
        (Provider::Claude, "claude-haiku-4-5" | "claude-haiku-4-5-20251001") => {
            (1., 0.1, 1.25, 5., 0.)
        }
        _ => return None,
    };
    Some(Rate {
        input,
        read,
        write,
        output,
        fast,
    })
}
pub fn estimate(custom: &Prices, p: Provider, fast: bool, c: &Charge) -> Cost {
    let rate = custom[p as usize].get(&c.model);
    let standard = rate.copied().or_else(|| reference(p, &c.model));
    let mut savings = Cost::default();
    if let (Some(t), Some(r)) = (c.tokens, standard)
        && (!fast || r.fast > 0.)
        && (t.read > 0 || t.write > 0)
    {
        let multiplier = if fast { r.fast } else { 1. };
        savings.cache_savings = ((r.input - r.read) * t.read as f64
            + (r.input - r.write) * t.write as f64)
            * multiplier
            / 1e6;
        savings.cache_estimates = 1;
    }
    let known = c.usd.filter(|n| n.is_finite() && *n >= 0.);
    if let Some(value) = known
        && rate.is_none()
    {
        return Cost {
            reported: value,
            priced: 1,
            ..savings
        };
    }
    if let (Some(t), Some(r)) = (c.tokens, standard)
        && (!fast || r.fast > 0.)
    {
        let mut cost = Cost {
            input: t.input as f64 * r.input / 1e6,
            output: t.output as f64 * r.output / 1e6,
            read: t.read as f64 * r.read / 1e6,
            write: t.write as f64 * r.write / 1e6,
            priced: 1,
            ..savings
        };
        if fast {
            cost.premium = cost.total() * (r.fast - 1.);
        }
        return cost;
    }
    if let Some(value) = known {
        Cost {
            reported: value,
            priced: 1,
            ..Default::default()
        }
    } else {
        Cost {
            missing: 1,
            ..Default::default()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_is_counted_once_and_unknown_is_not_free() {
        let mut custom = Prices::default();
        let mut c = Charge {
            model: "gpt-6.3-astra".into(),
            tokens: Some(crate::usage::Tokens {
                input: 1_000_000,
                read: 1_000_000,
                ..Default::default()
            }),
            usd: None,
        };
        let cost = estimate(&custom, Provider::Codex, true, &c);
        assert_eq!(cost.total(), 16.8);
        assert_eq!(cost.premium, 8.4);
        assert_eq!(cost.cache_savings, 15.2);
        c.model = "new".into();
        assert_eq!(estimate(&custom, Provider::Codex, false, &c).missing, 1);
        c.usd = Some(4.);
        assert_eq!(estimate(&custom, Provider::Claude, false, &c).total(), 4.);
        custom[0].insert(
            c.model.clone(),
            Rate {
                input: 2.,
                read: 0.2,
                ..Default::default()
            },
        );
        assert_eq!(estimate(&custom, Provider::Claude, false, &c).total(), 2.2);
        assert_eq!(estimate(&custom, Provider::Codex, false, &c).total(), 4.);
    }
}
