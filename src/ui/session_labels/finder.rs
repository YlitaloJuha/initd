use super::*;
use workspace::projects::{self, Account, Host, Listing, Project, Source};

enum ResultPage {
    Projects(Listing),
    Added(PathBuf),
}

#[derive(Default)]
pub(super) struct Finder {
    account: Account,
    url: String,
    query: String,
    results: Listing,
    notice: String,
    pending: Option<Receiver<Result<ResultPage>>>,
}

fn field(ui: &mut Ui, name: &str, value: &mut String, mask_input: bool) -> bool {
    let label = ui.label(name);
    let response = ui
        .add(
            TextEdit::singleline(value)
                .id_salt(("repository field", name))
                .password(mask_input)
                .desired_width(f32::INFINITY)
                .char_limit(2048),
        )
        .labelled_by(label.id);
    // A provider or server switch must not let Undo resurrect a previous token.
    if mask_input && let Some(mut state) = TextEdit::load_state(ui.ctx(), response.id) {
        state.clear_undoer();
        state.store(ui.ctx(), response.id);
    }
    response.changed()
}

impl Finder {
    fn run(&mut self, ctx: &Context, job: impl FnOnce() -> Result<ResultPage> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.notice.clear();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) -> Option<PathBuf> {
        let result = match self.pending.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("Repository request interrupted"))
            }
        };
        self.pending = None;
        match result {
            Ok(ResultPage::Added(path)) => return Some(path),
            Ok(ResultPage::Projects(page)) => {
                self.results.next = page.next;
                if page.items.is_empty() {
                    self.notice = "No more repositories found.".into();
                }
                for item in page.items {
                    if !self
                        .results
                        .items
                        .iter()
                        .any(|other| other.name == item.name)
                    {
                        self.results.items.push(item);
                    }
                }
            }
            Err(e) => self.notice = format!("{e:#}"),
        }
        None
    }

    fn fetch(&mut self, ctx: &Context, more: bool) {
        if !more {
            self.results = Listing::default();
            self.query.clear();
        }
        let account = self.account.clone();
        let cursor = self.results.next.clone();
        self.run(ctx, move || account.list(cursor).map(ResultPage::Projects));
    }

    fn choose(&mut self, ctx: &Context, item: Project) {
        let parent = if matches!(item.source, Source::Local(_)) {
            PathBuf::new()
        } else {
            let Some(parent) = rfd::FileDialog::new()
                .set_title(format!("Choose parent folder for {}", item.name))
                .pick_folder()
            else {
                return;
            };
            parent
        };
        self.run(ctx, move || item.add(parent).map(ResultPage::Added));
    }

    fn contents(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut host = self.account.host;
        ui.horizontal_wrapped(|ui| {
            for (provider, label) in Host::CHOICES {
                ui.selectable_value(&mut host, provider, label);
            }
        });
        if host != self.account.host {
            *self = Self::default();
            self.account.host = host;
            self.account.server = match host {
                Host::GitLab => "https://gitlab.com",
                Host::Forgejo => "https://codeberg.org",
                Host::Gitea => "https://gitea.com",
                _ => "",
            }
            .into();
        }
        ui.separator();
        let mut selected = None;
        match host {
            Host::Local => {
                ui.label("Look for Git repositories in a folder and its immediate subfolders.");
                if ui.button("Choose folder to search…").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    self.results = Listing::default();
                    self.run(ctx, move || {
                        projects::local(&path).map(ResultPage::Projects)
                    });
                }
            }
            Host::Direct => {
                field(ui, "HTTPS clone URL", &mut self.url, false);
                ui.weak("Use a URL without credentials. Git handles sign-in.");
                if ui.add(primary("Clone & add…")).clicked() {
                    match Project::direct(&self.url) {
                        Ok(item) => selected = Some(item),
                        Err(e) => self.notice = e.to_string(),
                    }
                }
            }
            _ => {
                let mut changed = false;
                match host {
                    Host::GitLab | Host::Forgejo | Host::Gitea => {
                        changed = field(ui, "Server URL (HTTPS)", &mut self.account.server, false);
                        if changed {
                            self.account.token.clear();
                        }
                    }
                    Host::Bitbucket => {
                        changed = field(ui, "Workspace slug", &mut self.account.scope, false);
                        changed |= field(
                            ui,
                            "Atlassian account email",
                            &mut self.account.email,
                            false,
                        );
                    }
                    Host::Azure => {
                        changed = field(ui, "Organization", &mut self.account.scope, false)
                    }
                    _ => {}
                }
                let prompt = if host == Host::GitHub {
                    "API token (leave blank to use GitHub CLI)"
                } else {
                    "Personal access or API token"
                };
                changed |= field(ui, prompt, &mut self.account.token, true);
                if changed {
                    self.results = Listing::default();
                    self.notice.clear();
                    self.query.clear();
                }
                ui.weak("Only list projects on a server you trust. Tokens stay out of saved sessions. Cloning uses your Git credentials.");
                if ui.add(primary("List repositories")).clicked() {
                    self.fetch(ctx, false);
                }
            }
        }
        if !self.notice.is_empty() {
            ui.colored_label(colors().warn, &self.notice);
        }
        if !self.results.items.is_empty() {
            ui.separator();
            field(ui, "Filter loaded projects", &mut self.query, false);
            let query = self.query.to_lowercase();
            for item in self
                .results
                .items
                .iter()
                .filter(|item| item.name.to_lowercase().contains(&query))
            {
                ui.horizontal(|ui| {
                    let label = if matches!(item.source, Source::Local(_)) {
                        "Add folder"
                    } else {
                        "Clone & add…"
                    };
                    if art::named(ui.button(label), &format!("{label} {}", item.name)).clicked() {
                        selected = Some(item.clone());
                    }
                    ui.add(egui::Label::new(&item.name).truncate())
                        .on_hover_text(&item.name);
                });
            }
        }
        if self.results.next.is_some() && ui.button("Load more").clicked() {
            self.fetch(ctx, true);
        }
        if let Some(item) = selected {
            self.choose(ctx, item);
        }
    }
}

impl Editor {
    pub(in crate::ui) fn finding(&self) -> bool {
        self.finder.is_some()
    }
    pub(in crate::ui) fn finding_busy(&self) -> bool {
        self.finder.as_ref().is_some_and(|f| f.pending.is_some())
    }
    pub(in crate::ui) fn dismiss_finder(&mut self) {
        self.finder = None;
    }
    pub(super) fn project_browser(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(finder) = &mut self.finder else {
            return;
        };
        if let Some(path) = finder.poll() {
            if self.draft.folders.contains(&path) {
                finder.notice = "Already in this session.".into();
            } else {
                self.draft.folders.push(path);
                self.error.clear();
                self.finder = None;
                ctx.request_repaint();
                return;
            }
        }
        if finder.pending.is_some() {
            ui.spinner();
            ui.label("Waiting for repositories or Git clone…");
            return;
        }
        if ui.button("← Back to session").clicked() {
            self.finder = None;
            ctx.request_repaint();
            return;
        }
        ScrollArea::vertical()
            .id_salt("repository discovery")
            .show(ui, |ui| finder.contents(ui, ctx));
    }
}
