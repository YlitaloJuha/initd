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

/// USD. The four token types include any Fast surcharge. `reported` holds
/// CLI totals that cannot be split by type. `premium` and `fast` are parts
/// of the total, not additions to it.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    pub input: f64,
    pub read: f64,
    pub write: f64,
    pub output: f64,
    pub reported: f64,
    /// The Fast surcharge over standard rates.
    pub premium: f64,
    /// Everything charged for Fast requests.
    pub fast: f64,
    pub cache_savings: f64,
    pub cache_estimates: u64,
    pub priced: u64,
    pub missing: u64,
}
impl Cost {
    pub fn total(self) -> f64 {
        self.input + self.read + self.write + self.output + self.reported
    }
    pub fn add(&mut self, other: Self) {
        self.input += other.input;
        self.read += other.read;
        self.write += other.write;
        self.output += other.output;
        self.premium += other.premium;
        self.fast += other.fast;
        self.reported += other.reported;
        self.cache_savings += other.cache_savings;
        self.cache_estimates += other.cache_estimates;
        self.priced += other.priced;
        self.missing += other.missing;
    }
    /// Share of charges without any price, between 0 and 1.
    pub fn unpriced_share(self) -> f64 {
        let all = self.priced + self.missing;
        if all == 0 {
            0.
        } else {
            self.missing as f64 / all as f64
        }
    }
    /// Standard and Fast parts of the total.
    pub fn by_speed(self) -> (f64, f64) {
        (
            (self.total() - self.fast).max(0.),
            self.fast.min(self.total()),
        )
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
        // 5.6 checked 2026-12-22. Fast availability depends on the platform.
        (Provider::Claude, "claude-opus-5-6" | "claude-opus-5-5") => (4., 0.2, 5., 20., 0.),
        (Provider::Claude, "claude-sonnet-5-6" | "claude-sonnet-5-5") => (2., 0.1, 2.5, 10., 0.),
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
/// Prices one charge. A custom rate wins over the CLI's amount, unless it
/// lacks the Fast multiplier a Fast charge needs. Otherwise the
/// CLI's amount is the total and a known rate only splits it by type. Cache
/// savings compare cache reads with the same tokens billed as new input.
pub fn estimate(custom: &Prices, p: Provider, fast: bool, c: &Charge) -> Cost {
    let rate = custom[p as usize].get(&c.model);
    let known = c
        .usd
        .filter(|n| n.is_finite() && *n >= 0.)
        .filter(|_| rate.is_none_or(|r| fast && r.fast <= 0.));
    let list = c.tokens.zip(
        rate.copied()
            .or_else(|| reference(p, &c.model))
            .filter(|r| !fast || r.fast > 0.),
    );
    let Some((t, r)) = list else {
        return match known {
            Some(value) => Cost {
                reported: value,
                fast: if fast { value } else { 0. },
                priced: 1,
                ..Default::default()
            },
            None => Cost {
                missing: 1,
                ..Default::default()
            },
        };
    };
    let speed = if fast { r.fast } else { 1. };
    let per = |n: u64, usd: f64| n as f64 * usd * speed / 1e6;
    let mut cost = Cost {
        input: per(t.input, r.input),
        read: per(t.read, r.read),
        write: per(t.write, r.write),
        output: per(t.output, r.output),
        cache_savings: per(t.read, r.input - r.read),
        cache_estimates: (t.read > 0) as u64,
        priced: 1,
        ..Default::default()
    };
    let listed = cost.total();
    if fast {
        cost.premium = listed * (1. - 1. / speed);
    }
    if let Some(value) = known {
        let scale = if listed > 0. { value / listed } else { 0. };
        for part in [
            &mut cost.input,
            &mut cost.read,
            &mut cost.write,
            &mut cost.output,
            &mut cost.premium,
        ] {
            *part *= scale;
        }
        if listed <= 0. {
            cost.reported = value;
        }
    }
    if fast {
        cost.fast = cost.total();
    }
    cost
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
    fn tokens(input: u64, read: u64, write: u64, output: u64) -> Option<crate::usage::Tokens> {
        Some(crate::usage::Tokens {
            input,
            read,
            write,
            output,
            reasoning: 0,
        })
    }
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }
    #[test]
    fn claude_56_standard_rates_include_cache_and_exclude_aliases() {
        for (model, expected) in [("claude-opus-5-6", 29.20), ("claude-sonnet-5-6", 14.60)] {
            let charge = Charge {
                model: model.into(),
                tokens: tokens(1_000_000, 1_000_000, 1_000_000, 1_000_000),
                usd: None,
            };
            let cost = estimate(&Prices::default(), Provider::Claude, false, &charge);
            assert!(close(cost.total(), expected));
            assert_eq!(cost.cache_estimates, 1);
        }
        for alias in ["opus", "sonnet", "default"] {
            assert!(reference(Provider::Claude, alias).is_none());
        }
    }
    #[test]
    fn cache_savings_count_reads_only_at_the_speed_rate() {
        let custom = Prices::default();
        let c = Charge {
            model: "claude-opus-5-5".into(),
            tokens: tokens(0, 2_000_000, 1_000_000, 0),
            usd: None,
        };
        // Reads save input minus read rate; writes cost extra but are not savings.
        let cost = estimate(&custom, Provider::Claude, false, &c);
        assert!(close(cost.cache_savings, 2. * (4. - 0.2)));
        assert_eq!(cost.cache_estimates, 1);
        let writes_only = Charge {
            tokens: tokens(0, 0, 1_000_000, 0),
            ..c.clone()
        };
        assert_eq!(
            estimate(&custom, Provider::Claude, false, &writes_only).cache_savings,
            0.
        );
        let fast = Charge {
            model: "gpt-6.3-astra".into(),
            tokens: tokens(0, 1_000_000, 0, 0),
            usd: None,
        };
        assert!(close(
            estimate(&custom, Provider::Codex, true, &fast).cache_savings,
            2. * (8. - 0.4)
        ));
    }
    #[test]
    fn a_reported_total_is_kept_and_split_by_type_when_the_rate_is_known() {
        let mut custom = Prices::default();
        let c = Charge {
            model: "claude-opus-5-5".into(),
            // Listed: input $4, output $20, so the reported $12 splits 1 to 5.
            tokens: tokens(1_000_000, 0, 0, 1_000_000),
            usd: Some(12.),
        };
        let cost = estimate(&custom, Provider::Claude, false, &c);
        assert!(close(cost.total(), 12.));
        assert!(close(cost.input, 2.));
        assert!(close(cost.output, 10.));
        assert_eq!(cost.reported, 0.);
        let unknown = Charge {
            model: "claude-next".into(),
            ..c.clone()
        };
        let cost = estimate(&custom, Provider::Claude, false, &unknown);
        assert_eq!((cost.reported, cost.input, cost.total()), (12., 0., 12.));
        // Nothing to split it by, yet still charged.
        let uncounted = Charge {
            tokens: tokens(0, 0, 0, 0),
            ..c.clone()
        };
        let cost = estimate(&custom, Provider::Claude, false, &uncounted);
        assert_eq!((cost.reported, cost.total()), (12., 12.));
        let negative = Charge {
            usd: Some(-12.),
            ..c.clone()
        };
        let cost = estimate(&custom, Provider::Claude, false, &negative);
        assert!(close(cost.total(), 24.));
        custom[0].insert(
            c.model.clone(),
            Rate {
                input: 1.,
                output: 1.,
                ..Default::default()
            },
        );
        assert!(close(
            estimate(&custom, Provider::Claude, false, &c).total(),
            2.
        ));
        // Without a Fast rate, a Fast turn has no price rather than a price of zero.
        let unpriced = Charge { usd: None, ..c };
        let cost = estimate(&custom, Provider::Claude, true, &unpriced);
        assert_eq!((cost.missing, cost.priced), (1, 0));
    }
    #[test]
    fn fast_cost_and_premium_are_parts_of_the_total() {
        let custom = Prices::default();
        let c = Charge {
            model: "gpt-6.3-astra".into(),
            tokens: tokens(1_000_000, 1_000_000, 1_000_000, 1_000_000),
            usd: None,
        };
        // Standard: input $8, read $0.40, write $10 and output $40.
        let fast = estimate(&custom, Provider::Codex, true, &c);
        assert!(close(fast.total(), 116.8));
        assert!(close(fast.input, 16.));
        assert!(close(fast.premium, 58.4));
        assert!(close(fast.fast, 116.8));
        let mut both = estimate(&custom, Provider::Codex, false, &c);
        assert_eq!(both.fast, 0.);
        both.add(fast);
        let (standard, quick) = both.by_speed();
        assert!(close(standard, 58.4) && close(quick, 116.8));
        let reported = Charge {
            model: "unknown".into(),
            usd: Some(3.),
            ..c.clone()
        };
        let cost = estimate(&custom, Provider::Codex, true, &reported);
        assert_eq!((cost.fast, cost.premium), (3., 0.));
        both.add(cost);
        for (sum, expected) in [
            (both.input, 24.),
            (both.read, 1.2),
            (both.write, 30.),
            (both.output, 120.),
            (both.reported, 3.),
            (both.total(), 178.2),
            (both.premium, 58.4),
            (both.cache_savings, 22.8),
        ] {
            assert!(close(sum, expected), "{sum} is not {expected}");
        }
        let mut mix = Cost::default();
        mix.add(estimate(&custom, Provider::Codex, false, &c));
        mix.add(estimate(
            &custom,
            Provider::Codex,
            false,
            &Charge {
                model: "unknown".into(),
                ..c.clone()
            },
        ));
        assert_eq!(mix.unpriced_share(), 0.5);
        assert_eq!(Cost::default().unpriced_share(), 0.);
    }

    #[test]
    fn an_unknown_fast_multiplier_keeps_the_reported_amount() {
        let c = Charge {
            model: "claude-opus-5-5".into(),
            tokens: tokens(1_000_000, 0, 0, 0),
            usd: Some(9.),
        };
        let mut custom = Prices::default();
        let rate = Rate {
            input: 3.,
            ..Default::default()
        };
        custom[0].insert(c.model.clone(), rate);
        let cost = |fast| estimate(&custom, Provider::Claude, fast, &c);
        assert_eq!((cost(true).total(), cost(true).missing), (9., 0));
        assert!(close(cost(false).total(), 3.));
    }
}
