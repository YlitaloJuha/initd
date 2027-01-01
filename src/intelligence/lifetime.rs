//! Profile-wide code usage. Only daily numeric aggregates cross the disk
//! boundary. The session's symbols, result rows and grants stay in memory.
use super::{Lookup, Mode};
use crate::model::{Provider, local_time, schedule_day};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak, mpsc},
    thread,
};

const FILE: &str = "code-usage.json";

pub(crate) const MODES: [Mode; 4] = [
    Mode::Definitions,
    Mode::References,
    Mode::Callers,
    Mode::Impact,
];

/// Keep the on-disk order independent of enum discriminants.
pub(crate) const SOURCES: [Option<Provider>; 3] =
    [None, Some(Provider::Claude), Some(Provider::Codex)];

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct Counts {
    pub modes: [u64; 4],
    pub matches: u64,
    pub empty: u64,
    pub unavailable: u64,
    pub micros: u64,
    pub last: Option<i64>,
}

impl Counts {
    pub fn total(&self) -> u64 {
        self.modes.iter().copied().fold(0, u64::saturating_add)
    }

    pub fn merge(&mut self, other: &Self) {
        for (n, value) in self.modes.iter_mut().zip(other.modes) {
            *n = n.saturating_add(value);
        }
        self.matches = self.matches.saturating_add(other.matches);
        self.empty = self.empty.saturating_add(other.empty);
        self.unavailable = self.unavailable.saturating_add(other.unavailable);
        self.micros = self.micros.saturating_add(other.micros);
        self.last = self.last.max(other.last);
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Day {
    pub sources: [Counts; 3],
    pub builds: u64,
    pub updated: Option<i64>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct History {
    pub days: BTreeMap<i32, Day>,
}

impl History {
    fn day(&mut self, at: i64) -> &mut Day {
        // Use the civil date when the event occurred, including DST changes.
        let date = local_time(at).expect("system clock in range").date();
        self.days.entry(schedule_day(date)).or_default()
    }

    fn lookup(&mut self, lookup: &Lookup) {
        let at = lookup.at.as_second();
        let source = SOURCES.iter().position(|p| *p == lookup.agent).unwrap();
        let mode = MODES.iter().position(|m| *m == lookup.mode).unwrap();
        let mut sample = Counts {
            last: Some(at),
            micros: lookup.elapsed.as_micros().min(u64::MAX as u128) as u64,
            ..Default::default()
        };
        sample.modes[mode] = 1;
        match lookup.matches {
            Some(0) => sample.empty = 1,
            Some(n) => sample.matches = n as u64,
            None => sample.unavailable = 1,
        }
        self.day(at).sources[source].merge(&sample);
    }
}

#[derive(Default)]
struct State {
    data: Arc<History>,
    error: Option<String>,
    wake: Option<mpsc::SyncSender<()>>,
}

#[derive(Default, Clone)]
pub(crate) struct Recorder(Weak<Mutex<State>>);

impl Recorder {
    fn change(&self, edit: impl FnOnce(&mut History)) {
        let Some(shared) = self.0.upgrade() else {
            return;
        };
        let mut state = shared.lock().unwrap();
        edit(Arc::make_mut(&mut state.data));
        if let Some(tx) = &state.wake {
            // One queued wake is enough. The writer takes the latest totals.
            let _ = tx.try_send(());
        }
    }

    pub(super) fn lookup(&self, lookup: &Lookup) {
        self.change(|h| h.lookup(lookup));
    }

    pub(super) fn updated(&self, at: i64) {
        self.change(|h| {
            let day = h.day(at);
            day.builds = day.builds.saturating_add(1);
            day.updated = day.updated.max(Some(at));
        });
    }
}

/// One writer per open profile, created on first use and drained before
/// releasing the profile lock. A broken stats file must never block chat.
pub(crate) struct Ledger {
    state: Arc<Mutex<State>>,
    path: PathBuf,
    writer: Option<thread::JoinHandle<()>>,
}

impl Ledger {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut state = State::default();
        let read = match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.is_file() || meta.len() > 32 * 1024 * 1024 => {
                Err(std::io::Error::other("Unexpected code usage file"))
            }
            Ok(_) => fs::read(&path).and_then(|raw| {
                serde_json::from_slice::<History>(&raw).map_err(std::io::Error::other)
            }),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(History::default()),
            Err(e) => Err(e),
        };
        match read {
            Ok(data) => state.data = Arc::new(data),
            Err(e) => {
                state.error = Some(format!(
                    "Could not read code usage. Showing new counts in memory only. {e}"
                ))
            }
        }
        Self {
            state: Arc::new(Mutex::new(state)),
            path,
            writer: None,
        }
    }

    pub fn snapshot(&self) -> (Arc<History>, Option<String>) {
        let state = self.state.lock().unwrap();
        (state.data.clone(), state.error.clone())
    }

    pub fn recorder(&mut self) -> Recorder {
        let mut state = self.state.lock().unwrap();
        if self.writer.is_none() && state.error.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            let shared = self.state.clone();
            let path = self.path.clone();
            let worker = thread::Builder::new()
                .name("code usage".into())
                .spawn(move || {
                    while rx.recv().is_ok() {
                        let data = shared.lock().unwrap().data.clone();
                        let error = persist(&path, &data)
                            .err()
                            .map(|e| format!("Could not save code usage. {e}"));
                        shared.lock().unwrap().error = error;
                    }
                });
            match worker {
                Ok(thread) => {
                    self.writer = Some(thread);
                    state.wake = Some(tx);
                }
                Err(e) => state.error = Some(format!("Could not start code usage writer. {e}")),
            }
        }
        Recorder(Arc::downgrade(&self.state))
    }
}

impl Drop for Ledger {
    fn drop(&mut self) {
        self.state.lock().unwrap().wake.take();
        if let Some(thread) = self.writer.take() {
            let _ = thread.join();
        }
    }
}

fn persist(path: &Path, data: &History) -> anyhow::Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    std::io::Write::write_all(&mut tmp, &serde_json::to_vec(data)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
impl Ledger {
    pub fn preview(&self) {
        let now = jiff::Timestamp::now().as_second();
        let today = schedule_day(local_time(now).unwrap().date());
        let mut data = History::default();
        for (i, factor) in [
            5, 8, 7, 3, 6, 9, 10, 6, 0, 4, 8, 10, 14, 9, 5, 7, 3, 0, 12, 10, 17, 11, 7, 6, 14, 18,
            11, 8, 14, 20, 13, 9, 11, 8, 16, 19, 12, 15, 8, 21, 18, 12,
        ]
        .into_iter()
        .enumerate()
        {
            if factor == 0 {
                continue;
            }
            let at = now - (41 - i as i64) * 86400;
            let day = data.days.entry(today - 41 + i as i32).or_default();
            day.builds = 2 + factor / 5;
            day.updated = Some(at - 272);
            for (j, c) in day.sources.iter_mut().enumerate() {
                let v = factor * [2, 3, 4][j] + (i * (j + 2) % 7) as u64;
                c.modes = [v / 3, v / 6, v * 3 / 8, v / 8];
                c.last = Some(at - 50 - j as i64);
                c.matches = v * 6 + 4;
                c.empty = v / 14;
                c.unavailable = u64::from(j != 0 && i % 9 == 0);
                c.micros = 837 * v;
            }
        }
        self.state.lock().unwrap().data = Arc::new(data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn lifetime_totals_survive_a_restart_without_symbols_or_per_request_records()
    -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(FILE);
        let mut ledger = Ledger::open(dir.path());
        assert!(!path.exists());
        let today = jiff::Timestamp::now();
        let yesterday = jiff::Timestamp::from_second(today.as_second() - 172800)?;
        let first = ledger.recorder();
        let second = ledger.recorder();
        first.updated(yesterday.as_second());
        for (recorder, provider, at, n) in [
            (&first, None, yesterday, 7),
            (&second, Some(Provider::Codex), today, 41),
            (&first, Some(Provider::Claude), today, 53),
        ] {
            let mut query = Lookup::new(
                provider,
                Mode::Impact,
                "private_symbol",
                Duration::from_micros(450),
                Some(&super::super::Results::default()),
            );
            query.at = at;
            for _ in 0..n {
                recorder.lookup(&query);
            }
        }
        let older = ledger.snapshot().0;
        second.updated(today.as_second());
        drop(ledger);
        let raw = fs::read_to_string(path)?;
        assert!(!raw.contains("private_symbol") && !raw.contains("Impact") && raw.len() < 2048);
        let mut fresh = Ledger::open(dir.path());
        let (data, error) = fresh.snapshot();
        assert!(error.is_none());
        assert_eq!(data.days.len(), 2);
        let latest = data.days.last_key_value().unwrap().1;
        assert_eq!(latest.sources.map(|c| c.total()), [0, 53, 41]);
        assert_eq!(latest.sources[2].empty, 41);
        assert_eq!(latest.sources[2].micros, 41 * 450);
        assert_eq!(latest.builds, 1);
        assert_eq!(older.days.last_key_value().unwrap().1.builds, 0);
        let old = data.days.first_key_value().unwrap().1;
        assert_eq!(old.sources[0].total(), 7);
        assert_eq!(old.updated, Some(yesterday.as_second()));
        second.updated(today.as_second());
        fresh.recorder().updated(today.as_second());
        drop(fresh);
        assert_eq!(
            Ledger::open(dir.path())
                .snapshot()
                .0
                .days
                .last_key_value()
                .unwrap()
                .1
                .builds,
            2
        );
        Ok(())
    }

    #[test]
    fn corrupt_code_usage_is_preserved_and_sessions_still_open() -> anyhow::Result<()> {
        // The second one parses, but is larger than any real history.
        let padding = " ".repeat(32 * 1024 * 1024);
        for raw in ["broken".into(), r#"{"days":{}}"#.to_owned() + &padding] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join(FILE);
            fs::write(&path, &raw)?;
            let (mut store, mut desk) = crate::store::Store::open(dir.path().to_owned())?;
            store.code_usage.recorder().updated(1_700_000_000);
            let (data, error) = store.code_usage.snapshot();
            assert!(error.is_some());
            assert_eq!(data.days.len(), 1);
            store.save(&mut desk)?;
            drop(store);
            assert!(fs::read_to_string(path)? == raw);
        }
        Ok(())
    }

    #[test]
    fn a_failed_save_is_reported() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut ledger = Ledger::open(dir.path());
        let recorder = ledger.recorder();
        fs::create_dir(dir.path().join(FILE))?;
        recorder.updated(1_700_000_000);
        let state = ledger.state.clone();
        // Closing waits for the writer.
        drop(ledger);
        let error = state.lock().unwrap().error.clone();
        assert!(error.is_some_and(|e| e.starts_with("Could not save code usage.")));
        Ok(())
    }
}
