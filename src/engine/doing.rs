//! What a turn is doing, for the sign that moves beside it. All screens ask here, so they agree.
use super::{Job, Live, Step};
use std::time::{Duration, Instant};

/// What takes less changes nothing. Quick steps follow each other.
const LONG: Duration = Duration::from_millis(300);
/// The least time between two changes.
const HOLD: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Doing {
    Thinking,
    /// It reads, lists, searches or fetches.
    Reading,
    /// A command runs, or something is being changed.
    Running,
}

impl Job {
    /// None while it waits for a person, stops, or has not said anything for long.
    pub fn doing(&self) -> Option<Doing> {
        if self.stopping() || self.waiting_on_user() {
            return None;
        }
        // Only its commands are left in the background, and nobody hears from those.
        if !self.working() && !self.waiting_on_peer() {
            return Some(Doing::Running);
        }
        let live = &self.sides[self.route.provider() as usize];
        (!live.stalled()).then(|| live.doing(Instant::now()))
    }
}

impl Live {
    /// Whether nothing runs that could explain why the provider is silent.
    pub fn stalled(&self) -> bool {
        let silent = self.heard.is_some_and(|at| at.elapsed().as_secs() >= 120);
        silent && !self.steps.iter().any(Step::open)
    }

    fn doing(&self, now: Instant) -> Doing {
        let next = self.step_at(now);
        let (doing, since) = match self.shown.get() {
            Some((old, since)) if old == next || now.duration_since(since) < HOLD => (old, since),
            _ => (next, now),
        };
        self.shown.set(Some((doing, since)));
        doing
    }

    /// The step that runs, or the one that ended just now, as another often follows.
    fn step_at(&self, now: Instant) -> Doing {
        let age = |s: &Step| now.saturating_duration_since(s.started);
        let long = || {
            let long = move |s: &&Step| s.took.unwrap_or_else(|| age(s)) >= LONG;
            self.steps.iter().rev().filter(long)
        };
        let ended = |s: &&Step| s.took.is_some_and(|took| age(s) < took + HOLD);
        match long().find(|s| s.open()).or_else(|| long().find(ended)) {
            None => Doing::Thinking,
            Some(step) if step.reads => Doing::Reading,
            Some(_) => Doing::Running,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::StepUpdate;

    /// What is shown every 50 ms while these steps follow each other: seconds, and if it reads.
    fn shown(steps: &[(f64, bool)], secs: f64) -> Vec<Doing> {
        let zero = Instant::now();
        let at = |secs: f64| zero + Duration::from_secs_f64(secs);
        let mut live = Live::default();
        let mut seen = vec![];
        for tick in 0..(secs / 0.05) as u32 {
            let now = f64::from(tick) * 0.05;
            let mut start = 0.;
            for (n, &(took, reads)) in steps.iter().enumerate() {
                if now >= start && live.steps.len() == n {
                    live.step(StepUpdate {
                        id: n.to_string(),
                        doing: "A step".into(),
                        reads,
                        ..Default::default()
                    });
                    live.steps[n].started = at(start);
                }
                start += took;
                if now >= start {
                    live.steps[n].took = Some(Duration::from_secs_f64(took));
                }
            }
            seen.push(live.doing(at(now)));
        }
        seen
    }

    fn changes(seen: &[Doing]) -> usize {
        seen.windows(2).filter(|pair| pair[0] != pair[1]).count()
    }

    #[test]
    fn quick_steps_do_not_make_the_sign_flicker() {
        use Doing::*;
        // It thinks, shows them as one, and thinks again.
        let seen = shown(&[(0.4, false); 8], 6.);
        assert_eq!(changes(&seen), 2, "{seen:?}");
        assert!(seen[21..80].iter().all(|doing| *doing == Running));
        assert_eq!(seen.last(), Some(&Thinking));
        // Those that take no time at all change nothing.
        assert_eq!(changes(&shown(&[(0.2, false); 20], 6.)), 0);
        // And no order of them changes it more often than once a second.
        for took in [0.35, 0.5, 0.8, 1.1, 1.4] {
            let mixed: Vec<_> = (0..12).map(|n| (took, n % 2 == 0)).collect();
            let seen = shown(&mixed, 12. * took);
            let most = (12. * took).ceil() as usize;
            assert!(changes(&seen) <= most, "{took}: {seen:?}");
            let runs: Vec<_> = seen.chunk_by(|a, b| a == b).map(<[_]>::len).collect();
            let whole = &runs[..runs.len() - 1];
            assert!(whole.iter().all(|run| *run >= 20), "{took}: {runs:?}");
        }
    }

    #[test]
    fn a_step_says_itself_whether_it_reads() {
        let last = |steps: &[_]| *shown(steps, 1.5).last().unwrap();
        assert_eq!(last(&[(9., true)]), Doing::Reading);
        assert_eq!(last(&[(9., false)]), Doing::Running);
        assert_eq!(last(&[]), Doing::Thinking);
    }

    #[test]
    fn a_silent_provider_is_stalled_unless_a_step_runs() {
        let ago = |secs| Instant::now().checked_sub(Duration::from_secs(secs));
        let mut live = Live::default();
        assert!(!live.stalled());
        live.heard = ago(100);
        assert!(!live.stalled());
        live.heard = ago(121);
        assert!(live.stalled());
        live.step(StepUpdate {
            id: "1".into(),
            doing: "Running cargo test".into(),
            ..Default::default()
        });
        assert!(!live.stalled());
    }
}
