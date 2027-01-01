//! Pushing the branch of a checkout: what would be sent, and what became of it.
use super::{leaks::Mark, *};
use crate::secrets::{Fine, Id};
use crate::workspace::push::{self, Done, Found, Look, Order, Plan, State, There, Want};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// When to ask the server again after a push that did not end well, in seconds.
const LATER: [u64; 3] = [10, 60, 300];
const LISTED: usize = 100;
const MOVED: &str = "Someone changed the branch on the server meanwhile. initd cannot tell whether \
                     your commits arrived.";

enum Ask {
    Refresh,
    Request(request::Ask),
    Push(Box<Order>),
    Fine(Id),
}

struct Said {
    good: bool,
    title: String,
    report: String,
    /// What the server offered, such as the form for a pull request.
    links: Vec<String>,
}

/// The push of one checkout. It outlives the view.
#[derive(Default)]
pub(in crate::ui) struct Push {
    want: Want,
    look: Option<Reply<Look>>,
    asking: Option<(Task<Look>, Arc<AtomicBool>)>,
    /// The person agreed to push what is shown to the server's default branch.
    straight: bool,
    /// Stops the push that runs now.
    stop: Option<Arc<AtomicBool>>,
    held: Option<Found>,
    said: Option<Said>,
    pub(super) request: request::Section,
    /// A push that may still arrive, and when to look.
    later: Option<(Plan, VecDeque<Instant>)>,
}

impl Push {
    #[cfg(test)]
    pub(in crate::ui) fn begun() -> Self {
        Self {
            stop: Some(Default::default()),
            ..Default::default()
        }
    }
    pub(in crate::ui) fn running(&self) -> bool {
        self.stop.is_some()
    }
    #[cfg(all(test, unix))]
    pub(in crate::ui) fn look_again(&mut self, ctx: &Context, root: &Path) {
        self.ask(ctx, root);
    }
    /// Whether the look for a pull request has ended.
    #[cfg(all(test, unix))]
    pub(in crate::ui) fn answered(&self) -> bool {
        self.request.answered()
    }
    /// Whether a pull request is being created. That cannot be stopped halfway.
    pub(in crate::ui) fn asking_host(&self) -> bool {
        self.request.making()
    }
    pub(in crate::ui) fn stop(&self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Release);
        }
    }
    #[cfg(test)]
    pub(in crate::ui) fn asks(&self) -> bool {
        self.asking.is_some()
    }
    #[cfg(all(test, unix))]
    pub(in crate::ui) fn hurry(&mut self) {
        let (_, times) = self.later.as_mut().unwrap();
        times[0] = Instant::now();
    }
    /// A question that nobody waits for any more.
    pub(in crate::ui) fn leave(&mut self) {
        if let Some((_, stop)) = self.asking.take() {
            stop.store(true, Ordering::Release);
        }
    }
    pub(super) fn forget(&mut self, id: Id) {
        self.held.take_if(|found| !found.forget(id));
        self.request.no_secret(id);
    }
    pub(super) fn plan(&self) -> Option<&Plan> {
        match &self.look {
            Some(Ok(Look::Ready(plan))) => Some(plan),
            _ => None,
        }
    }
    /// What the server printed after the last push.
    pub(super) fn links(&self) -> Vec<String> {
        self.said
            .as_ref()
            .map(|said| said.links.clone())
            .unwrap_or_default()
    }
    fn ask(&mut self, ctx: &Context, root: &Path) {
        self.leave();
        // Nobody has seen the answer yet, so nobody agreed to it.
        self.straight = false;
        let stop = Arc::new(AtomicBool::new(false));
        let (root, want, flag) = (root.to_owned(), self.want.clone(), stop.clone());
        let task = Task::start(ctx, move || push::look(&root, &want, &flag));
        self.asking = Some((task, stop));
    }
    fn say(&mut self, good: bool, title: impl Into<String>, report: String) {
        self.said = Some(Said {
            good,
            title: title.into(),
            report,
            links: vec![],
        });
    }

    fn show(&mut self, ui: &mut Ui, root: &Path, off: Option<&str>) -> Option<Ask> {
        if let Some(look) = self.asking.as_ref().and_then(|(task, _)| task.poll()) {
            self.asking = None;
            self.look = Some(look);
        }
        let mut ask = None;
        let side = egui::Layout::right_to_left(egui::Align::Center);
        let name = file_name(root);
        let (place, address) = match &self.look {
            Some(Ok(Look::Ready(p))) => (
                format!("{name}   ·   {} → {}", p.branch, p.place()),
                p.address.as_str(),
            ),
            _ => (name, ""),
        };
        ui.horizontal(|ui| {
            ui.with_layout(side, |ui| {
                let idle = self.asking.is_none() && !self.running() && !self.request.making();
                ui.add_enabled_ui(idle, |ui| {
                    if Icon::Refresh
                        .button(ui, 26., false, "Ask the server again")
                        .clicked()
                    {
                        ask = Some(Ask::Refresh);
                    }
                });
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&place).color(colors().fg)).truncate())
                        .on_hover_text(format!("{place}\n{}", root.display()));
                });
            });
        });
        if !address.is_empty() {
            ui.add(egui::Label::new(label(address)).truncate())
                .on_hover_text(address);
        }
        ui.separator();
        // It counts only for the commits and the place that were checked.
        let held = match &self.look {
            Some(Ok(Look::Ready(plan))) => self.held.as_ref().filter(|f| f.is_for(plan)),
            _ => None,
        };
        // The list and a report share the room that the window leaves.
        let room = ui.ctx().content_rect().height() - 385.;
        let reports = self
            .said
            .as_ref()
            .is_some_and(|said| !said.report.is_empty());
        let part = if reports || held.is_some() { 0.4 } else { 1. };
        let list = (room * part).clamp(60., 230.);
        let most = (room * 0.6).clamp(80., 230.);
        let mut choice = None;
        match &self.look {
            None if self.asking.is_none() => ask = Some(Ask::Refresh),
            None => {
                dots::line(ui, Sign::Load, label("Asking the server what it has…"));
            }
            Some(Err(why)) => {
                ui.colored_label(colors().warn, "Nothing can be pushed now");
                report(ui, ("push look", root), why, most);
            }
            Some(Ok(Look::Remotes(branch, remotes))) => {
                ui.label("Git does not say where this branch goes. Choose a remote.");
                ui.horizontal_wrapped(|ui| {
                    for remote in remotes {
                        if ui.button(push::named(remote)).clicked() {
                            choice = Some(Want {
                                remote: Some(remote.clone()),
                                ..self.want.on(branch)
                            });
                        }
                    }
                });
            }
            Some(Ok(Look::Names(there, here))) => {
                ui.label(format!("{here} follows {there} on the server."));
                ui.horizontal_wrapped(|ui| {
                    for (name, text) in [
                        (there, format!("Update {there}")),
                        (here, format!("Push as {here}")),
                    ] {
                        if ui.button(text).clicked() {
                            choice = Some(Want {
                                name: Some(name.clone()),
                                ..self.want.on(here)
                            });
                        }
                    }
                });
            }
            Some(Ok(Look::Ready(plan))) => {
                let commits = |n| model::count(n, "commit");
                let n = plan.commits.len();
                match plan.state {
                    State::New if plan.first => {
                        ui.label("The server is empty. This becomes its first branch.");
                    }
                    State::New if n == 0 => {
                        ui.label(format!("New branch on {}, no new commits", plan.remote));
                    }
                    State::New => {
                        ui.label(format!(
                            "New branch on {}   ·   {}",
                            plan.remote,
                            commits(n)
                        ));
                    }
                    State::Ahead => {
                        ui.label(format!("{} on {}", commits(n), plan.branch));
                    }
                    State::Same => {
                        ui.colored_label(colors().good, "Everything is on the server.");
                    }
                    State::Behind => {
                        ui.colored_label(
                            colors().warn,
                            "The server has commits that this branch does not have.",
                        );
                        ui.label(label(
                            "Pull or merge them in a terminal, or ask an agent to. If you changed \
                             commits that were already pushed, push in a terminal. initd never \
                             replaces commits on the server.",
                        ));
                    }
                }
                if plan.old > 0 && matches!(plan.state, State::New | State::Ahead) {
                    ui.label(label(format!(
                        "{} of them {} on the server at the last fetch, and it has changed since. \
                         Run git fetch {} in a terminal, then look again.",
                        plan.old,
                        if plan.old == 1 { "was" } else { "were" },
                        // Alone it can ask another remote than the one for a push.
                        plan.remote
                    )));
                }
                if matches!(plan.state, State::New | State::Ahead) && n > 0 {
                    ScrollArea::vertical()
                        .id_salt(("push commits", root))
                        .max_height(list)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.;
                            for (id, subject) in plan.commits.iter().take(LISTED) {
                                ui.horizontal(|ui| {
                                    let id = RichText::new(&id[..7]).monospace().size(11.5);
                                    ui.label(id.color(colors().faint));
                                    ui.add(egui::Label::new(subject).truncate())
                                        .on_hover_text(subject);
                                });
                            }
                            if n > LISTED {
                                ui.label(label(format!("and {} more", n - LISTED)));
                            }
                        });
                }
                if plan.left > 0 && plan.state != State::Behind {
                    let files = model::count(plan.left, "changed file");
                    let verb = if plan.left == 1 { "stays" } else { "stay" };
                    ui.label(label(format!("{files} {verb} here, not committed.")));
                }
            }
        }
        if let Some(want) = choice {
            self.want = want;
            self.look = None;
            return Some(Ask::Refresh);
        }
        if let Some(found) = held {
            ui.add_space(4.);
            if !found.report.leaks.is_empty() {
                ui.colored_label(
                    colors().warn,
                    "Not pushed. This looks like a key or password",
                );
            }
            let mark = leaks::show(ui, ("push held", root), &found.report, true, most);
            if let Some(Mark::Fine(id)) = mark {
                ask = Some(Ask::Fine(id));
            }
        }
        if let Some(said) = &self.said {
            ui.add_space(4.);
            let ink = if said.good {
                colors().good
            } else {
                colors().warn
            };
            ui.colored_label(ink, &said.title);
            if !said.links.is_empty() {
                ui.label(label("The server offers this page:"));
            }
            for link in &said.links {
                // The whole address, because it is the server's choice and not initd's.
                ui.add(egui::Hyperlink::from_label_and_url(link, link).open_in_new_tab(true));
            }
            if said.good && !said.report.is_empty() {
                egui::CollapsingHeader::new(label("Git’s report"))
                    .id_salt(("push report", root))
                    .show(ui, |ui| report(ui, ("push said", root), &said.report, most));
            } else if !said.report.is_empty() {
                report(ui, ("push said", root), &said.report, most);
            }
        }
        let state = self.plan().map(|plan| plan.state);
        if self.running() || matches!(state, Some(State::New | State::Ahead)) {
            ask = self.button(ui, root, off).or(ask);
        }
        // Its answer comes later, and nothing above it may move then.
        if let Some(Ok(Look::Ready(plan))) = &self.look
            && !self.running()
            && request::fits(plan)
            && self.asking.is_none()
        {
            let next = self.request.show(ui, plan, state == Some(State::Same));
            ask = ask.or(next.map(Ask::Request));
        }
        ask
    }

    fn button(&mut self, ui: &mut Ui, root: &Path, off: Option<&str>) -> Option<Ask> {
        let Some(Ok(Look::Ready(plan))) = &self.look else {
            return None;
        };
        let held = self.held.as_ref().filter(|found| found.is_for(plan));
        let side = egui::Layout::right_to_left(egui::Align::Center);
        let mut ask = None;
        ui.separator();
        if !push::CHECKED {
            ui.colored_label(colors().warn, "Not checked for keys and passwords");
        }
        if plan.main {
            let text = format!("Push straight to {}", plan.name);
            ui.add_enabled(
                self.stop.is_none() && self.asking.is_none(),
                egui::Checkbox::new(&mut self.straight, text),
            );
        }
        ui.horizontal(|ui| {
            ui.with_layout(side, |ui| {
                let stopping = self.stop.as_ref().map(|stop| stop.load(Ordering::Acquire));
                let missing = if stopping.is_some() {
                    Some("A push is running.")
                } else if off.is_some() {
                    off
                } else if self.asking.is_some() {
                    Some("Asking the server first.")
                } else if plan.main && !self.straight {
                    Some("Tick the box first.")
                } else {
                    None
                };
                let text = match plan.commits.len() {
                    _ if held.is_some() => "Push anyway".into(),
                    0 => "Push the branch".into(),
                    n => format!("Push {}", model::count(n, "commit")),
                };
                let button = if held.is_some() {
                    danger(&text)
                } else {
                    primary(&text)
                };
                let button = ui
                    .add_enabled(missing.is_none(), button)
                    .on_disabled_hover_text(missing.unwrap_or_default());
                // The check can answer before the second click of a double-click.
                if button.clicked() && !(held.is_some() && repeated(ui)) {
                    ask = Some(Ask::Push(Box::new(Order {
                        root: root.to_owned(),
                        plan: (**plan).clone(),
                        straight: self.straight,
                        anyway: held.cloned(),
                        fine: Fine::default(),
                    })));
                }
                let (text, ink) = if let Some(stopping) = stopping {
                    if ui
                        .add_enabled(!stopping, egui::Button::new("Stop"))
                        .clicked()
                    {
                        self.stop();
                    }
                    let text = if stopping {
                        "Stopping…"
                    } else {
                        "Pushing…"
                    };
                    (text.to_owned(), colors().muted)
                } else if let Some(off) = off {
                    (off.to_owned(), colors().warn)
                } else if self.asking.is_some() {
                    ("Asking the server…".into(), colors().muted)
                } else {
                    (
                        format!("To {} on {}", plan.name, plan.remote),
                        colors().muted,
                    )
                };
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if let Some(stopping) = stopping {
                        dots::show(ui, (!stopping).then_some(Sign::Work));
                    } else if self.asking.is_some() {
                        dots::show(ui, Sign::Load);
                    }
                    ui.add(egui::Label::new(label(&text).color(ink)).truncate())
                        .on_hover_text(text);
                });
            });
        });
        ask
    }
}

pub(super) fn report(ui: &mut Ui, id: (&str, &Path), text: &str, most: f32) {
    inset().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ScrollArea::vertical()
            .id_salt(id)
            .max_height(most)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let text = RichText::new(text).monospace().size(12.);
                caret::wrapped(ui, text);
            });
    });
}

impl App {
    /// The view for one repository. Only now is its server asked.
    pub(in crate::ui) fn open_push(&mut self, ctx: &Context, root: PathBuf) {
        if !push::offered() {
            return;
        }
        if self.moving_in(std::slice::from_ref(&root)) {
            self.notice = "Wait until the files of this chat have moved.".into();
            return;
        }
        let push = self.pushes.entry(root.clone()).or_default();
        if !push.running() {
            push.look = None;
            push.request.again();
            push.ask(ctx, &root);
        }
        self.review = None;
        self.pushing = Some(root);
        self.dialog = Dialog::Push;
    }

    pub(in crate::ui) fn close_push(&mut self) {
        let root = self.pushing.take();
        if let Some(push) = root.and_then(|root| self.pushes.get_mut(&root)) {
            push.leave();
            push.request.leave();
            // It has been read. What went wrong stays until the next try.
            push.said.take_if(|said| said.good);
        }
    }

    pub(in crate::ui) fn push_view(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(root) = self.pushing.clone() else {
            return;
        };
        let off = self.held_up(&root);
        let push = self.pushes.entry(root.clone()).or_default();
        match push.show(ui, &root, off.as_deref()) {
            Some(Ask::Refresh) => {
                push.said = None;
                push.held = None;
                push.request.forget();
                push.ask(ctx, &root);
            }
            Some(Ask::Push(mut order)) => {
                order.fine = Fine::load(&self.store.dir);
                let stop = Arc::new(AtomicBool::new(false));
                push.stop = Some(stop.clone());
                push.said = None;
                push.held = None;
                push.later = None;
                self.background(ctx, move || {
                    let result = push::push(&order, &stop).map_err(|e| format!("{e:#}"));
                    Message::Pushed(order, result)
                });
            }
            Some(Ask::Fine(id)) => self.not_secret(id),
            Some(Ask::Request(ask)) => self.request(ctx, root, ask),
            None => {}
        }
    }

    pub(in crate::ui) fn pushed(&mut self, ctx: &Context, order: Box<Order>, result: Reply<Done>) {
        let shown = self.dialog == Dialog::Push && self.pushing.as_ref() == Some(&order.root);
        let plan = order.plan;
        let push = self.pushes.entry(order.root.clone()).or_default();
        push.stop = None;
        // One tick is for one press.
        push.straight = false;
        let there = plan.place();
        let mut wait = false;
        match result {
            Ok(Done::Pushed {
                report,
                links,
                broken,
            }) => {
                let what = match plan.commits.len() {
                    0 => "the branch".into(),
                    n => model::count(n, "commit"),
                };
                let mut title = format!("Pushed {what} to {there}.");
                if broken {
                    title += " The connection broke, but the server has everything.";
                }
                push.say(true, title, report);
                push.said.as_mut().unwrap().links = links;
            }
            Ok(Done::Changed(look)) => {
                push.look = Some(Ok(look));
                let title = "Something is new since you looked. Check it, then push again.";
                push.say(false, title, String::new());
            }
            Ok(Done::Held(found)) => push.held = Some(found),
            Ok(Done::Refused(report)) => push.say(false, "The server refused the push", report),
            Ok(Done::Missing(report)) => {
                let title = "Not on the server yet. It may still arrive.";
                push.say(false, title, report);
                wait = true;
            }
            Ok(Done::Moved(report)) => push.say(false, MOVED, report),
            Ok(Done::Unknown(report)) => {
                let title = "The server does not answer. initd does not know whether it arrived.";
                push.say(false, title, report);
                wait = true;
            }
            Err(why) => push.say(false, "Nothing was pushed", why),
        }
        if wait {
            let now = Instant::now();
            let times = LATER.map(|seconds| now + Duration::from_secs(seconds));
            push.later = Some((plan, times.into()));
        }
        let good = push.said.as_ref().is_some_and(|said| said.good);
        if good && shown {
            push.ask(ctx, &order.root);
        }
        if !shown {
            let name = file_name(&order.root);
            self.notice = match &push.said {
                Some(said) if said.good => said.title.clone(),
                Some(said) => format!("{name}: {} Open Push to see more.", sentence(&said.title)),
                None => format!("The push of {name} waits. Open Push to see why."),
            };
        }
        self.refresh(ctx, self.desk.active);
    }

    /// Ask again whether a push arrived that did not end well.
    pub(in crate::ui) fn check_pushes(&mut self, ctx: &Context) {
        let now = Instant::now();
        let mut due = vec![];
        for (root, push) in &mut self.pushes {
            let Some((plan, times)) = &mut push.later else {
                continue;
            };
            if times.front().is_some_and(|time| *time <= now) {
                times.pop_front();
                due.push((root.clone(), plan.clone(), times.is_empty()));
            }
            if let Some(next) = times.front() {
                ctx.request_repaint_after(next.saturating_duration_since(now));
            }
        }
        for (root, plan, last) in due {
            self.background(ctx, move || {
                let landed = push::landed(&root, &plan);
                Message::Landed(root, Box::new(plan), landed, last)
            });
        }
    }

    pub(in crate::ui) fn landed(
        &mut self,
        ctx: &Context,
        root: PathBuf,
        plan: Box<Plan>,
        landed: There,
        last: bool,
    ) {
        let shown = self.dialog == Dialog::Push && self.pushing.as_ref() == Some(&root);
        let push = self.pushes.entry(root.clone()).or_default();
        // Another push has begun since then, and that one speaks for itself.
        let waits = push
            .later
            .as_ref()
            .is_some_and(|(p, _)| p.head == plan.head);
        if !waits || push.running() {
            return;
        }
        let there = plan.place();
        if landed == There::Yes {
            push.later = None;
            push.say(true, format!("The push arrived at {there}."), String::new());
            if shown {
                push.ask(ctx, &root);
            } else {
                self.notice = format!("The push of {} arrived at {there}.", file_name(&root));
            }
            self.refresh(ctx, self.desk.active);
        } else if landed == There::Moved {
            push.later = None;
            if let Some(said) = &mut push.said {
                said.title = MOVED.into();
            }
            if !shown {
                self.notice = format!("{}: {MOVED}", file_name(&root));
            }
        } else if last {
            push.later = None;
            if let Some(said) = &mut push.said {
                said.title = match landed {
                    There::No => "Not on the server after 5 minutes.",
                    _ => "initd does not know whether your commits arrived.",
                }
                .into();
            }
        }
    }

    /// What Git does now in one of these folders. Agents wait for it.
    pub(in crate::ui) fn git_work(&self, folders: &[PathBuf]) -> Option<&'static str> {
        let here = |root: &PathBuf| folders.iter().any(|f| trees::overlap(f, root));
        if self.moving_in(folders) {
            return Some("move");
        }
        let mut commits = self.drafts.iter().filter(|(_, d)| d.running());
        let mut pushes = self.pushes.iter().filter(|(_, p)| p.running());
        if commits.any(|(root, _)| here(root)) {
            Some("commit")
        } else {
            pushes.any(|(root, _)| here(root)).then_some("push")
        }
    }

    /// Why nothing may be changed in these folders now.
    pub(super) fn busy_here(&self, roots: &[PathBuf]) -> Option<String> {
        if let Some(who) = self.worker(roots) {
            Some(who)
        } else if let Some(work) = self.git_work(roots) {
            Some(format!("Off while a {work} runs in this folder."))
        } else {
            let why = "Off while a worktree is being changed.";
            self.trees.busy.then(|| why.into())
        }
    }
    /// The same for a commit or a push, which also wait for files that are put back.
    pub(in crate::ui) fn held_up(&self, root: &PathBuf) -> Option<String> {
        let roots = std::slice::from_ref(root);
        let undoing = "Off while files are put back in this folder.";
        let undoing = self.undoing(roots).then(|| undoing.into());
        self.busy_here(roots).or(undoing)
    }
}

fn sentence(text: &str) -> String {
    let end = if text.ends_with('.') { "" } else { "." };
    format!("{text}{end}")
}
