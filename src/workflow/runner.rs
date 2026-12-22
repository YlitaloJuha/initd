use super::copy::{Review, WorkspaceCopy};
use super::*;
use crate::provider::{
    Turn,
    interaction::Request,
    runtime::{Control, Target},
};
use eframe::egui;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

type Answer = SyncSender<Result<String, String>>;
struct Finished {
    answer: String,
    packet: Option<Packet>,
    copy: Option<Box<Review>>,
}
enum Event {
    Frame(Box<Signal>),
    Tool(Value, Answer),
    Done(Result<Finished, String>),
}
struct Run {
    ticket: Ticket,
    cancel: Arc<AtomicBool>,
    control: Sender<Control>,
    targets: BTreeMap<String, Target>,
    error: Option<String>,
}
struct Wait {
    key: Ticket,
    params: Value,
    answer: Answer,
    until: Instant,
}
pub struct Controller {
    pub flow: Flow,
    path: PathBuf,
    tx: SyncSender<(Ticket, Event)>,
    rx: Receiver<(Ticket, Event)>,
    runs: BTreeMap<usize, Run>,
    pub questions: BTreeMap<usize, Vec<Request>>,
    waits: Vec<Wait>,
    pub copies: BTreeMap<usize, Box<Review>>,
    pub fault: String,
}

impl Controller {
    pub fn path(dir: &Path, session: &str) -> PathBuf {
        use sha2::{Digest, Sha256};
        dir.join("workflows")
            .join(format!("{:x}.json", Sha256::digest(session)))
    }
    pub fn create(path: PathBuf, flow: Flow) -> Result<Self> {
        super::copy::checkpoint::check(
            &path,
            &flow.tasks.first().context("Missing lead")?.workspace,
        )?;
        flow.save(&path)?;
        let (tx, rx) = mpsc::sync_channel(256);
        Ok(Self {
            flow,
            path,
            tx,
            rx,
            runs: Default::default(),
            questions: Default::default(),
            waits: vec![],
            copies: Default::default(),
            fault: String::new(),
        })
    }
    pub fn persist(&mut self) -> Result<()> {
        if let Err(e) = self.flow.save(&self.path) {
            self.fault = format!("Workflow journal unavailable · {e}");
            self.revoke_all();
            bail!("{}", self.fault)
        }
        Ok(())
    }
    fn revoke_all(&self) {
        for r in self.runs.values() {
            r.cancel.store(true, Ordering::Release);
        }
    }
    pub fn busy(&self) -> bool {
        !self.runs.is_empty()
    }
    pub fn active(&self) -> bool {
        self.busy() || !self.flow.stopped && self.flow.tasks[0].state != State::Completed
    }
    pub fn stop(&mut self, i: usize) -> Result<()> {
        self.flow.cancel(i);
        self.revoke();
        self.persist()
    }
    fn revoke(&mut self) {
        for (&index, r) in &self.runs {
            if self.flow.tasks[index].state == State::Stopping {
                r.cancel.store(true, Ordering::Release);
                self.questions.remove(&index);
            }
        }
        self.copies
            .retain(|i, _| self.flow.tasks[*i].state == State::Blocked);
    }
    pub fn native_target(&self, index: usize, id: &str) -> Option<&Target> {
        self.runs.get(&index)?.targets.get(id)
    }
    pub fn stop_native(&self, index: usize, target: Target) -> Result<()> {
        let run = self.runs.get(&index).context("No active provider")?;
        ensure!(
            run.targets.get(&target.id) == Some(&target),
            "Expired native target"
        );
        run.control
            .send(Control::Stop(target))
            .map_err(|_| anyhow::anyhow!("Provider disconnected"))
    }
    fn launch(
        &mut self,
        index: usize,
        providers: &[Installation; 2],
        ctx: &egui::Context,
    ) -> Result<()> {
        self.flow.check(providers)?;
        let ticket = self.flow.dispatch(index, now())?;
        self.flow.tasks[index].instructions = self.flow.rules(index);
        self.persist()?;
        let (control, commands) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.runs.insert(
            index,
            Run {
                ticket: ticket.clone(),
                cancel: cancel.clone(),
                control,
                targets: Default::default(),
                error: None,
            },
        );
        let flow = self.flow.clone();
        let info = providers.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let emit = move |event| {
                ctx.request_repaint();
                let ok = tx.send((ticket.clone(), event)).is_ok();
                ctx.request_repaint();
                ok
            };
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                execute(&flow, index, &info, &cancel, commands, emit.clone())
            }))
            .map_err(|_| "Provider worker was lost".to_owned())
            .and_then(|r| r.map_err(|e| format!("{e:#}")));
            emit(Event::Done(done));
        });
        Ok(())
    }
    pub(super) fn tool(&mut self, key: Ticket, params: Value, answer: Answer) {
        if !self.fault.is_empty() {
            let _ = answer.try_send(Err(self.fault.clone()));
            return;
        }
        let mut next = self.flow.clone();
        let result = next.command(&key, &params).and_then(|v| {
            // A successful call is never reported before its receipt is durable.
            next.save(&self.path)?;
            self.flow = next;
            self.revoke();
            Ok(v)
        });
        if let Ok(value) = &result {
            let args = &params["arguments"];
            let wait = params["name"] == "initd_wait"
                || params["name"] == "initd_delegate" && args["mode"] == "wait";
            if wait && value["task_id"].is_string() {
                let duration =
                    Duration::from_millis(args["timeout_ms"].as_u64().unwrap_or(2000).min(5000));
                let condition = args["condition"].as_str().unwrap_or("result");
                let params = json!({"name":"initd_wait","arguments":{"task_id":value["task_id"],"condition":condition}});
                self.flow.tasks[key.index].waiting_on_tool = true;
                self.waits.push(Wait {
                    key,
                    params,
                    answer,
                    until: Instant::now() + duration,
                });
                return;
            }
        }
        let _ = answer.try_send(result.map(|v| v.to_string()).map_err(|e| format!("{e:#}")));
    }
    pub(super) fn poll_waits(&mut self) {
        self.waits.retain(|w| {
            let result = self.flow.command(&w.key, &w.params);
            let ready = result.as_ref().is_ok_and(|v| {
                v["approvals"] != 0
                    || !matches!(v["state"].as_str(), Some("Queued" | "Running" | "Waiting"))
            });
            if !ready && result.is_ok() && Instant::now() < w.until {
                return true;
            }
            if self.flow.current(&w.key).is_ok() {
                self.flow.tasks[w.key.index].waiting_on_tool = false;
            }
            let _ = w.answer.try_send(
                result
                    .map(|mut v| {
                        // A wait is a condition observation. The report itself
                        // has one route, the durable asynchronous delivery.
                        v["result"] = Value::Null;
                        v["delivery"] = json!("async");
                        v["timed_out"] = json!(!ready);
                        v.to_string()
                    })
                    .map_err(|e| e.to_string()),
            );
            false
        });
    }
    fn finish(&mut self, key: Ticket, result: Result<Finished, String>, dirty: bool) -> Result<()> {
        let i = key.index;
        let Some(run) = self.runs.remove(&i) else {
            return Ok(());
        };
        let t = &mut self.flow.tasks[i];
        let unanswered = self.questions.get(&i).is_some_and(|q| !q.is_empty());
        self.questions.remove(&i);
        t.approvals = 0;
        t.ended = now();
        if t.state == State::Stopping {
            t.state = State::Cancelled;
            t.reason = "Provider process ended · check partial edits".into();
            return self.persist();
        }
        let publish = || -> Result<()> {
            if let Some(e) = run.error {
                bail!("{e}")
            }
            ensure!(!unanswered, "Provider ended with an outstanding approval");
            let done = result.map_err(anyhow::Error::msg)?;
            ensure!(
                !dirty,
                "Unsaved project buffers · check the workspace before resuming"
            );
            if let Some(review) = done.copy {
                let t = &mut self.flow.tasks[i];
                t.reply = done.answer;
                t.state = State::Blocked;
                t.reason = "Inspect copy and accept or stop".into();
                self.copies.insert(i, review);
            } else {
                self.flow.settle(&key, &done.answer, done.packet.as_ref())?;
            }
            Ok(())
        };
        if let Err(error) = publish() {
            let message = format!("{error:#}");
            if ["429", "529", "rate limit", "quota", "overload"]
                .iter()
                .any(|needle| message.to_lowercase().contains(needle))
            {
                self.flow.pressure(key.provider, now());
            }
            let job = &mut self.flow.tasks[i];
            job.state = if job.received {
                State::Failed
            } else {
                State::Interrupted
            };
            job.reason = message;
            self.flow.paused =
                "Inspect receipt and saved files. A paid request may already have run.".into();
        }
        self.persist()
    }
    pub fn accept(&mut self, index: usize, dirty: bool) -> Result<()> {
        ensure!(
            !dirty && !self.flow.tasks[0].active(),
            "Save buffers and wait for the lead to settle"
        );
        let job = &self.flow.tasks[index];
        let review = self.copies.get(&index).context("Copy unavailable")?;
        let key = Ticket {
            index,
            flow: self.flow.id.clone(),
            id: job.id.clone(),
            provider: job.owner,
            run: job.run.clone(),
            attempt: job.attempt.clone(),
        };
        let reply = job.reply.clone();
        let mut next = self.flow.clone();
        next.tasks[index].state = State::Running;
        next.settle(&key, &reply, None)?;
        let pending = self.path.with_extension("pending");
        if let Err(error) = review.apply(&pending) {
            if pending.try_exists().unwrap_or(true) {
                self.fault = format!(
                    "Inspect interrupted copy in {} before restarting",
                    pending.display()
                );
                self.revoke_all();
            }
            return Err(error);
        }
        self.copies.remove(&index);
        self.flow = next;
        self.persist()?;
        if let Err(error) = fs::remove_dir_all(&pending) {
            self.fault = format!(
                "Copy saved. Inspect {} before continuing: {error}",
                pending.display()
            );
            self.revoke_all();
            bail!("{}", self.fault);
        }
        Ok(())
    }
    pub fn tick(
        &mut self,
        providers: &[Installation; 2],
        ctx: &egui::Context,
        dirty: bool,
        hold: bool,
    ) -> Result<()> {
        for _ in 0..96 {
            let Ok((key, event)) = self.rx.try_recv() else {
                break;
            };
            let i = key.index;
            if !self.runs.get(&i).is_some_and(|r| r.ticket == key) {
                continue;
            }
            if let Event::Done(result) = event {
                self.finish(key, result, dirty)?;
                continue;
            }
            if self.flow.current(&key).is_err() {
                continue;
            }
            match event {
                Event::Frame(signal) => {
                    let checkpoint = matches!(
                        *signal,
                        Signal::Thread(_)
                            | Signal::Detached(_)
                            | Signal::Ask(_)
                            | Signal::Withdraw(_)
                            | Signal::Agent { .. }
                    );
                    let run = self.runs.get_mut(&i).unwrap();
                    if let Err(e) = self.flow.observe(&key, &signal) {
                        run.error = Some(e.to_string());
                    }
                    match *signal {
                        Signal::Ask(request) => self.questions.entry(i).or_default().push(request),
                        Signal::Withdraw(id) => {
                            self.questions.entry(i).or_default().retain(|q| q.id != id)
                        }
                        Signal::Target(target) => {
                            run.targets.insert(target.id.clone(), target);
                        }
                        _ => {}
                    }
                    if checkpoint {
                        self.persist()?
                    }
                }
                Event::Tool(params, reply) => self.tool(key, params, reply),
                Event::Done(_) => unreachable!(),
            }
        }
        for (&i, requests) in &self.questions {
            self.flow.tasks[i].approvals = requests.len();
        }
        self.poll_waits();
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        if !self.active() || !self.fault.is_empty() || self.flow.stopped {
            return Ok(());
        }
        if now() - self.flow.started >= self.flow.plan.minutes * 60 && self.busy() {
            self.flow.paused = "Elapsed time limit · stopping. Inspect partial results.".into();
            self.stop(0)?;
            return Ok(());
        }
        if self.flow.paused.is_empty() && !hold {
            if dirty {
                self.flow.paused =
                    "Unsaved project buffers · save or discard them before resuming".into();
                self.persist()?;
            } else if let Some(i) = self.flow.next(now()) {
                if let Err(e) = self.launch(i, providers, ctx) {
                    self.flow.paused = e.to_string();
                    self.persist()?;
                }
                ctx.request_repaint();
            } else if !self.busy() {
                if let Some(reason) = self.flow.limit(now()) {
                    self.flow.paused = reason.into();
                    self.persist()?;
                } else if self.flow.tasks.iter().any(|t| t.state == State::Cancelled) {
                    self.flow.paused="Required work cancelled. Resume explicitly retries cancelled work. Discard preserves saved edits.".into();
                    self.persist()?;
                } else {
                    ctx.request_repaint_after(Duration::from_secs(1));
                }
            }
        }
        Ok(())
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.revoke_all();
    }
}

fn execute(
    flow: &Flow,
    i: usize,
    info: &[Installation; 2],
    cancel: &AtomicBool,
    commands: Receiver<Control>,
    emit: impl Fn(Event) -> bool + Clone + Send + 'static,
) -> Result<Finished> {
    let task = &flow.tasks[i];
    let p = task.owner;
    let install = &info[p as usize];
    let stopped = || cancel.load(Ordering::Acquire);
    ensure!(!stopped(), "Stopped");
    harness::Harness::probe(&install.exe, p)?;
    let packet = if task.access == Access::ReadOnly || i == 0 && flow.latest_review.is_some() {
        Some(flow.packet(i)?)
    } else {
        None
    };
    if i == 0
        && let Some(last) = flow.latest_review
    {
        ensure!(
            packet.as_ref().map(|p| &p.revision) == flow.tasks[last].revision.as_ref(),
            "Review has expired · saved files changed"
        );
    }
    let scratch = tempfile::tempdir()?;
    let allowed = task
        .paths
        .iter()
        .map(|name| {
            let (root, rel) = evidence::resolve(&task.workspace, name)?;
            Ok(task.workspace[root].join(rel))
        })
        .collect::<Result<Vec<_>>>()?;
    let copies = if task.access == Access::Copy {
        let baseline = flow.packet(i)?;
        let copies = WorkspaceCopy::scoped(&task.workspace, &allowed, stopped)?;
        ensure!(
            flow.packet(i)?.revision == baseline.revision,
            "Saved files changed during isolation"
        );
        Some(copies)
    } else {
        None
    };
    let folders = if let Some(c) = &copies {
        c.folders.clone()
    } else if task.access == Access::ReadOnly {
        vec![model::normalise(scratch.path())?]
    } else {
        task.workspace.clone()
    };
    let mut profile = flow.profiles[p as usize].clone();
    profile.steering.clear();
    let fast = profile.check(p, &install.models, false)?;
    #[cfg(any(windows, target_os = "macos"))]
    let host = if task.access == Access::Workspace
        || (task.access == Access::ReadOnly && !task.review() && task.depth < flow.plan.depth)
    {
        let callback = emit.clone();
        Some(crate::browser_tools::workflow_host(
            move |params, reply| callback(Event::Tool(params, reply)),
        )?)
    } else {
        None
    };
    #[cfg(any(windows, target_os = "macos"))]
    let server = host.as_ref().map(|h| h.config.clone());
    #[cfg(not(any(windows, target_os = "macos")))]
    let server = None;
    let resume = if task.access == Access::Workspace {
        task.thread.clone()
    } else {
        None
    };
    let turn = Turn {
        suggest: false,
        managed: Some(flow.harness(i, packet.as_ref(), server)),
        provider: p,
        exe: install.exe.clone(),
        profile,
        fast,
        folders,
        draft: model::Draft {
            text: flow.input(i),
            ..Default::default()
        },
        resume,
        compact: false,
    };
    flow.check(info)?;
    ensure!(!stopped(), "Stopped");
    let answer = std::cell::RefCell::new(String::new());
    let foreground = std::cell::Cell::new(true);
    turn.run(
        cancel,
        &|signal| match signal {
            Signal::Delta(text) if foreground.get() => answer.borrow_mut().push_str(&text),
            Signal::Replace(text) if foreground.get() => *answer.borrow_mut() = text,
            other => {
                if matches!(other, Signal::Detached(_)) {
                    foreground.set(false);
                }
                emit(Event::Frame(Box::new(other)));
            }
        },
        Some(commands),
        #[cfg(any(windows, target_os = "macos"))]
        None,
        #[cfg(any(windows, target_os = "macos"))]
        None,
    )?;
    ensure!(!stopped(), "Stopped");
    let answer = answer.into_inner();
    if task.access == Access::ReadOnly {
        let original = packet.as_ref().unwrap();
        ensure!(
            original.revision == flow.packet(i)?.revision,
            "Saved files changed during the assessment. Discard this stale result."
        );
        if task.review() {
            Verdict::parse(&answer, &original.revision)?;
        }
    }
    let copy = if let Some(c) = copies {
        let review = c.review()?;
        ensure!(
            review.within(&allowed),
            "Copy failed inspection or wrote outside the approved paths"
        );
        Some(Box::new(review))
    } else {
        None
    };
    let packet = if i == 0 && flow.latest_review.is_some() {
        Some(flow.packet(i)?)
    } else {
        packet
    };
    Ok(Finished {
        answer,
        packet,
        copy,
    })
}

impl Controller {
    pub fn load(dir: &Path, s: &Session) -> Result<Option<Self>> {
        let path = Self::path(dir, &s.id);
        if !path.try_exists()? {
            return Ok(None);
        }
        let mut flow: Flow = serde_json::from_slice(&fs::read(&path)?)?;
        ensure!(
            flow.version == 1
                && flow.session == s.id
                && !flow.tasks.is_empty()
                && flow.tasks[0].workspace == s.folders,
            "Workflow journal or folders do not match"
        );
        let mut uncertain = false;
        for t in &mut flow.tasks {
            if t.active() || t.state == State::Blocked && t.access == Access::Copy {
                t.state = if flow.stopped || t.state == State::Stopping {
                    State::Cancelled
                } else {
                    State::Interrupted
                };
                t.reason = "Lost provider or unapplied copy. Inspect files and receipts.".into();
                t.approvals = 0;
                uncertain = true;
            }
        }
        if !flow.stopped && flow.tasks[0].state != State::Completed {
            flow.paused = if uncertain
                || flow
                    .deliveries
                    .iter()
                    .any(|d| d.state == DeliveryState::Claimed)
            {
                "Interrupted dispatch or delivery. The provider may have accepted the turn. Review saved files and receipts before retrying.".into()
            } else {
                "Recovered checkpoint. Inspect the last result before resuming.".into()
            };
        }
        // The chat log and the workflow journal are independent atomic files.
        // A crash between their writes must neither duplicate a final answer
        // nor publish a verdict about a revision that is no longer on disk.
        if !flow.published && flow.tasks[0].state == State::Completed {
            let footer = format!("Workflow {}", flow.id);
            if s.history.iter().any(|entry| entry.body.ends_with(&footer)) {
                flow.published = true;
            } else if let Some(i) = flow.latest_review {
                let review = flow.tasks.get(i).context("Unknown review checkpoint")?;
                let revision = review
                    .revision
                    .as_deref()
                    .context("Review has no revision")?;
                let valid = Verdict::parse(&review.reply, revision)
                    .is_ok_and(|v| flow.plan.policy != Policy::Council || v.verdict == "agree");
                if !valid || !flow.packet(i).is_ok_and(|p| p.revision == revision) {
                    flow.tasks[0].state = State::Waiting;
                    flow.paused="Unpublished review no longer matches the saved files. Inspect changes before resuming.".into();
                }
            }
        }
        Ok(Some(Self::create(path, flow)?))
    }
    pub fn resume(&mut self, providers: &[Installation; 2]) -> Result<()> {
        ensure!(
            !self.busy() && !self.flow.stopped && self.copies.is_empty(),
            "Wait for active work and inspect any copies"
        );
        let mut f = self.flow.clone();
        f.check(providers)?;
        ensure!(
            self.fault.is_empty(),
            "Reopen initd to reconcile the journal before resuming"
        );
        ensure!(
            f.limit(now()).is_none(),
            "Limit reached. Start another workflow to authorize more turns."
        );
        ensure!(
            f.tasks[0].state != State::Blocked,
            "No unresolved verdict can pass. Discard or start another workflow."
        );
        for t in &mut f.tasks {
            if matches!(
                t.state,
                State::Interrupted | State::Failed | State::Cancelled
            ) {
                t.state = State::Queued;
                t.attempt = uid();
                t.run.clear();
                t.thread = None;
                t.last_usd = 0.;
                t.submitted = None;
                t.reason.clear();
                for d in &mut f.deliveries {
                    if d.recipient == t.id && d.state == DeliveryState::Claimed {
                        d.state = DeliveryState::Pending;
                        d.claim = None;
                    }
                }
            }
        }
        // Recheck local evidence before any resumed model call.
        if let Some(i) = f.latest_review {
            let packet = f.packet(i)?;
            if f.tasks[i].revision.as_ref() != Some(&packet.revision)
                || Verdict::parse(&f.tasks[i].reply, &packet.revision).is_err()
            {
                ensure!(
                    f.tasks.iter().filter(|t| t.review()).count() < f.plan.rounds,
                    "Saved files changed and the review limit is exhausted"
                );
                f.tasks[0].state = State::Waiting;
                f.latest_review = None;
                for d in &mut f.deliveries {
                    if d.task == f.tasks[i].id {
                        d.state = DeliveryState::Discarded;
                    }
                }
                f.insert(
                    0,
                    Assignment::seed(
                        &f.plan,
                        f.plan.target,
                        Role::Review,
                        Access::ReadOnly,
                        f.plan.brief.clone(),
                    ),
                )?;
            } else if f.tasks[0].state == State::Waiting
                && f.children(0).all(|c| c.state == State::Completed)
                && f.deliveries.iter().all(|d| {
                    matches!(
                        d.state,
                        DeliveryState::Acknowledged | DeliveryState::Discarded
                    )
                })
                && (f.plan.policy != Policy::Council
                    || Verdict::parse(&f.tasks[i].reply, &packet.revision)?.verdict == "agree")
            {
                // Only local publication remained and the original files were restored.
                f.tasks[0].state = State::Completed;
            }
        }
        f.paused.clear();
        f.save(&self.path)?;
        self.flow = f;
        Ok(())
    }
    pub fn transfer(
        &mut self,
        providers: &[Installation; 2],
        s: &Session,
        include: bool,
    ) -> Result<()> {
        ensure!(
            !self.busy()
                && self.copies.is_empty()
                && self.flow.tasks.iter().all(|t| t.approvals == 0)
                && !self
                    .flow
                    .deliveries
                    .iter()
                    .any(|d| d.state == DeliveryState::Claimed),
            "Wait for active work, deliveries and approvals"
        );
        ensure!(
            self.flow.session == s.id
                && !self.flow.stopped
                && matches!(self.flow.tasks[0].state, State::Queued | State::Waiting),
            "Lead cannot change at this point"
        );
        let mut next = self.flow.clone();
        next.check(providers)?;
        let old = next.plan.lead;
        let dest = other(old);
        harness::Harness::probe(&providers[dest as usize].exe, dest)?;
        ensure!(
            next.limit(now()).is_none(),
            "Cannot transfer with an exhausted budget"
        );
        let (summary, history) = next.preview_transfer(s, include)?;
        next.history = history;
        next.handoffs.push((old, dest, summary));
        next.plan.lead = dest;
        let root = &mut next.tasks[0];
        root.owner = dest;
        root.last_usd = 0.;
        root.thread = None;
        root.instructions.clear();
        root.attempt = uid();
        root.run.clear();
        // Deliveries target the stable lead task, never an old provider thread.
        next.save(&self.path)?;
        self.flow = next;
        Ok(())
    }
}
