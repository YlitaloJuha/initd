//! Only this module starts Sleep. Bind consent, inputs and results to one
//! immutable plan. No transcript content is stored in the idle preference.
use super::*;
use crate::sleep;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) use crate::sleep::CALLS;
pub(super) const MIN_TURNS: usize = 4;
pub(super) type Selection = HashSet<(String, usize)>;

pub(super) struct Job {
    plan: Plan,
    selected: Selection,
    versions: [u64; 2],
    automatic: bool,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<sleep::Proposal>>,
}

impl Learning {
    pub(in crate::ui) fn running(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn stopping(&self) -> bool {
        let stopped = |job: &Job| job.cancel.load(Ordering::Acquire);
        self.job.as_ref().is_some_and(stopped)
    }

    pub(in crate::ui) fn running_for(&self, p: Provider) -> bool {
        self.job.as_ref().is_some_and(|job| job.plan.provider == p)
    }

    pub(in crate::ui) fn stop(&self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release);
        }
    }

    pub(super) fn stop_automatic(&self) {
        if self.job.as_ref().is_some_and(|job| job.automatic) {
            self.stop();
        }
    }

    pub(in crate::ui) fn context_cleared(&self, desk: &Desk) {
        if self
            .job
            .as_ref()
            .is_some_and(|job| !current(desk, &job.plan, &job.selected))
        {
            self.stop();
        }
    }

    pub(in crate::ui) fn stop_button(&self, ui: &mut Ui) {
        if let Some(job) = &self.job {
            ui.horizontal_wrapped(|ui| {
                let stopping = self.stopping();
                dots::show(ui, (!stopping).then_some(Sign::Think));
                ui.label(format!(
                    "Suggesting rules · {} · {}",
                    job.plan.provider.name(),
                    job.plan.model
                ));
                if stopping {
                    ui.label("Stopping…");
                } else if ui.button("Stop").clicked() {
                    self.stop();
                }
            });
        }
    }
}

fn current(desk: &Desk, plan: &Plan, selected: &Selection) -> bool {
    // Chats that finished since the launch can outnumber the offered turns.
    let count = sources::newest(desk, plan, usize::MAX)
        .iter()
        .filter(|pair| selected.contains(&pair.id))
        .count();
    count > 0 && count == selected.len()
}

impl App {
    fn idle_ready(&self) -> bool {
        self.jobs.is_empty()
            && self.background_jobs.is_empty()
            && self.explorer.values().all(|e| e.saving.is_empty())
            && !self.paint.busy()
            && !self.trees.busy
            && !self.session_editor.finding_busy()
            && !self.github.busy
            && !self.setup.updating.contains(&true)
            && !self
                .setup
                .connections
                .iter()
                .any(onboarding::Connection::running)
            && self
                .desk
                .sessions
                .iter()
                .all(|s| !s.interrupted && !s.background.contains(&true) && s.queue.is_empty())
    }

    pub(super) fn start_sleep(
        &mut self,
        ctx: &Context,
        plan: Plan,
        selected: Selection,
        automatic: bool,
    ) -> Result<()> {
        ensure!(
            self.desk.skills.allows_sleep(),
            "Turn on Project rules and Suggest rules in Settings first."
        );
        ensure!(
            !self.learning.running(),
            "Suggestions are already on their way."
        );
        if automatic {
            ensure!(
                self.desk.skills.idle.as_ref() == Some(&plan) && self.idle_ready(),
                "Idle settings changed."
            );
        } else {
            let form = &self.learning.editor;
            ensure!(
                form.consent && form.selected == selected && form.plan.as_ref() == Some(&plan),
                "Review the selected turns and confirm usage."
            );
        }
        let p = plan.provider;
        let info = &self.setup.info[p as usize];
        ensure!(
            !self.setup.updating[p as usize]
                && info.signed_in
                && info.fingerprint.is_some()
                && !plan.model.is_empty()
                && plan.model != "default"
                && info.models.iter().any(|m| m.id == plan.model),
            "Check {} sign-in and model availability in Providers.",
            p.name()
        );
        let stamp = info.fingerprint.clone();
        let turns: Vec<_> = sources::eligible(&self.desk, &plan)
            .into_iter()
            .rev()
            .filter(|pair| selected.contains(&pair.id))
            .map(|pair| pair.turn())
            .collect();
        ensure!(
            turns.len() >= MIN_TURNS && turns.len() == selected.len(),
            "The selection changed. Review the turns again."
        );
        let project = self.desk.skills.project(&plan.folders);
        ensure!(
            project.is_none_or(|pr| !pr.pending(p, &plan.model)),
            "Review pending changes first."
        );
        let versions = project.map_or([0; 2], |pr| pr.versions(&plan));
        let request = sleep::Request {
            turns,
            provider: p.cli().into(),
            model: plan.model.clone(),
            executable: info.exe.clone(),
            current_macro: project
                .and_then(|pr| pr.learned(p, &plan.model))
                .map(|r| r.text.clone())
                .unwrap_or_default(),
            current_shared: project.map(|pr| pr.shared.text.clone()).unwrap_or_default(),
            max_calls: CALLS,
        };
        // Include failed or cancelled runs in the daily usage limit. Save the
        // timestamp before dispatch so a crash cannot trigger duplicate calls.
        let previous = self
            .desk
            .skills
            .last_run
            .replace(jiff::Timestamp::now().as_second());
        if !self.save_now() {
            self.desk.skills.last_run = previous;
            bail!("Save failed. Nothing was started.");
        }
        self.learning.editor.consent = false;
        self.learning.status.clear();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let folders = plan.folders.clone();
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        #[cfg(test)]
        let analyze = self.learning.analyze;
        #[cfg(not(test))]
        let analyze = sleep::run;
        thread::Builder::new()
            .name("skillopt-sleep".into())
            .spawn(move || {
                let result = (|| {
                    ensure!(
                        model::folders(&folders)? == folders,
                        "Project folders changed."
                    );
                    ensure!(
                        process::fingerprint(&request.executable) == stamp,
                        "CLI changed. Check Providers."
                    );
                    analyze(request, &flag)
                })();
                let _ = tx.send(result);
                repaint.request_repaint();
            })?;
        self.learning.job = Some(Job {
            plan,
            selected,
            versions,
            automatic,
            cancel,
            rx,
        });
        Ok(())
    }

    fn finish_sleep(&mut self, job: Job, result: Result<sleep::Proposal>) -> Result<String> {
        ensure!(
            !job.cancel.load(Ordering::Acquire),
            "Stopped. No changes were saved."
        );
        let proposal = result?;
        let plan = &job.plan;
        ensure!(
            current(&self.desk, plan, &job.selected),
            "Selected turns changed. Suggestion discarded."
        );
        let project = self.desk.skills.project_mut(&plan.folders);
        ensure!(
            project.versions(plan) == job.versions && !project.pending(plan.provider, &plan.model),
            "Instructions changed. Suggestion discarded."
        );
        for text in [&proposal.learned, &proposal.shared] {
            ensure!(
                !text.trim_start().starts_with('/') && text.chars().count() <= 4000,
                "Invalid proposed instructions. Suggestion discarded."
            );
        }
        let origin = format!(
            "{} · {} · {} turns · {} calls",
            plan.provider.name(),
            plan.model,
            job.selected.len(),
            proposal.calls
        );
        let learned = project.learned_mut(plan.provider, &plan.model).propose(
            proposal.learned,
            &origin,
            &proposal.evidence,
        );
        let shared = project
            .shared
            .propose(proposal.shared, &origin, &proposal.evidence);
        if learned || shared {
            ensure!(
                self.save_now(),
                "The suggestion is in memory only. Save failed."
            );
            Ok(format!("{origin} · Ready for review"))
        } else {
            Ok(format!("{origin} · No changes. {}", proposal.evidence))
        }
    }

    pub(in crate::ui) fn poll_sleep(&mut self, ctx: &Context) {
        self.poll_sleep_at(ctx, Instant::now());
    }

    pub(in crate::ui) fn poll_sleep_at(&mut self, ctx: &Context, now: Instant) {
        if (!self.desk.skills.allows_sleep() || self.desk.skills.idle.is_none())
            && !self.learning.running()
        {
            self.learning.activity = now;
            return;
        }
        if ctx.input(|i| !i.events.is_empty()) || !self.idle_ready() {
            self.learning.activity = now;
        }
        if let Some(job) = &self.learning.job {
            if job.automatic
                && (!self.idle_ready() || self.desk.skills.idle.as_ref() != Some(&job.plan))
            {
                self.learning.stop();
            }
            let result = match job.rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Disconnected) => Err(anyhow::anyhow!("Interrupted.")),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(500));
                    return;
                }
            };
            let job = self.learning.job.take().unwrap();
            let outcome = self.finish_sleep(job, result);
            self.learning.status = outcome.unwrap_or_else(|e| format!("{e:#}"));
            self.notice = format!(
                "Suggest rules · {}",
                self.learning.status.chars().take(160).collect::<String>()
            );
            self.learning.activity = now;
            return;
        }
        let Some(plan) = &self.desk.skills.idle else {
            return;
        };
        if now < self.learning.next_check
            || self.dialog != Dialog::None
            || ctx.input(|i| i.viewport().close_requested())
        {
            return;
        }
        self.learning.next_check = now + Duration::from_secs(60);
        let last = self.desk.skills.last_run.unwrap_or_default();
        let since = jiff::Timestamp::now()
            .as_second()
            .saturating_sub(last)
            .max(0) as u64;
        if !sleep::idle_due(
            now.duration_since(self.learning.activity),
            Duration::from_secs(since),
        ) || self
            .desk
            .skills
            .project(&plan.folders)
            .is_some_and(|pr| pr.pending(plan.provider, &plan.model))
        {
            return;
        }
        let pairs = sources::eligible(&self.desk, plan);
        if pairs.len() < MIN_TURNS
            || !pairs
                .iter()
                .any(|pair| pair.reply.sent.is_some_and(|at| at > last))
        {
            return;
        }
        let selected = pairs.into_iter().map(|pair| pair.id).collect();
        if let Err(e) = self.start_sleep(ctx, plan.clone(), selected, true) {
            self.learning.status = e.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dots_go_once_suggestions_are_stopped() {
        let plan = Plan {
            folders: vec![],
            provider: Provider::Claude,
            model: "haiku".into(),
            source: None,
            freehand: false,
        };
        let learning = Learning {
            job: Some(Job {
                plan,
                selected: Default::default(),
                versions: [0; 2],
                automatic: false,
                cancel: Default::default(),
                rx: mpsc::channel().1,
            }),
            ..Default::default()
        };
        let ctx = Context::default();
        crate::ui::configure(&ctx);
        // Whether it moves, and where the words are.
        let look = |time: f64| {
            let mut look = (false, 0.);
            for time in [time, time + 0.4] {
                let input = egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| learning.stop_button(ui));
                });
                look.0 = false;
                for shape in out.shapes {
                    match shape.shape {
                        egui::Shape::Mesh(m) if m.vertices.len() == 64 => look.0 = true,
                        egui::Shape::Text(t) if t.galley.text().starts_with("Suggesting") => {
                            look.1 = t.pos.x;
                        }
                        _ => {}
                    }
                }
            }
            look
        };
        let (moves, x) = look(0.);
        assert!(moves && x > 0.);
        learning.stop();
        assert_eq!(look(1.), (false, x));
    }
}
