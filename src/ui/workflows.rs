use super::*;
use crate::{
    model::Session,
    workflow::{self, Controller, Flow, Plan, Policy, State},
};

#[derive(Default)]
pub(super) struct Board {
    pub open: bool,
    pub controller: Option<Controller>,
    plan: Plan,
    paths: String,
    preview: String,
    preparing: Option<Receiver<Result<(Flow, String)>>>,
    prepared: Option<Flow>,
    selection: String,
    consent: bool,
    transfer: bool,
    history: bool,
    error: String,
    hold: bool,
}
impl Board {
    pub fn set_lead(&mut self, p: Provider) {
        if self.controller.is_none() && self.plan.lead != p {
            self.plan.lead = p;
            self.plan.target = workflow::other(p);
            self.preview.clear();
            self.consent = false;
        }
    }
    pub fn busy(&self) -> bool {
        self.controller.as_ref().is_some_and(Controller::busy)
    }
    pub fn active(&self) -> bool {
        self.controller.as_ref().is_some_and(Controller::active)
    }
}
pub(super) fn restore(store: &Store, desk: &Desk) -> HashMap<usize, Board> {
    let mut boards = HashMap::new();
    for (i, s) in desk.sessions.iter().enumerate() {
        let mut board = Board::default();
        match Controller::load(&store.dir, s) {
            Ok(Some(c)) => board.controller = Some(c),
            Err(e) => board.error = format!("Cannot recover workflow · {e:#}"),
            Ok(None) => continue,
        }
        boards.insert(i, board);
    }
    boards
}

impl App {
    fn workflow_dirty(&self, i: usize) -> bool {
        let roots = &self.desk.sessions[i].folders;
        self.explorer.values().any(|e| {
            e.docs
                .iter()
                .any(|d| d.dirty() && roots.iter().any(|root| d.path.starts_with(root)))
        })
    }
    pub(super) fn pump_workflows(&mut self, ctx: &Context) {
        let mut published = vec![];
        for i in self.workflows.keys().copied().collect::<Vec<_>>() {
            let dirty = self.workflow_dirty(i);
            let Some(board) = self.workflows.get_mut(&i) else {
                continue;
            };
            let Some(c) = board.controller.as_mut() else {
                continue;
            };
            let s = &mut self.desk.sessions[i];
            if let Err(e) = c.tick(
                &self.setup.info,
                ctx,
                dirty,
                board.hold || self.dialog == Dialog::Closing,
            ) {
                board.error = format!("{e:#}");
            }
            let f = &c.flow;
            if !f.published && f.tasks[0].state == State::Completed {
                let footer = format!("Workflow {}", f.id);
                if !s.history.iter().any(|e| e.body.ends_with(&footer)) {
                    let revision = f
                        .latest_review
                        .and_then(|n| f.tasks[n].revision.as_deref())
                        .map_or(String::new(), |r| format!("\nReviewed revision · {r}"));
                    let body = format!("{}{revision}\n\n{footer}", f.tasks[0].reply);
                    s.history.push(Entry::output(f.plan.lead.name(), body));
                }
                published.push(i);
            }
        }
        if !published.is_empty() && self.save_now() {
            for i in published {
                if let Some(c) = self
                    .workflows
                    .get_mut(&i)
                    .and_then(|b| b.controller.as_mut())
                {
                    c.flow.published = true;
                    if let Err(e) = c.persist() {
                        self.notice = e.to_string();
                    }
                }
                self.refresh(ctx, i);
            }
        }
    }
    pub(super) fn workflow_bar(&mut self, ui: &mut Ui) {
        let i = self.desk.active;
        let s = self.desk.session();
        if s.folders.is_empty() {
            return;
        }
        let board = self.workflows.entry(i).or_default();
        if board.controller.is_none() && board.error.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let title = board.controller.as_ref().map_or_else(
                || "Workflow recovery".to_string(),
                |c| {
                    let f = &c.flow;
                    let status = if !f.paused.is_empty() || !board.error.is_empty() {
                        " · paused"
                    } else if c.questions.values().any(|v| !v.is_empty()) {
                        " · needs you"
                    } else {
                        ""
                    };
                    format!(
                        "{:?} · {} lead · {:?} · {}/{} turns{status}",
                        f.plan.policy,
                        f.plan.lead.name(),
                        f.tasks[0].state,
                        f.turns,
                        f.plan.turns
                    )
                },
            );
            if ui.small_button(title).clicked() {
                board.open = true;
            }
            if let Some(c) = board.controller.as_mut()
                && c.active()
                && ui.small_button("Stop workflow").clicked()
                && let Err(e) = c.stop(0)
            {
                board.error = e.to_string();
            }
        });
    }
    pub(super) fn workflow_window(&mut self, ctx: &Context) {
        let i = self.desk.active;
        if !self.workflows.get(&i).is_some_and(|b| b.open) {
            return;
        }
        let dirty = self.workflow_dirty(i);
        let overlaps = self.workflows.iter().any(|(&n, b)| {
            n != i
                && b.active()
                && self.desk.sessions[n].folders.iter().any(|r| {
                    self.desk
                        .session()
                        .folders
                        .iter()
                        .any(|p| r.starts_with(p) || p.starts_with(r))
                })
        });
        let busy = overlaps || self.session_jobs(i).next().is_some();
        let mut board = self.workflows.remove(&i).unwrap();
        let mut open = true;
        egui::Window::new("Local workflow")
            .id(egui::Id::new(("workflow", i)))
            .open(&mut open)
            .default_width(565.)
            .default_height(530.)
            .vscroll(true)
            .show(ctx, |ui| {
                if dirty {
                    ui.colored_label(
                        colors().warn,
                        "Unsaved project buffers. Save or discard before sharing or applying.",
                    );
                }
                if !board.error.is_empty() {
                    ui.colored_label(colors().warn, &board.error);
                }
                let result = if board.controller.is_some() {
                    inspect(ui, &mut board, self.desk.session(), &self.setup.info, dirty)
                } else {
                    configure_plan(
                        ui,
                        &mut board,
                        self.desk.session(),
                        self.desk.skills.order(self.desk.session()),
                        &self.setup.info,
                        dirty || busy || self.documents.pending(self.desk.session()),
                    )
                    .and_then(|flow| {
                        if let Some(flow) = flow {
                            flow.check(&self.setup.info)?;
                            ensure!(self.save_now(), "Save the session first");
                            let path = Controller::path(&self.store.dir, &flow.session);
                            let c = Controller::create(path, flow)?;
                            self.desk.session_mut().note(
                                format!(
                                    "Started {:?} · {} lead\n{}",
                                    c.flow.plan.policy,
                                    c.flow.plan.lead.name(),
                                    c.flow.objective
                                ),
                                false,
                            );
                            self.changed(ctx);
                            board.controller = Some(c);
                            board.preview.clear();
                            board.error.clear();
                            ctx.request_repaint();
                        }
                        Ok(())
                    })
                };
                if let Err(e) = result {
                    board.error = format!("{e:#}");
                }
            });
        board.open = open;
        self.workflows.insert(i, board);
    }
}
fn choose(ui: &mut Ui, title: &str, p: &mut Provider) {
    ui.horizontal_wrapped(|ui| {
        ui.label(title);
        for provider in BOTH {
            ui.selectable_value(p, provider, provider.name());
        }
    });
}

fn configure_plan(
    ui: &mut Ui,
    b: &mut Board,
    s: &Session,
    snapshot: model::Order,
    info: &[Installation; 2],
    busy: bool,
) -> Result<Option<Flow>> {
    let p = &mut b.plan;
    ui.label("Use the current text draft as the objective. Your draft and queue stay separate.");
    ui.group(|ui| {
        ui.label(&s.draft.text);
    });
    choose(ui, "Lead", &mut p.lead);
    ui.horizontal_wrapped(|ui| {
        for (policy, title) in [
            (Policy::Delegate, "Delegate"),
            (Policy::Review, "Request review"),
            (Policy::Council, "Council"),
            (Policy::Collaborate, "Collaborate"),
            (Policy::Swarm, "Swarm"),
        ] {
            ui.selectable_value(&mut p.policy, policy, title);
        }
    });
    if matches!(p.policy, Policy::Collaborate | Policy::Swarm) {
        ui.label("Lead provider proposes a design. The other provider tests the assumptions. The lead synthesizes both reports.");
        p.target = workflow::other(p.lead);
    } else {
        choose(ui, "Managed worker", &mut p.target);
        ui.label(match p.policy{
 Policy::Council=>"Fresh independent verdict after edits. Concerns go back for verification and another review.",
 Policy::Review=>"Independent review of saved edits. The lead verifies the reported issues.",
 _=>"A focused assignment. The lead keeps responsibility."});
    }
    for provider in BOTH {
        let mut order = snapshot.clone();
        order.route = Route::Single(provider);
        if provider != p.lead {
            order.profiles[provider as usize].steering.clear();
        }
        ui.label(order.describe());
    }
    for (n, path) in s.folders.iter().enumerate() {
        ui.monospace(format!("{}  {}", n + 1, path.display()));
    }
    ui.label(
        "Shared text files, one relative path per line. With multiple folders use 1/src/file.rs.",
    );
    ui.add(
        TextEdit::multiline(&mut b.paths)
            .desired_rows(3)
            .desired_width(f32::INFINITY),
    );
    p.paths = b
        .paths
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('\\', "/"))
        .collect();
    for (label, text) in [
        ("Worker brief", &mut p.brief),
        ("Constraints", &mut p.constraints),
        ("Acceptance criteria", &mut p.criteria),
    ] {
        ui.label(label);
        ui.add(
            TextEdit::multiline(text)
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
    }
    ui.checkbox(
        &mut p.copies,
        "Allow implementation in isolated copies of the listed files. I review changes before applying.",
    );
    ui.label("The lead uses the displayed folder permissions. Paths guide lead edits. Read-only workers receive saved evidence in an empty folder. Both providers can receive assignments.");
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::DragValue::new(&mut p.turns)
                .range(3..=40)
                .suffix(" total turns"),
        );
        ui.add(
            egui::DragValue::new(&mut p.minutes)
                .range(1..=240)
                .suffix(" min"),
        );
        ui.add(
            egui::DragValue::new(&mut p.rounds)
                .range(1..=6)
                .suffix(" reviews"),
        );
        ui.add(
            egui::DragValue::new(&mut p.workers)
                .range(1..=6)
                .suffix(" workers"),
        );
        ui.add(
            egui::DragValue::new(&mut p.depth)
                .range(1..=4)
                .suffix(" levels"),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::DragValue::new(&mut p.reserve_usd)
                .range(0.01..=1000.)
                .speed(0.1)
                .prefix("$")
                .suffix(" estimate per turn"),
        );
        ui.add(
            egui::DragValue::new(&mut p.budget_usd)
                .range(0.01..=10000.)
                .speed(0.1)
                .prefix("$")
                .suffix(" estimated limit"),
        );
    });
    ui.label("Each launch may use your account. Native agent calls and actual charges inside a turn cannot be capped. Limits stop new managed launches.");
    let selection = serde_json::to_string(&(&p, &s.draft, &snapshot, &s.folders))?;
    if b.selection != selection {
        b.selection = selection;
        b.preparing = None;
        b.prepared = None;
        b.preview.clear();
        b.consent = false;
    }
    if let Some(rx) = &b.preparing {
        ui.label("Checking saved files and installed CLI capabilities…");
        match rx.try_recv() {
            Ok(result) => {
                b.preparing = None;
                let (flow, preview) = result?;
                b.prepared = Some(flow);
                b.preview = preview;
                b.error.clear();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                b.preparing = None;
                bail!("Preview interrupted")
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    } else if ui.button("Preview saved evidence").clicked() {
        b.preview.clear();
        b.consent = false;
        let flow = Flow::with_profiles(s, p.clone(), snapshot.profiles)?;
        let info = info.clone();
        let ctx = ui.ctx().clone();
        let (tx, rx) = mpsc::channel();
        b.preparing = Some(rx);
        thread::spawn(move || {
            let result = (|| -> Result<_> {
                flow.check(&info)?;
                for provider in BOTH {
                    workflow::harness::Harness::probe(&info[provider as usize].exe, provider)?;
                }
                let preview = flow.preview()?;
                Ok((flow, preview))
            })();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    if !b.preview.is_empty() {
        if let Some(flow) = &b.prepared {
            ui.collapsing("Initial instructions and assignments", |ui| {
                for (i, t) in flow.tasks.iter().enumerate() {
                    ui.strong(format!(
                        "{} · {:?} · {:?}",
                        t.owner.name(),
                        t.role,
                        t.access
                    ));
                    ui.label(&t.brief);
                    ui.label(flow.rules(i));
                }
            });
        }
        ScrollArea::vertical()
            .id_salt("preview")
            .max_height(190.)
            .show(ui, |ui| {
                ui.monospace(&b.preview);
            });
        ui.checkbox(
            &mut b.consent,
            "Share these files and subsequent saved revisions within these limits.",
        );
        if ui
            .add_enabled(!busy && b.consent, Button::new("Authorize and start"))
            .clicked()
        {
            let mut f = b.prepared.clone().context("Preview the current grant")?;
            f.started = workflow::now();
            return Ok(Some(f));
        }
    }
    if busy {
        ui.label("Wait for active work in these folders and save your buffers.");
    }
    Ok(None)
}

fn inspect(
    ui: &mut Ui,
    b: &mut Board,
    s: &Session,
    info: &[Installation; 2],
    dirty: bool,
) -> Result<()> {
    let c = b.controller.as_mut().unwrap();
    let f = &c.flow;
    ui.heading(format!("{:?} · {} lead", f.plan.policy, f.plan.lead.name()));
    ui.label(format!(
        "{} / {} launches · {}s · USD {:.2} reported · {:.2} estimated / {:.2}",
        f.turns,
        f.plan.turns,
        (if c.active() {
            workflow::now()
        } else {
            f.tasks.iter().map(|t| t.ended).max().unwrap_or_default()
        } - f.started)
            .max(0),
        f.spent,
        f.estimated,
        f.plan.budget_usd
    ));
    ui.label(&f.objective);
    if !f.paused.is_empty() {
        ui.colored_label(colors().warn, &f.paused);
    }
    if !c.fault.is_empty() {
        ui.colored_label(colors().warn, &c.fault);
    }
    ui.collapsing("Approved scope and settings", |ui| {
        ui.monospace(serde_json::to_string_pretty(&(&f.plan, &f.profiles)).unwrap_or_default());
    });
    if c.active() {
        if ui.small_button("Stop workflow").clicked() {
            c.stop(0)?;
        }
        ui.checkbox(&mut b.hold, "Hold new launches after current work");
        if ui.button("Hand off lead…").clicked() {
            b.transfer = true;
            b.hold = true;
        }
        if b.transfer {
            ui.checkbox(&mut b.history, "Include recent chat after the last clear");
            let (summary, history) = c.flow.preview_transfer(s, b.history)?;
            ui.monospace(summary);
            ui.collapsing("Retrievable history", |ui| {
                for (k, v) in history {
                    ui.label(k);
                    ui.monospace(v);
                }
            });
            let target = workflow::other(c.flow.plan.lead);
            if ui
                .add_enabled(
                    !c.busy() && !dirty,
                    Button::new(format!("Transfer to {} in a fresh thread", target.name())),
                )
                .clicked()
            {
                c.transfer(info, s, b.history)?;
                b.transfer = false;
                b.hold = false;
                b.error.clear();
            }
            if ui.small_button("Cancel transfer").clicked() {
                b.transfer = false;
                b.hold = false;
            }
        }
        if !c.flow.paused.is_empty() && !c.busy() {
            ui.label("Resume may repeat a paid turn or interrupted writes. Check the provider history, receipts and saved changes first. Discard keeps saved edits.");
            if ui
                .add_enabled(!dirty, Button::new("Resume and authorize retries"))
                .clicked()
            {
                c.resume(info)?;
                b.error.clear();
                b.hold = false;
            }
            if ui.button("Discard workflow").clicked() {
                c.stop(0)?;
            }
        }
    }
    for i in 0..c.flow.tasks.len() {
        let t = &c.flow.tasks[i];
        ui.separator();
        ui.label(format!(
            "{}{} · {} · {:?} · {:?}",
            "  ".repeat(t.depth),
            if i == 0 { "Lead" } else { "Managed" },
            t.owner.name(),
            t.role,
            t.state
        ));
        ui.label(format!(
            "{:?} · {} tokens · {}s · {}",
            t.access,
            t.tokens,
            if t.started == 0 {
                0
            } else {
                (if t.ended == 0 {
                    workflow::now()
                } else {
                    t.ended
                }) - t.started
            },
            t.reason
        ));
        if let Some(questions) = c.questions.get_mut(&i) {
            let count = questions.len();
            if let Some(q) = questions.first_mut()
                && let Some(reply) = ui
                    .push_id((i, q.id), |ui| {
                        chat::provider_request(ui, t.owner, q, count, ui.clip_rect().height() * 0.5)
                    })
                    .inner
            {
                questions.remove(0).respond(reply);
            }
        }
        for (id, (name, status)) in &t.native {
            ui.label(format!(
                "Native · {} · {name} · {status} · corrections via parent",
                t.owner.name()
            ));
            if model::agent_active(status)
                && let Some(target) = c.native_target(i, id)
                && ui.small_button(format!("Stop native {id}")).clicked()
            {
                c.stop_native(i, target.clone())?;
            }
        }
        if !t.reply.is_empty() {
            ui.collapsing(format!("Latest evidence · {}", i + 1), |ui| {
                ui.label(&t.reply);
            });
        }
        ui.collapsing(format!("Instructions and receipt · {}",i+1),|ui|{
 ui.label(&t.instructions);ui.monospace(format!("Task {} · parent {:?}\nAttempt {} · received {}\nThread {:?}\nFiles {:?}\nRevision {:?}",t.id,t.parent,t.attempt,t.received,t.thread,t.files,t.revision));
 for d in c.flow.deliveries.iter().filter(|d|d.task==t.id){ui.monospace(format!("{} → {} · {:?}",d.result,d.recipient,d.state));}
 });
        if let Some(review) = c.copies.get(&i) {
            for change in &review.changes {
                ui.label(&change.label);
                ui.monospace(&change.diff);
            }
            if ui
                .add_enabled(!dirty, Button::new("Apply checked copy"))
                .clicked()
            {
                c.accept(i, dirty)?;
                continue;
            }
        }
        if i > 0
            && !matches!(
                t.state,
                State::Completed | State::Cancelled | State::Stopping
            )
            && ui.small_button(format!("Stop subtree {}", i + 1)).clicked()
        {
            c.stop(i)?;
        }
    }
    if !c.active() && ui.button("Set up another workflow").clicked() {
        *b = Board {
            open: true,
            ..Default::default()
        };
    }
    Ok(())
}

#[cfg(all(test, any(windows, target_os = "macos")))]
#[test]
fn desktop_routes_reviews_and_parallel_workers_without_consuming_chat() -> Result<()> {
    for (lead, policy) in [
        (Provider::Claude, Policy::Delegate),
        (Provider::Claude, Policy::Swarm),
        (Provider::Codex, Policy::Collaborate),
        (Provider::Claude, Policy::Council),
        (Provider::Codex, Policy::Council),
    ] {
        let dir = tempfile::tempdir()?;
        let (store, mut desk) = Store::open(dir.path().join("store"))?;
        let project = dir.path().join("project");
        std::fs::create_dir(&project)?;
        std::fs::write(project.join("bounds.rs"), "before")?;
        let session = desk.session_mut();
        session.folders = model::folders(std::slice::from_ref(&project))?;
        session.draft.text = "Fix bounds".into();
        session.threads[0].id = Some("ordinary".into());
        let plan = Plan {
            lead,
            target: workflow::other(lead),
            policy,
            paths: vec!["bounds.rs".into()],
            workers: 2,
            ..Plan::default()
        };
        let flow = Flow::new(session, plan)?;
        let path = Controller::path(&store.dir, &session.id);
        let c = Controller::create(path, flow)?;
        session.draft.text = "my next draft".into();
        session.push(Pending {
            order: session.order.clone(),
            draft: Draft {
                text: "user queue".into(),
                ..Default::default()
            },
        })?;
        let mut app = App::new(store, desk);
        app.workflows.insert(
            0,
            Board {
                controller: Some(c),
                open: true,
                ..Default::default()
            },
        );
        app.setup.info = workflow::tests::fixtures();
        let ctx = Context::default();
        configure(&ctx);
        let start = Instant::now();
        let mut peak = 0;
        while app.workflows[&0].active() {
            app.pump_workflows(&ctx);
            let c = app.workflows[&0].controller.as_ref().unwrap();
            if policy == Policy::Council
                && c.flow.tasks[0].foreground
                && !project.join("release").exists()
            {
                assert_eq!(c.flow.tasks[1].state, State::Queued);
                std::fs::write(project.join("release"), "")?;
            }
            peak = peak.max(c.flow.tasks.iter().skip(1).filter(|j| j.active()).count());
            assert!(peak <= 2);
            assert!(
                c.flow.paused.is_empty() && start.elapsed().as_secs() < 30,
                "{:?}",
                c.flow.tasks.iter().map(|t| &t.reason).collect::<Vec<_>>()
            );
            let _ = ctx.run(Default::default(), |ctx| app.workflow_window(ctx));
            thread::sleep(Duration::from_millis(10));
        }
        app.pump_workflows(&ctx);
        let s = app.desk.session();
        assert_eq!(s.history.len(), 1);
        if policy == Policy::Council {
            assert!(
                s.history[0].body.contains("Checks passed")
                    && s.history[0].body.contains("Reviewed revision")
            );
        } else {
            assert!(s.history[0].body.contains("Combined the evidence"));
        }
        if policy == Policy::Delegate {
            let flow = &app.workflows[&0].controller.as_ref().unwrap().flow;
            assert_eq!(flow.tasks[0].owner, Provider::Claude);
            assert_eq!(flow.tasks.len(), 3);
            assert!(
                flow.tasks[1..]
                    .iter()
                    .all(|t| t.owner == Provider::Codex && t.state == State::Completed)
            );
        }
        assert_eq!(s.queue[0].draft.text, "user queue");
        assert_eq!(s.draft.text, "my next draft");
        assert_eq!(s.threads[0].id.as_deref(), Some("ordinary"));
        assert!(s.threads[1].id.is_none());
    }
    Ok(())
}
