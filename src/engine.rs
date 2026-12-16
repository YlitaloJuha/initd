use crate::{
    duet::{Copies, Review},
    model::{self, Entry, Pending, Provider, Route, Session, Usage},
    provider::{Installation, Signal, Turn},
};
use anyhow::{Context, Result, ensure};
use eframe::egui;
#[cfg(all(test, unix))]
pub(crate) mod tests;
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Live {
    meter: crate::usage::Meter,
    pub activity: String,
    pub agents: BTreeMap<String, (String, String)>,
    pub answer: String,
    pub questions: Vec<model::FollowUp>,
    pub files: Vec<PathBuf>,
    pub locations: Vec<crate::locations::Location>,
    pub requests: VecDeque<crate::provider::interaction::Request>,
    pub usage: Usage,
    pub finished: bool,
}
pub struct Job {
    started: Instant,
    pub route: Route,
    pub sides: [Live; 2],
    pub cancel: Arc<AtomicBool>,
    pub review: Option<Box<Review>>,
    pub focus_review: bool,
    pub compare_file: usize,
    pub conflict: Option<String>,
    pub applying: bool,
    rx: Receiver<Event>,
    tx: SyncSender<Event>,
}
enum Event {
    Stream(Provider, Signal),
    Finished(Provider, Option<String>),
    Failed(String),
    Review(Box<Review>),
    Applied(Provider, Result<[Option<String>; 2], (Box<Review>, String)>),
}
#[derive(Clone)]
struct Bus {
    tx: SyncSender<Event>,
    ctx: egui::Context,
}
impl Bus {
    fn send(&self, event: Event) {
        let _ = self.tx.send(event);
        self.ctx.request_repaint_after(Duration::from_millis(32));
    }
}

pub struct Prepared {
    turns: Vec<Turn>,
    installations: [Option<crate::process::Fingerprint>; 2],
    route: Route,
}
impl Prepared {
    pub fn from(pending: &Pending, s: &Session, providers: &[Installation; 2]) -> Result<Self> {
        let route = pending.order.route;
        let mut turns = vec![];
        for &p in route.providers() {
            let i = p as usize;
            let installation = &providers[i];
            ensure!(
                !installation.exe.as_os_str().is_empty(),
                "{} CLI unavailable. Check Providers.",
                p.name()
            );
            ensure!(
                installation.signed_in,
                "Check {} sign-in under Providers, then choose Check again.",
                p.name()
            );
            let mut profile = pending.order.profiles[i].clone();
            let duet = route == Route::Duet;
            if duet {
                profile.mode = p.modes()[0].0.into();
            }
            let fast = profile.check(p, &installation.models, !pending.draft.images.is_empty())?;
            // A resumed Codex thread can inherit the previous model’s effort.
            // Honour Default for the explicitly selected model at both stages.
            if p == Provider::Codex
                && profile.effort.is_empty()
                && let Some(effort) = installation
                    .models
                    .iter()
                    .find(|m| m.id == profile.model)
                    .and_then(|m| m.default_effort.as_ref())
            {
                profile.effort.clone_from(effort);
            }
            if pending.order.compact {
                ensure!(
                    !duet && s.threads[i].id.is_some(),
                    "No {} conversation to compact yet",
                    p.name()
                );
            }
            turns.push(Turn {
                provider: p,
                exe: installation.exe.clone(),
                profile,
                fast,
                folders: s.folders.clone(),
                draft: pending.for_provider(p),
                resume: if duet { None } else { s.threads[i].id.clone() },
                compact: pending.order.compact,
                duet,
            });
        }
        Ok(Self {
            turns,
            installations: std::array::from_fn(|i| providers[i].fingerprint.clone()),
            route,
        })
    }

    fn execute(mut self, bus: &Bus, cancel: &AtomicBool) -> Result<()> {
        let folders = &self.turns[0].folders;
        ensure!(
            model::folders(folders)? == *folders,
            "Session folders changed"
        );
        for image in &self.turns[0].draft.images {
            ensure!(image.is_file(), "A queued image is missing");
        }
        let copies = if self.route == Route::Duet {
            Some(Copies::create(folders, || cancel.load(Ordering::Acquire))?)
        } else {
            None
        };
        // The CLI can update while a prompt waits or Duet copies a large
        // workspace. Check both installations before either sees the prompt.
        for turn in &self.turns {
            let expected = &self.installations[turn.provider as usize];
            ensure!(
                expected.is_some() && *expected == crate::process::fingerprint(&turn.exe),
                "{} CLI changed. Check again in Providers before retrying.",
                turn.provider.name()
            );
        }
        let run = |mut turn: Turn| {
            let p = turn.provider;
            if let Some(c) = &copies {
                turn.folders.clone_from(&c.sides[p as usize]);
            }
            let emit = |v| bus.send(Event::Stream(p, v));
            emit(Signal::Activity("Connecting".into()));
            let error = turn.run(cancel, &emit).err().map(|e| format!("{e:#}"));
            bus.send(Event::Finished(p, error.clone()));
            error
        };
        if self.route == Route::Duet {
            let errors = thread::scope(|scope| {
                let right = self.turns.pop().unwrap();
                let left = self.turns.pop().unwrap();
                let handle = scope.spawn(|| run(left));
                let b = run(right);
                [
                    handle
                        .join()
                        .unwrap_or(Some("Provider worker stopped".into())),
                    b,
                ]
            });
            ensure!(
                !cancel.load(Ordering::Acquire),
                "Duet stopped. Both copies discarded."
            );
            let review = copies.unwrap().review(errors);
            ensure!(
                !cancel.load(Ordering::Acquire),
                "Duet stopped. Both copies discarded."
            );
            bus.send(Event::Review(Box::new(review)));
        } else {
            run(self.turns.pop().unwrap());
        }
        Ok(())
    }
}

impl Job {
    pub fn start(prepared: Prepared, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::sync_channel(256);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let bus = Bus {
            tx: tx.clone(),
            ctx,
        };
        let route = prepared.route;
        let mut sides: [Live; 2] = Default::default();
        for t in &prepared.turns {
            let m = &mut sides[t.provider as usize].meter;
            m.fast = t.fast.is_some();
            m.model = t.profile.model.clone();
            m.resumed = t.resume.is_some();
        }
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                prepared.execute(&bus, &stop)
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(e)) => bus.send(Event::Failed(format!("{e:#}"))),
                Err(_) => bus.send(Event::Failed("Provider worker stopped unexpectedly".into())),
            }
        });
        Self {
            route,
            sides,
            started: Instant::now(),
            cancel,
            rx,
            tx,
            review: None,
            focus_review: true,
            compare_file: 0,
            conflict: None,
            applying: false,
        }
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Release)
    }
    pub fn accept(&mut self, p: Provider, ctx: egui::Context) -> Result<()> {
        let review = self.review.take().context("Review still in progress")?;
        self.sides[p as usize].files = review.output_paths(p);
        self.conflict = None;
        self.applying = true;
        let bus = Bus {
            tx: self.tx.clone(),
            ctx,
        };
        thread::spawn(move || {
            let applied = match review.accept(p) {
                Ok(()) => Ok(review.errors),
                Err(e) => Err((review, format!("{e:#}"))),
            };
            bus.send(Event::Applied(p, applied));
        });
        Ok(())
    }
    // Returns true only when the job has released its session's queue.
    pub fn drain(&mut self, s: &mut Session, ctx: &egui::Context) -> bool {
        for _ in 0..256 {
            let Ok(event) = self.rx.try_recv() else {
                return false;
            };
            match event {
                Event::Stream(p, signal) => {
                    let i = p as usize;
                    let live = &mut self.sides[i];
                    match signal {
                        Signal::Model(name) => live.meter.model = name,
                        Signal::CodexUsage { total, last } => {
                            live.meter.codex_usage(&s.ledger, total, last);
                        }
                        Signal::ClaudeUsage(report) => live.meter.claude = Some(report),
                        Signal::Limits(windows) => {
                            crate::usage::merge_windows(&mut s.ledger.limits[i], windows)
                        }
                        Signal::Thread(id) => {
                            if self.route != Route::Duet {
                                s.threads[i].id = Some(id)
                            }
                        }
                        Signal::Usage(u) => {
                            if self.route != Route::Duet {
                                s.threads[i].usage = u.clone();
                            }
                            live.usage = u;
                        }
                        Signal::Activity(a) => live.activity = a,
                        Signal::BackgroundResult => {
                            live.activity = "Waiting for your turn".into();
                            live.answer.clear();
                            live.files.clear();
                            live.locations.clear();
                            live.agents.clear();
                            live.questions.clear();
                        }
                        Signal::Notice(text) => {
                            if self.route == Route::Duet {
                                live.activity = text;
                            } else {
                                s.note(text, false);
                            }
                        }
                        Signal::Delta(text) => {
                            live.activity = "Responding".into();
                            live.answer.push_str(&text);
                        }
                        Signal::Replace(text) => live.answer = text,
                        Signal::FollowUp(question) => {
                            if live.questions.len() < 16 {
                                live.questions.push(question);
                            }
                        }
                        Signal::Ask(request) => live.requests.push_back(request),
                        Signal::Withdraw(id) => live.requests.retain(|q| q.id != id),
                        Signal::Locations(locations) => {
                            for location in locations {
                                if live.locations.len() < 24 && !live.locations.contains(&location)
                                {
                                    live.locations.push(location);
                                }
                            }
                        }
                        Signal::File(path) => {
                            if !live.files.contains(&path) && live.files.len() < 500 {
                                live.files.push(path)
                            }
                        }
                        Signal::AgentMoved(old, id) => {
                            if let Some(details) = live.agents.remove(&old) {
                                live.agents.entry(id).or_insert(details);
                            }
                        }
                        Signal::Agent {
                            id,
                            description,
                            status,
                        } => {
                            let item = live.agents.entry(id).or_default();
                            if !description.is_empty() {
                                item.0 = description;
                            }
                            item.1 = status;
                        }
                    }
                }
                Event::Finished(p, err) => {
                    let live = &mut self.sides[p as usize];
                    live.meter.finish(
                        p,
                        &mut s.ledger,
                        self.route == Route::Duet,
                        self.started.elapsed().as_millis() as u64,
                        err.is_some() || self.cancel.load(Ordering::Acquire),
                    );
                    live.finished = true;
                    live.requests.clear();
                    live.activity = err.clone().unwrap_or_else(|| "Complete".into());
                    if self.route == Route::Duet {
                        continue;
                    }
                    for (id, (name, status)) in &live.agents {
                        s.subsessions.retain(|a| a.id != *id || a.provider != p);
                        s.subsessions.push_front(model::Subsession {
                            provider: p,
                            id: id.clone(),
                            description: name.chars().take(180).collect(),
                            status: status.clone(),
                        });
                    }
                    s.subsessions.truncate(50);
                    let mut line = Entry::output(p.name(), std::mem::take(&mut live.answer));
                    line.questions = std::mem::take(&mut live.questions);
                    line.files = std::mem::take(&mut live.files);
                    for location in live.locations.drain(..) {
                        if !line.locations.contains(&location) {
                            line.locations.push(location);
                        }
                    }
                    let ok = err.is_none() && !self.cancel.load(Ordering::Acquire);
                    line.failed = !ok;
                    if let Some(e) = err {
                        line.body.push_str(&format!("\n{e}"));
                    }
                    if line.body.trim().is_empty() {
                        line.body = if ok { "Turn complete." } else { "Stopped." }.into();
                    }
                    s.history.push(line);
                    s.finish(ok);
                    return true;
                }
                Event::Review(review) => {
                    if self.cancel.load(Ordering::Acquire) {
                        s.note("Stopped. Both copies discarded.", false);
                        s.finish(false);
                        return true;
                    }
                    self.review = Some(review);
                }
                Event::Applied(p, Ok(errors)) => {
                    for &agent in self.route.providers() {
                        let side = &self.sides[agent as usize];
                        let mut line =
                            Entry::output(format!("Duet · {}", agent.name()), side.answer.clone());
                        if agent == p {
                            line.files = side.files.clone();
                        }
                        if let Some(error) = &errors[agent as usize] {
                            line.failed = true;
                            if !line.body.is_empty() {
                                line.body.push('\n');
                            }
                            line.body.push_str(error);
                        }
                        s.history.push(line);
                    }
                    s.note(
                        format!("Kept {}’s changes. Both copies discarded.", p.name()),
                        false,
                    );
                    s.finish(true);
                    return true;
                }
                Event::Applied(_, Err((review, msg))) => {
                    self.review = Some(review);
                    self.applying = false;
                    self.conflict = Some(msg);
                }
                Event::Failed(msg) => {
                    s.finish(false);
                    s.note(msg, true);
                    return true;
                }
            }
        }
        ctx.request_repaint();
        false
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
        if let Some(review) = self.review.take() {
            thread::spawn(|| drop(review));
        }
    }
}
