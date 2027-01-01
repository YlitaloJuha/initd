//! Ownership of a single provider process can move between the foreground
//! and the Agents pane. Only a foreground result can release a queued prompt.
use super::*;
use crate::{model::Profile, process::Fingerprint};

#[derive(PartialEq, Eq)]
pub(super) enum Phase {
    Active,
    Background,
    // A follow-up is reserved, but the worker may still be receiving the
    // provider's own notification turn. Its output stays separate.
    Resuming(Box<Pending>),
}

#[derive(PartialEq, Eq)]
pub(super) struct Binding {
    exe: PathBuf,
    guidance: String,
    #[cfg(any(windows, target_os = "macos"))]
    browser: Option<crate::browser_tools::Grant>,
    #[cfg(any(windows, target_os = "macos"))]
    code: Option<crate::intelligence::Grant>,
    stamp: Fingerprint,
    folders: Vec<PathBuf>,
    profile: Profile,
    fast: Option<String>,
    pub thread: Option<String>,
}

impl Binding {
    pub fn from(plan: &Prepared) -> Option<Self> {
        let turn = &plan.turn;
        let mut profile = turn.profile.clone();
        // Macros are already part of this prompt. They are never a
        // process setting and must not spill over to a later submission.
        profile.steering.clear();
        profile.project_rules.clear();
        Some(Self {
            exe: turn.exe.clone(),
            guidance: turn.guidance.clone(),
            #[cfg(any(windows, target_os = "macos"))]
            browser: plan.browser.clone(),
            #[cfg(any(windows, target_os = "macos"))]
            code: plan.code.clone(),
            stamp: plan.installation.clone()?,
            folders: turn.folders.clone(),
            profile,
            fast: turn.fast.clone(),
            thread: turn.resume.clone(),
        })
    }
}

impl Live {
    fn checkpoint(&self, session: &mut Session, provider: Provider) {
        for (id, (name, status)) in &self.agents {
            let mut description: String = name.chars().take(180).collect();
            session.subsessions.retain_mut(|a| {
                let same = a.id == *id && a.provider == provider;
                if same && description.is_empty() {
                    description = std::mem::take(&mut a.description);
                }
                !same
            });
            session.subsessions.push_front(model::Subsession {
                provider,
                id: id.clone(),
                description,
                status: status.clone(),
            });
        }
        session.subsessions.truncate(50);
    }

    fn settle_agents(&mut self, status: &str) {
        for (_, state) in self.agents.values_mut() {
            if model::agent_active(state) {
                *state = status.into();
            }
        }
        self.requests.clear();
        self.targets.clear();
    }

    pub(super) fn tool_delta(&mut self, id: String, text: &str) {
        if let Some(step) = self.steps.iter_mut().rfind(|step| step.id == id) {
            if step.open() {
                step.output.push_str(text);
            }
        } else {
            // Some servers send the first output before the start snapshot.
            self.step(StepUpdate {
                id,
                doing: "Running command".into(),
                done: "Ran command".into(),
                ..Default::default()
            });
            self.steps.last_mut().unwrap().output.push_str(text);
        }
    }

    pub(super) fn step(&mut self, update: StepUpdate) {
        let known = self.steps.iter().rposition(|step| step.id == update.id);
        let Some(i) = known.or_else(|| {
            if update.doing.is_empty() {
                return None;
            }
            self.steps.push(Step {
                id: update.id.clone(),
                doing: String::new(),
                done: String::new(),
                detail: String::new(),
                output: String::new(),
                reads: false,
                failed: false,
                shown: false,
                started: Instant::now(),
                took: None,
            });
            Some(self.steps.len() - 1)
        }) else {
            return;
        };
        let step = &mut self.steps[i];
        if !update.doing.is_empty() {
            step.doing = update.doing;
            step.done = update.done;
            step.reads = update.reads;
        }
        if !update.detail.is_empty() {
            step.detail = update.detail;
        }
        if let Some((failed, output)) = update.result
            && step.took.is_none()
        {
            step.failed = failed;
            // The final snapshot often repeats the deltas. Keep the stream
            // when the final output is absent or clipped by the provider.
            if output.len() >= step.output.len() {
                step.output = output;
            }
            step.took = Some(step.started.elapsed());
        }
    }

    fn take_work(&mut self, worked: Option<Duration>) -> Option<model::Work> {
        let first = self.steps.first().map(|step| step.started.elapsed());
        let secs = worked
            .or(first)
            .or_else(|| {
                let more = !self.summary.is_empty() || !self.todos.is_empty();
                more.then_some(Duration::ZERO)
            })?
            .as_secs();
        let (steps, details) = self
            .steps
            .drain(..)
            .map(|step| {
                let title = (step.failed || step.open(), step.title().to_owned());
                let detail = model::StepDetail {
                    input: step.detail,
                    output: step.output,
                    secs: step.took.map(|t| t.as_secs()),
                    ..Default::default()
                };
                (title, detail)
            })
            .unzip();
        Some(model::Work {
            secs,
            steps,
            details,
            summary: std::mem::take(&mut self.summary),
            todos: std::mem::take(&mut self.todos),
        })
    }

    fn take_output(
        &mut self,
        author: String,
        error: Option<String>,
        failed: bool,
        worked: Option<Duration>,
    ) -> Entry {
        let mut line = Entry::output(author, std::mem::take(&mut self.answer));
        line.freehand = self.meter.freehand;
        line.work = self.take_work(worked);
        line.questions = std::mem::take(&mut self.questions);
        line.files = std::mem::take(&mut self.files);
        for location in self.locations.drain(..) {
            if !line.locations.contains(&location) {
                line.locations.push(location);
            }
        }
        line.failed = failed;
        if let Some(e) = error {
            if !line.body.is_empty() {
                line.body.push('\n');
            }
            line.body.push_str(&e);
        }
        line
    }

    // Name the limit behind an error and say when it resets, where that is known.
    fn explain(&mut self, p: Provider, error: Option<String>) -> (Option<String>, Option<i64>) {
        let now = jiff::Timestamp::now().as_second();
        let limited = std::mem::take(&mut self.limited) && error.is_some();
        match crate::usage::limit_reached(p, &self.limits, now).filter(|_| limited) {
            Some((text, reset)) => (Some(text), reset),
            None => (error, None),
        }
    }

    fn begin_meter(&mut self) {
        let last = std::mem::take(&mut self.meter);
        self.meter.model = last.model;
        self.meter.fast = last.fast;
        self.meter.freehand = last.freehand;
        self.meter.resumed = true;
    }
}

impl Job {
    pub fn background(&self) -> bool {
        self.phase == Phase::Background
    }

    pub fn stopping(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }

    pub fn compatible(&self, next: &Prepared) -> bool {
        self.background()
            && !self.stopping()
            && self.route.provider() == next.turn.provider
            && self.binding.as_ref().is_some_and(|b| b.thread.is_some())
            && self.binding == Binding::from(next)
    }

    pub fn follow_up(&mut self, plan: Prepared, pending: &Pending) -> Result<()> {
        ensure!(self.compatible(&plan), "Wait for background work to finish");
        self.beside.clear();
        let rows = plan.seen;
        let stamp = plan.installation.context("Missing CLI version")?;
        let submit = Control::Submit(Box::new(plan.turn), stamp);
        let controls = self.controls.clone();
        let start = move || {
            controls.try_send(submit).map_err(|_| {
                anyhow::anyhow!("The provider disconnected before receiving this prompt.")
            })
        };
        let prompt = Box::new(pending.clone());
        self.phase = Phase::Resuming(prompt.clone());
        self.held = Some(Held {
            rows,
            start: Box::new(start),
            prompt: Some(prompt),
        });
        Ok(())
    }

    pub(super) fn restore_unsent(&mut self, s: &mut Session, reason: &str) {
        if let Phase::Resuming(pending) = std::mem::replace(&mut self.phase, Phase::Background) {
            s.queue.push_front(*pending);
            s.finish(false);
            s.note(format!("{reason} Prompt kept in the paused queue."), true);
        }
    }

    pub fn stop_agent(&self, target: &Target) -> Result<()> {
        ensure!(!self.stopping(), "This session is stopping");
        self.controls
            .try_send(Control::Stop(target.clone()))
            .map_err(|_| anyhow::anyhow!("The agent is no longer connected"))
    }

    pub(super) fn finish_turn(
        &mut self,
        s: &mut Session,
        p: Provider,
        error: Option<String>,
        keep: bool,
    ) {
        self.steer_target = None;
        s.unconfirmed_steer();
        let failed = error.is_some() || self.stopping();
        let worked = self.started.elapsed();
        let live = &mut self.sides[p as usize];
        let (error, reset) = live.explain(p, error);
        live.meter
            .finish(p, &mut s.ledger, worked.as_millis() as u64, failed);
        live.finished = !keep;
        s.background[p as usize] = keep;
        if keep {
            self.phase = Phase::Background;
            self.started = Instant::now();
            live.begin_meter();
            live.activity = "In background".into();
        } else {
            live.settle_agents(if failed { "interrupted" } else { "finished" });
            live.activity = error.clone().unwrap_or_else(|| "Complete".into());
        }
        live.checkpoint(s, p);
        let mut line = live.take_output(p.name().into(), error, failed, Some(worked));
        let root = s.folders.first().cloned().unwrap_or_default();
        s.touched
            .extend(line.files.iter().map(|file| root.join(file)));
        line.changes = live.changes.take().map(|(mut changes, paths)| {
            let listed = |file: &PathBuf| paths.contains(&root.join(file));
            changes.others = line.files.iter().filter(|f| !listed(f)).cloned().collect();
            changes.beside = std::mem::take(&mut self.beside);
            s.touched.extend(paths);
            changes
        });
        if line.body.trim().is_empty() {
            line.body = if failed { "Stopped." } else { "Turn complete." }.into();
        }
        s.history.push(line);
        // Everything but a command brought the old text of a moved chat along.
        let asked = s.history.iter().rev();
        let asked = asked
            .filter(|e| e.input)
            .find(|e| e.author.starts_with("You  ·  "));
        let told = asked.is_some_and(|e| !model::is_command(&e.body));
        let free = self.sides[p as usize].freehand();
        let thread = s.thread_mut(p, free);
        // Without an ID it never got that far.
        if told && thread.id.is_some() {
            thread.before = 0;
        }
        s.finish(!failed);
        s.reset = s.reset.max(reset);
    }

    pub(super) fn finish_background(
        &mut self,
        s: &mut Session,
        p: Provider,
        error: Option<String>,
    ) {
        let stopped = self.stopping();
        s.armed &= !stopped;
        self.restore_unsent(
            s,
            &format!("{} stopped before receiving the prompt.", p.name()),
        );
        let live = &mut self.sides[p as usize];
        let (error, reset) = live.explain(p, error);
        live.finished = true;
        live.settle_agents(if stopped {
            "stopped"
        } else if error.is_some() {
            "disconnected"
        } else {
            "finished"
        });
        live.checkpoint(s, p);
        s.background[p as usize] = false;
        self.phase = Phase::Active;
        if stopped
            || error.is_some()
            || !live.answer.is_empty()
            || !live.steps.is_empty()
            || !live.summary.is_empty()
            || !live.files.is_empty()
            || !live.locations.is_empty()
        {
            let reason = if stopped {
                Some("Background work stopped.".into())
            } else {
                error
            };
            let failed = reason.is_some() && !stopped;
            let author = format!("{} · Background", p.name());
            let line = live.take_output(author, reason, failed, None);
            s.history.push(line);
            if failed
                && s.queue
                    .front()
                    .is_some_and(|next| next.order.route.provider() == p)
            {
                s.hold();
                s.reset = s.reset.max(reset);
            }
        }
    }

    pub(super) fn finish_wake(&mut self, s: &mut Session, p: Provider, error: Option<String>) {
        let live = &mut self.sides[p as usize];
        let (error, _) = live.explain(p, error);
        let failed = error.is_some();
        if live.meter.measured() {
            // A notification turn has no user-visible start time. Do not
            // count time spent waiting for the task as model latency.
            live.meter.background = true;
            live.meter.finish(p, &mut s.ledger, 0, failed);
        }
        live.begin_meter();
        live.activity = if self.phase == Phase::Active {
            "Waiting for your turn"
        } else {
            "In background"
        }
        .into();
        let author = format!("{} · Background", p.name());
        let entry = live.take_output(author, error, failed, None);
        push_report(s, entry);
    }

    pub(super) fn start_follow_up(&mut self, p: Provider) {
        self.phase = Phase::Active;
        self.started = Instant::now();
        let live = &mut self.sides[p as usize];
        live.begin_meter();
        if let Some(binding) = &self.binding
            && !binding.profile.model.is_empty()
        {
            live.meter.model.clone_from(&binding.profile.model);
        }
        live.activity = "Working".into();
    }

    pub(super) fn report(s: &mut Session, p: Provider, report: Report, freehand: bool) {
        let name = if report.name.is_empty() {
            "Background"
        } else {
            &report.name
        };
        let author = format!("{} · {name}", p.name());
        let mut live = Live {
            answer: report.text,
            files: report.files,
            locations: report.locations,
            ..Default::default()
        };
        live.meter.freehand = freehand;
        let task = report.step.as_ref().map(|step| step.id.clone());
        if let Some(step) = report.step {
            live.step(*step);
        }
        let mut entry = live.take_output(author, None, report.failed, None);
        if let Some(detail) = entry.work.as_mut().and_then(|w| w.details.first_mut()) {
            detail.task_id = task.filter(|id| !id.is_empty());
        }
        push_report(s, entry);
    }
}

fn push_report(s: &mut Session, line: Entry) {
    if !line.failed
        && line.work.is_none()
        && line.files.is_empty()
        && line.locations.is_empty()
        && line.questions.is_empty()
        && (line.body.trim().is_empty()
            || s.history.last().is_some_and(|last| {
                last.freehand == line.freehand
                    && last.author == line.author
                    && last.body == line.body
            }))
    {
        return;
    }
    s.history.push(line);
}
