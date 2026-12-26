//! The pull request of a pushed branch, below the push. What a host can do comes from its page, so
//! nothing here is for one host only.
use super::{leaks::Mark, *};
use crate::{
    secrets::{Fine, Id},
    workspace::{
        host::{self, Done, Found, KINDS, Kind, Look, Order, Page, Ready, State},
        push::{self, Plan, Spot},
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) enum Ask {
    /// Ask the host, or ask it again.
    Look,
    /// What the person said about a host name.
    Save(String, Option<Kind>, Option<String>),
    Create(Box<Order>),
    /// Open the form of the host in the browser.
    Form(Box<Order>),
    Fine(Id),
    Browse(String),
}

/// What the person typed for one branch. It stays until initd quits.
#[derive(Default)]
struct Form {
    branch: String,
    /// The name of the repository that the person chose.
    into: String,
    base: String,
    title: String,
    text: String,
    draft: bool,
    edits: bool,
    /// What initd filled in. A change of the person is never replaced.
    filled: [String; 3],
}
impl Form {
    fn fill(&mut self, branch: &str, page: &Page) {
        if self.branch != branch {
            *self = Self {
                branch: branch.into(),
                ..Self::default()
            };
        }
        let now = [&page.base, &page.title, &page.text].map(Clone::clone);
        let fields = [&mut self.base, &mut self.title, &mut self.text];
        for ((field, old), new) in fields.into_iter().zip(&self.filled).zip(&now) {
            if field == old {
                field.clone_from(new);
            }
        }
        self.filled = now;
    }
}

#[derive(Default)]
pub(super) struct Section {
    page: Option<Reply<Page>>,
    asking: Option<(Task<Page>, Arc<AtomicBool>)>,
    /// The branch and commit that the page is about.
    about: Option<Spot>,
    form: Form,
    /// The start of the pages, as the person types it.
    start: String,
    changing: bool,
    making: bool,
    held: Option<Found>,
    /// What went wrong, and why.
    said: Option<(String, String)>,
    /// The branch and commit that `said` and `held` are about.
    told: Option<Spot>,
}

impl Section {
    pub fn leave(&mut self) {
        if let Some((_, stop)) = self.asking.take() {
            stop.store(true, Ordering::Release);
            // Nobody saw an answer, so ask again next time.
            self.about = None;
        }
    }
    /// The next look asks the host again. What went wrong stays, because the person may not have
    /// seen it yet.
    pub fn again(&mut self) {
        if !self.making {
            self.leave();
            self.about = None;
        }
    }
    /// Whether the host is told to create one now, or the text for its form is checked.
    pub fn making(&self) -> bool {
        self.making
    }
    #[cfg(all(test, unix))]
    pub fn answered(&self) -> bool {
        self.page.is_some() && self.asking.is_none()
    }
    pub fn no_secret(&mut self, id: Id) {
        self.held.take_if(|found| !found.forget(id));
    }
    pub fn forget(&mut self) {
        self.said = None;
        self.held = None;
        self.again();
    }
    pub fn ask(&mut self, ctx: &Context, look: Look) {
        self.leave();
        self.about = Some(look.plan.spot());
        if self.told != self.about {
            self.held = None;
            self.said = None;
            self.told = self.about.clone();
        }
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let task = Task::start(ctx, move || host::look(&look, &flag));
        self.asking = Some((task, stop));
    }

    pub fn show(&mut self, ui: &mut Ui, plan: &Plan, pushed: bool) -> Option<Ask> {
        if let Some(page) = self.asking.as_ref().and_then(|(task, _)| task.poll()) {
            self.asking = None;
            if let Ok(page) = &page {
                self.form.fill(&plan.name, page);
                self.start = page.start.clone().unwrap_or_default();
            }
            self.page = Some(page);
        }
        if self.about != Some(plan.spot()) {
            self.page = None;
            return Some(Ask::Look);
        }
        let page = match &self.page {
            None => {
                ui.separator();
                dots::line(ui, Sign::Load, label("Looking for a pull request…"));
                return None;
            }
            Some(Err(why)) => {
                ui.separator();
                ui.colored_label(colors().warn, "initd could not look for a pull request");
                ship::report(ui, ("host look", Path::new("")), why, 90.);
                return None;
            }
            // A folder has no pages.
            Some(Ok(page)) if page.host.is_empty() => return None,
            Some(Ok(page)) => page,
        };
        ui.separator();
        let mut ask = None;
        let side = egui::Layout::right_to_left(egui::Align::Center);
        let choose = page.kind.is_none() || self.changing;
        ui.horizontal(|ui| {
            let kind = page.kind.map(|kind| match (kind, page.guess) {
                (kind, _) if !kind.has_form() => page.host.clone(),
                (kind, true) => format!("{} looks like {}", page.host, kind.name()),
                (kind, false) if page.account.is_empty() => {
                    format!("{} on {}", kind.name(), page.host)
                }
                (kind, false) => format!("{} on {} as {}", kind.name(), page.host, page.account),
            });
            ui.with_layout(side, |ui| {
                if page.kind.is_some() && !self.making {
                    let text = if self.changing { "Cancel" } else { "Change" };
                    if ui
                        .button(text)
                        .on_hover_text("Say what runs there")
                        .clicked()
                    {
                        self.changing = !self.changing;
                    }
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let text = match (choose, kind) {
                        (false, Some(kind)) => label(kind),
                        _ => RichText::new(format!("What runs on {}?", page.host)),
                    };
                    ui.add(egui::Label::new(text).truncate());
                });
            });
        });
        if choose {
            ui.horizontal_wrapped(|ui| {
                for kind in KINDS {
                    if ui.button(kind.name()).clicked() {
                        // Its pages can be somewhere else than the person said before.
                        let web = kind.has_form().then(String::new);
                        ask = Some(Ask::Save(page.host.clone(), Some(kind), web));
                    }
                }
            });
            if ask.is_some() {
                self.changing = false;
            }
            return ask;
        }
        let kind = page.kind?;
        if page.start.is_some() {
            ui.label(label("Where are its web pages?"));
            ui.horizontal(|ui| {
                ui.with_layout(side, |ui| {
                    let start = host::web_start(&self.start);
                    if ui
                        .add_enabled(start.is_some(), egui::Button::new("Use this address"))
                        .clicked()
                    {
                        ask = Some(Ask::Save(page.host.clone(), Some(kind), start));
                    }
                    let field = TextEdit::singleline(&mut self.start)
                        .hint_text("https://git.example.com")
                        .desired_width(f32::INFINITY);
                    art::field_name(&ui.add(field), "Web address of the host");
                });
            });
        }
        if let Some(found) = &page.found {
            let state = match found.state {
                State::Open => ("open", colors().good),
                State::Draft => ("draft", colors().muted),
                State::Merged => ("merged", colors().muted),
                State::Closed => ("closed", colors().muted),
            };
            let day = if found.open() {
                String::new()
            } else {
                format!(" on {}", found.day)
            };
            let number = kind.number(found.number);
            ui.horizontal(|ui| {
                ui.with_layout(side, |ui| {
                    let open = ui
                        .button(format!("Open {number}"))
                        .on_hover_text(&found.link);
                    if open.clicked() {
                        ask = Some(Ask::Browse(found.link.clone()));
                    }
                    ui.label(label(format!("{}{day}", state.0)).color(state.1));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let text = format!("{number}  {}", found.title);
                        ui.add(
                            egui::Label::new(RichText::new(&text).color(colors().fg)).truncate(),
                        )
                        .on_hover_text(text);
                    });
                });
            });
            let into = format!("Into {} of {}", found.base, found.into);
            ui.add(egui::Label::new(label(into)).truncate());
        }
        if let Some((title, why)) = &self.said {
            ui.colored_label(colors().warn, title);
            if !why.is_empty() {
                ship::report(ui, ("host said", Path::new("")), why, 110.);
            }
        }
        if let Some(why) = &page.trouble {
            ui.colored_label(
                colors().warn,
                format!("{} did not answer as expected", page.host),
            );
            ship::report(ui, ("host trouble", Path::new("")), why, 90.);
        }
        let done = page.found.as_ref().is_some_and(|found| {
            // An old one is over, unless it has everything already.
            found.open() || found.head == plan.head
        });
        if done || page.start.is_some() {
            return ask;
        }
        if !kind.has_form() {
            // Only the server can know such a page, and its link is above.
            if page.repo.web.is_empty() {
                ui.label(label("initd knows no page for this server."));
            } else if ui.button(format!("Open {}", page.host)).clicked() {
                ask = Some(Ask::Browse(page.repo.web.clone()));
            }
            return ask;
        }
        if !pushed {
            ui.label(label(format!("Push first to open a {}.", kind.noun())));
            return ask;
        }
        self.fields(ui, plan, kind).or(ask)
    }

    fn fields(&mut self, ui: &mut Ui, plan: &Plan, kind: Kind) -> Option<Ask> {
        let Some(Ok(page)) = &self.page else {
            return None;
        };
        let mut ask = None;
        let side = egui::Layout::right_to_left(egui::Align::Center);
        let tool = page.ready == Ready::Yes && page.trouble.is_none();
        let idle = !self.making && self.asking.is_none();
        let form = &mut self.form;
        let chosen = |name: &str| page.into.iter().find(|repo| repo.name == name);
        let first = page.into.first().unwrap_or(&page.repo);
        let mut into = chosen(&form.into).unwrap_or(first).clone();
        ui.add_enabled_ui(idle, |ui| {
            if page.into.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.label(label("Into"));
                    for repo in &page.into {
                        let on = *repo == into;
                        if ui.selectable_label(on, &repo.name).clicked() {
                            form.into.clone_from(&repo.name);
                            into = repo.clone();
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.with_layout(side, |ui| {
                    if tool {
                        ui.checkbox(&mut form.draft, "Draft");
                    }
                    let field = TextEdit::singleline(&mut form.base).desired_width(200.);
                    art::field_name(&ui.add(field), "Into which branch");
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let text = format!("{}  →", plan.name);
                        ui.add(egui::Label::new(label(&text)).truncate())
                            .on_hover_text(&plan.name);
                    });
                });
            });
            if tool || kind.takes_text() {
                let field = TextEdit::singleline(&mut form.title)
                    .hint_text("Title")
                    .desired_width(f32::INFINITY);
                art::field_name(&ui.add(field), "Title");
                ScrollArea::vertical()
                    .id_salt("request text")
                    .max_height(110.)
                    .show(ui, |ui| {
                        let id = ui.id().with("description");
                        let field = caret::multiline(ui, id, &mut form.text)
                            .hint_text("Description")
                            .desired_rows(4)
                            .desired_width(f32::INFINITY);
                        art::field_name(&ui.add(field), "Description");
                    });
            }
        });
        if tool && kind.shares_branch() && into != page.repo {
            let text = format!("Let maintainers of {} push to this branch", into.name);
            ui.add_enabled(idle, egui::Checkbox::new(&mut form.edits, text));
            if form.edits {
                let text = "Through workflows they may also reach the fork's secrets.";
                ui.colored_label(colors().warn, text);
            }
        }
        let held = self
            .held
            .as_ref()
            .filter(|f| f.is_for(&form.title, &form.text));
        if let Some(found) = held {
            ui.colored_label(colors().warn, "This looks like a key or password");
            let id = ("host held", Path::new(""));
            if let Some(Mark::Fine(id)) = leaks::show(ui, id, &found.report, false, 90.) {
                ask = Some(Ask::Fine(id));
            }
        }
        let orders = kind.orders(&form.text);
        if (tool || kind.takes_text()) && !orders.is_empty() {
            let text = format!("{} will run {}", kind.name(), orders.join("  "));
            ui.add(egui::Label::new(RichText::new(&text).color(colors().warn)).truncate())
                .on_hover_text(orders.join("\n"));
        }
        if !host::CHECKED && (tool || kind.takes_text()) {
            ui.colored_label(colors().warn, "Not checked for keys");
        }
        let order = || {
            Box::new(Order {
                plan: plan.clone(),
                page: page.clone(),
                into: into.clone(),
                base: form.base.trim().into(),
                title: form.title.clone(),
                text: form.text.clone(),
                draft: form.draft,
                edits: form.edits,
                anyway: held.cloned(),
                fine: Fine::default(),
            })
        };
        ui.horizontal(|ui| {
            ui.with_layout(side, |ui| {
                let missing = if self.making {
                    Some(if tool {
                        "The host is asked now."
                    } else {
                        "The text is checked now."
                    })
                } else if form.base.trim().is_empty() {
                    Some("Say first into which branch it goes.")
                } else if tool && form.title.trim().is_empty() {
                    Some("Write a title first.")
                } else if into == page.repo && form.base.trim() == plan.name {
                    Some("A branch cannot go into itself.")
                } else {
                    None
                };
                let text = match (tool, held.is_some()) {
                    (true, false) => format!("Create {}", kind.noun()),
                    (true, true) => "Create anyway".into(),
                    (false, false) => format!("Open on {}", kind.name()),
                    (false, true) => "Open anyway".into(),
                };
                let button = if held.is_some() {
                    danger(&text)
                } else {
                    primary(&text)
                };
                let button = ui
                    .add_enabled(idle && missing.is_none(), button)
                    .on_disabled_hover_text(missing.unwrap_or_default());
                // The check answers before the second click of a double-click.
                if button.clicked() && !(held.is_some() && repeated(ui)) {
                    let make = if tool { Ask::Create } else { Ask::Form };
                    ask = Some(make(order()));
                }
                if !tool && kind.takes_text() && ui.button("Copy description").clicked() {
                    ui.ctx().copy_text(form.text.clone());
                }
                let text = if self.making {
                    let sign = if tool { Sign::Work } else { Sign::Load };
                    dots::show(ui, sign);
                    if tool {
                        "Asking the host…"
                    } else {
                        "Checking for keys…"
                    }
                } else {
                    ""
                };
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(label(text)).truncate());
                });
            });
        });
        let Some(tool) = kind.tool() else {
            return ask;
        };
        let (text, command, why) = match &page.ready {
            Ready::Missing => (
                format!("Install {} to create it here.", tool.name),
                tool.install.to_owned(),
                "",
            ),
            Ready::Off(why) => (
                format!("Sign in with {} to create it here.", tool.name),
                format!("{} auth login --hostname {}", tool.name, page.sign_in),
                why.as_str(),
            ),
            _ => return ask,
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(label(text));
            if ui.link(format!("About {}", tool.name)).clicked() {
                ask = Some(Ask::Browse(tool.page.into()));
            }
        });
        let ctx = ui.ctx().clone();
        dialogs::copy(ui, &ctx, &command);
        if !why.is_empty() {
            ship::report(ui, ("host tool", Path::new("")), why, 60.);
        }
        ask
    }
}

impl App {
    pub(super) fn request(&mut self, ctx: &Context, root: PathBuf, ask: Ask) {
        let source = self.trees.owned.iter().find(|tree| tree.path == root);
        let source = source.map(|tree| tree.target.clone());
        let Some(push) = self.pushes.get_mut(&root) else {
            return;
        };
        match ask {
            Ask::Look => {
                let Some(plan) = push.plan() else {
                    return;
                };
                let look = Look {
                    plan: plan.clone(),
                    source,
                    links: push.links(),
                    saved: self.desk.hosts.clone(),
                    tools: self.tools.clone(),
                };
                push.request.ask(ctx, look);
            }
            Ask::Save(name, kind, web) => {
                host::save(&mut self.desk.hosts, &name, kind, web.as_deref());
                push.request.again();
                self.changed(ctx);
            }
            Ask::Browse(address) => ctx.open_url(egui::OpenUrl::new_tab(address)),
            Ask::Fine(id) => self.not_secret(id),
            Ask::Form(order) => self.make(ctx, root, order, host::form),
            Ask::Create(order) => {
                push.request.held = None;
                self.make(ctx, root, order, |order| {
                    host::create(order, &AtomicBool::new(false))
                });
            }
        }
    }

    /// The check of a long text takes a while, also before it goes to the browser.
    fn make(
        &mut self,
        ctx: &Context,
        root: PathBuf,
        mut order: Box<Order>,
        make: fn(&Order) -> anyhow::Result<Done>,
    ) {
        order.fine = Fine::load(&self.store.dir);
        let section = &mut self.pushes.entry(root.clone()).or_default().request;
        section.making = true;
        section.said = None;
        self.background(ctx, move || {
            let result = make(&order).map_err(|e| format!("{e:#}"));
            Message::Requested(root, order, result)
        });
    }

    pub(in crate::ui) fn requested(
        &mut self,
        ctx: &Context,
        root: PathBuf,
        order: &Order,
        result: Reply<Done>,
    ) {
        let shown = self.dialog == Dialog::Push && self.pushing.as_ref() == Some(&root);
        let push = self.pushes.entry(root.clone()).or_default();
        let about = Some(order.plan.spot());
        // Open, but it may be about to find another branch there.
        let shown = shown && push.plan().map(Plan::spot) == about;
        let section = &mut push.request;
        section.making = false;
        // Another branch can be shown there by now.
        let ours = section.about == about;
        if let Ok(Done::Form(address, cut)) = result {
            if cut && ours {
                let long = "Too long for the address. Copy the description.";
                section.said = Some((long.into(), String::new()));
            }
            ctx.open_url(egui::OpenUrl::new_tab(address));
            return;
        }
        let kind = order.page.kind.unwrap_or(Kind::Other);
        let noun = kind.noun();
        let (title, why) = match &result {
            Ok(Done::Made(request)) => {
                let title = format!("{} is open.", kind.number(request.number));
                (title, String::new())
            }
            Ok(Done::Strange(request)) => {
                let number = kind.number(request.number);
                let title = format!("{number} is not from this branch and commit. Check it.");
                (title, String::new())
            }
            Ok(Done::Unsure(why)) => {
                let title = format!("initd does not know whether the {noun} was created.");
                (title, why.clone())
            }
            Ok(Done::Held(_)) => {
                let title = format!("No {noun} was created. The text may have a key.");
                (title, String::new())
            }
            Ok(Done::Form(..)) => return,
            Err(why) => (format!("No {noun} was created."), why.clone()),
        };
        if !shown || !ours {
            let why = why.lines().next().unwrap_or_default();
            self.notice = format!("{} of {}: {title} {why}", order.plan.name, file_name(&root));
        }
        if !ours {
            return;
        }
        match result {
            Ok(Done::Held(found)) => {
                section.held = Some(found);
                return;
            }
            Ok(Done::Made(request)) => {
                if let Some(Ok(page)) = &mut section.page {
                    page.found = Some(request);
                }
                return;
            }
            Ok(Done::Strange(request)) => {
                if let Some(Ok(page)) = &mut section.page {
                    page.found = Some(request);
                }
            }
            // Look whether it is there before the next try.
            Ok(Done::Unsure(_)) => section.again(),
            _ => {}
        }
        section.said = Some((title, why));
    }
}

/// Whether there is anything to look for: a branch of its own that the server has.
pub(super) fn fits(plan: &Plan) -> bool {
    host::offered() && !plan.trunk() && matches!(plan.state, push::State::Same | push::State::Ahead)
}
