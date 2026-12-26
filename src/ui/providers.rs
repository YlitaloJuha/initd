//! Settings → Providers: one line for each CLI, and their pages with the details.
use super::*;
use rows::{End, boxed, from_key, line};
use settings::Page;

/// Above and below a box.
const GAP: f32 = preferences::GAP;

/// A few words, whether they need the user, and whether something is under way.
struct State {
    text: String,
    warn: bool,
    busy: Option<Sign>,
}

fn state(text: impl Into<String>, warn: bool, busy: Option<Sign>) -> State {
    State {
        text: text.into(),
        warn,
        busy,
    }
}

impl App {
    fn installed(&self, p: Provider) -> bool {
        let info = &self.setup.info[p as usize];
        !info.version.is_empty() || !info.exe.as_os_str().is_empty()
    }

    fn checking(&self, p: Provider) -> bool {
        self.setup.checking[p as usize] || self.setup.updating[p as usize]
    }

    /// Whether the CLI is there and can be used.
    fn account(&self, p: Provider) -> State {
        let info = &self.setup.info[p as usize];
        if self.setup.connections[p as usize].running() {
            state("Setup in progress", false, Some(Sign::Work))
        } else if !self.installed(p) {
            if self.checking(p) {
                state("Checking…", false, Some(Sign::Load))
            } else {
                state("Not found", true, None)
            }
        } else if !info.signed_in {
            state("Check sign-in", true, None)
        } else if info.models.is_empty() {
            state("No models", true, None)
        } else {
            state("Signed in", false, None)
        }
    }

    /// How the CLI compares with the latest one.
    fn release(&self, p: Provider) -> State {
        let i = p as usize;
        let info = &self.setup.info[i];
        let versions = &self.setup.versions[i];
        let result = self.setup.update_result[i].as_ref();
        let tags = &self.desk.news.channels[i];
        let checking = self.checking(p) || matches!(versions, VersionCheck::Checking);
        if self.setup.updating[i] {
            state("Installing update…", false, Some(Sign::Work))
        } else if result.is_some_and(Result::is_err) {
            state("Update failed", true, None)
        } else if checking && result.is_some() {
            state("Verifying installation…", false, Some(Sign::Load))
        } else if checking {
            state("Checking for updates…", false, Some(Sign::Load))
        } else if info.version.is_empty() {
            state("Version unavailable", false, None)
        } else if let VersionCheck::Failed(_) = versions {
            state("Couldn’t check for updates. Try again.", true, None)
        } else if versions.fresh() {
            match tags.compare_installed(&info.version) {
                Some(std::cmp::Ordering::Less) => {
                    state(format!("{} is out", tags.latest), false, None)
                }
                Some(std::cmp::Ordering::Equal) => state("Up to date", false, None),
                Some(std::cmp::Ordering::Greater) => state("Ahead of latest", false, None),
                None => state("Can’t compare versions", true, None),
            }
        } else {
            state("Not checked", false, None)
        }
    }

    /// Whether the CLI itself can bring in the new version.
    fn updatable(&self, p: Provider) -> bool {
        let info = &self.setup.info[p as usize];
        !info.version.is_empty()
            && self.update_available(p)
            && !self.checking(p)
            && !info.bundled()
            && self.setup.confirm_update != Some(p)
    }

    /// The button that asks before the update.
    fn update_button(&self, ui: &mut Ui, p: Provider) -> Option<egui::Response> {
        let latest = &self.desk.news.channels[p as usize].latest;
        let text = if latest.len() <= 16 {
            format!("Update to {latest}…")
        } else {
            "Update…".to_owned()
        };
        let button = ui
            .add_enabled(!self.provider_busy(p), primary(&text))
            .on_disabled_hover_text("Finish running tasks before updating.");
        art::field_name(
            &button,
            &format!("{} · {}", text.trim_end_matches('…'), p.name()),
        );
        button.clicked().then_some(button)
    }

    fn ask_update(&mut self, p: Provider) {
        self.setup.confirm_update = Some(p);
        self.setup.update_result[p as usize] = None;
    }

    /// Ask for the latest version while someone looks, unless the last answer is recent or failed.
    fn keep_checked(&mut self, p: Provider, ctx: &Context) {
        let i = p as usize;
        let check = &self.setup.versions[i];
        if !self.setup.info[i].version.is_empty()
            && !self.setup.updating[i]
            && !self.setup.connections[i].running()
            && matches!(check, VersionCheck::Unchecked | VersionCheck::Checked(_))
            && !check.fresh()
        {
            self.check_versions(p, ctx);
        }
    }

    pub(super) fn providers(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.spacing_mut().item_spacing.y = 0.;
        for p in BOTH {
            self.keep_checked(p, ctx);
        }
        boxed(ui, |ui| {
            for p in BOTH {
                rows::part(ui, p, |ui| self.provider_line(ui, ctx, p));
            }
        });
        ui.add_space(GAP);
        boxed(ui, |ui| {
            let watch = line("Check for updates daily")
                .about("While initd is open")
                .switch(ui, &mut self.desk.news.watch)
                .on_hover_text(
                    "Reads the release notes of Claude and Codex and the CLI versions on npm",
                );
            if watch.changed() {
                if self.desk.news.watch && !self.reading_news() {
                    self.feeds(ctx);
                }
                self.changed(ctx);
            }
            let new = self.unread(None);
            let (notes, ()) = line("Release notes")
                .about(&new)
                .open(ui, End::Page, |_| {});
            if notes.clicked() {
                self.open_page(Page::Notes(None), from_key(ui, &notes), ctx);
            }
        });
        if self.setup.jump_to_updates && self.settings_shown(ctx) {
            self.setup.jump_to_updates = false;
            self.open_page(Page::Notes(None), None, ctx);
        }
    }

    fn provider_line(&mut self, ui: &mut Ui, ctx: &Context, p: Provider) {
        let c = colors();
        let account = self.account(p);
        let release = self.release(p);
        let notice = &self.setup.info[p as usize].notice;
        let action = self.setup.connect_action(p);
        let offer = action.is_none() && self.updatable(p);
        let ready = !account.warn && account.busy.is_none();
        let (about, warn) = if !ready {
            (account.text, account.warn)
        } else if !notice.is_empty() {
            (notice.clone(), true)
        } else if offer && !release.warn {
            // The button says it.
            (String::new(), false)
        } else {
            (release.text, release.warn)
        };
        let dot = if account.busy.is_some() {
            c.faint
        } else if ready && notice.is_empty() {
            c.good
        } else {
            c.warn
        };
        // Of what the words are about.
        let busy = match ready {
            true => release.busy.filter(|_| notice.is_empty()),
            false => account.busy,
        };
        let (icon, ink) = Icon::route(Route::Single(p));
        let row = line(p.name())
            .about(&about)
            .warn(warn)
            .icon(icon, ink)
            .dot(dot)
            .busy(busy);
        let (row, asked) = row.open(ui, End::Page, |ui| {
            if let Some(action) = action {
                if ui.add(primary(action)).clicked() {
                    self.dialog = Dialog::Connect(p);
                }
                return None;
            }
            offer.then(|| self.update_button(ui, p)).flatten()
        });
        if let Some(button) = asked {
            self.ask_update(p);
            self.open_page(Page::Provider(p, false), from_key(ui, &button), ctx);
        } else if row.clicked() {
            self.open_page(Page::Provider(p, false), from_key(ui, &row), ctx);
        }
    }

    pub(super) fn provider_page(&mut self, ui: &mut Ui, ctx: &Context, p: Provider, models: bool) {
        // The list behind this page may only be a picture now.
        self.keep_checked(p, ctx);
        let c = colors();
        let i = p as usize;
        let account = self.account(p);
        let info = &self.setup.info[i];
        let mut text = account.text.clone();
        if !info.version.is_empty() {
            text = format!("{text} · {}", provider_status::version(&info.version));
        }
        let ink = if account.warn { c.warn } else { c.muted };
        ui.label(RichText::new(text).size(13.).color(ink));
        ui.add_space(GAP);
        if !info.notice.is_empty() {
            ui.colored_label(c.warn, &info.notice);
            ui.add_space(8.);
        }
        if info.bundled() {
            ui.label(label(
                "Bundled CLI. Update the desktop app that supplied it.",
            ));
            ui.add_space(8.);
        }
        if self.setup.confirm_update == Some(p) {
            inset().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.;
                self.confirm_cli_update(ui, ctx, p);
            });
            ui.add_space(GAP);
        }
        boxed(ui, |ui| self.provider_facts(ui, p, models, &account));
        ui.add_space(GAP);
        boxed(ui, |ui| {
            let versions = &self.setup.versions[i];
            let busy = self.checking(p) || matches!(versions, VersionCheck::Checking);
            let last = match versions {
                _ if busy => "Checking…".into(),
                VersionCheck::Checked(at) => {
                    format!("Last checked {}", rows::ago(at.elapsed().as_secs() as i64))
                }
                _ => String::new(),
            };
            ui.add_enabled_ui(!busy, |ui| {
                let (check, ()) = line("Check now")
                    .about(&last)
                    .busy(busy.then_some(Sign::Load))
                    .open(ui, End::Again, |_| {});
                if check.clicked() {
                    self.setup.update_result[i] = None;
                    self.inspect(p, true, ctx);
                    if !self.setup.info[i].version.is_empty() {
                        self.check_versions(p, ctx);
                    }
                }
            });
        });
    }

    fn provider_facts(&mut self, ui: &mut Ui, p: Provider, models: bool, account: &State) {
        let i = p as usize;
        if let Some(action) = self.setup.connect_action(p) {
            line("Setup")
                .about(&account.text)
                .warn(account.warn)
                .show(ui, |ui| {
                    if ui.add(primary(action)).clicked() {
                        self.dialog = Dialog::Connect(p);
                    }
                });
        }
        if self.installed(p) || self.setup.update_result[i].is_some() {
            let release = self.release(p);
            let row = line("Update").about(&release.text).warn(release.warn);
            let (row, asked) = row.show(ui, |ui| {
                let asked = self.updatable(p) && self.update_button(ui, p).is_some();
                if let Some(Ok(log) | Err(log)) = &self.setup.update_result[i] {
                    provider_status::details(ui, log);
                } else if let VersionCheck::Failed(error) = &self.setup.versions[i] {
                    provider_status::details(ui, error);
                }
                if let Some(sign) = release.busy {
                    dots::show(ui, sign);
                }
                asked
            });
            if !self.desk.news.channels[i].latest.is_empty() {
                row.on_hover_text(self.desk.news.channels[i].label());
            }
            if asked {
                self.ask_update(p);
            }
        }
        let new = self.unread(Some(p));
        if line("What’s new")
            .about(&new)
            .open(ui, End::Page, |_| {})
            .0
            .clicked()
        {
            self.page = Some(Page::Notes(Some(p)));
        }
        let info = &self.setup.info[i];
        if !info.models.is_empty() {
            let count = info.models.len().to_string();
            let row = line("Models").about(&count);
            if row.open(ui, End::List(models), |_| {}).0.clicked() {
                self.page = Some(Page::Provider(p, !models));
            }
            if models {
                let names: Vec<_> = info.models.iter().map(|m| m.name.clone()).collect();
                rows::contents(ui, &names, rows::PAD, false);
            }
        }
        if !info.exe.as_os_str().is_empty() {
            let path = info.exe.display().to_string();
            let (row, ()) = line("Program").about(&path).show(ui, |ui| {
                if Icon::Copy.button(ui, 24., false, "Copy path").clicked() {
                    ui.ctx().copy_text(path.clone());
                }
            });
            row.on_hover_text(&path);
        }
    }

    fn confirm_cli_update(&mut self, ui: &mut Ui, ctx: &Context, p: Provider) {
        let i = p as usize;
        let info = &self.setup.info[i];
        if !self.update_available(p) || info.bundled() {
            ui.label("The update is no longer confirmed. Check the installed version again.");
            if ui.button("Cancel").clicked() {
                self.setup.confirm_update = None;
            }
            return;
        }
        ui.strong(format!(
            "Update {} to {}?",
            p.name(),
            self.desk.news.channels[i].latest
        ));
        ui.label("The installed updater may download and replace this CLI. Its release channel determines the installed version.");
        ui.add(egui::Label::new(RichText::new(info.exe.display().to_string()).monospace()).wrap());
        dialogs::copy(ui, ctx, &format!("{} update", p.cli()));
        if self.plugins.changes(p) {
            ui.label("Wait for the plugin change to finish.");
        }
        let ready = !self.setup.checking[i]
            && !self.setup.updating[i]
            && !self.provider_busy(p)
            && !self.plugins.changes(p);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(ready, primary("Run updater")).clicked() {
                let info = self.setup.info[i].clone();
                self.setup.updating[i] = true;
                self.setup.confirm_update = None;
                self.background(ctx, move || {
                    Message::Updated(p, provider::update(p, &info).map_err(|e| format!("{e:#}")))
                });
            }
            if ui.button("Cancel").clicked() {
                self.setup.confirm_update = None;
            }
        });
    }

    fn reading_news(&self) -> bool {
        let checking = |v: &VersionCheck| matches!(v, VersionCheck::Checking);
        self.setup.feed_busy.contains(&true) || self.setup.versions.iter().any(checking)
    }

    /// Such as `3 new`, or nothing.
    fn unread(&self, p: Option<Provider>) -> String {
        let items = self.desk.news.items.iter();
        let new = items.filter(|item| item.unread && p.is_none_or(|p| item.provider == p));
        match new.count() {
            0 => String::new(),
            new => format!("{new} new"),
        }
    }

    pub(super) fn release_notes(&mut self, ui: &mut Ui, ctx: &Context, of: Option<Provider>) {
        ui.add_space(8.);
        let busy = self.reading_news();
        boxed(ui, |ui| {
            let news = &self.desk.news;
            let last = match crate::model::local_time(news.checked) {
                _ if busy => "Checking…".into(),
                Some(when) if news.checked > 0 => {
                    format!("Last checked {}", when.strftime("%d %b %H:%M"))
                }
                _ => "Not checked yet".into(),
            };
            ui.add_enabled_ui(!busy, |ui| {
                let row = line("Check now")
                    .about(&last)
                    .busy(busy.then_some(Sign::Load))
                    .open(ui, End::Again, |_| {});
                if row.0.clicked() {
                    self.feeds(ctx);
                }
            });
        });
        for s in self.setup.updates_note.iter().filter(|s| !s.is_empty()) {
            ui.add_space(6.);
            ui.colored_label(colors().warn, s);
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(12., 6.);
            theme::checkbox(ui, &mut self.setup.pins_only, "Pinned only");
            theme::checkbox(ui, &mut self.setup.desktop_only, "Desktop mentions");
            if ui.button("Mark all read").clicked() {
                let news = &mut self.desk.news;
                let other = |p: Provider, line: &str| {
                    let name = line.split_once('·').map(|(name, _)| name.trim());
                    name != Some(p.name())
                };
                news.changes
                    .retain(|line| of.is_some_and(|p| other(p, line)));
                for item in &mut news.items {
                    item.unread &= of.is_some_and(|p| item.provider != p);
                }
                self.changed(ctx);
            }
            if self.desk.news.items.iter().any(|item| item.pinned)
                && ui
                    .button("Copy shortlist")
                    .on_hover_text("Copy all pinned releases, links and notes")
                    .clicked()
            {
                ctx.copy_text(self.desk.news.shortlist());
            }
        });
        ui.add_space(8.);
        let filtered = self.setup.pins_only || self.setup.desktop_only;
        if !filtered {
            provider_status::changes(ui, self, of);
        }
        self.releases(
            ui,
            ctx,
            of,
            if busy {
                "Loading…"
            } else if filtered {
                "No match"
            } else {
                "None loaded"
            },
        );
        ui.add_space(GAP);
        boxed(ui, |ui| {
            for (p, page) in [
                (Provider::Claude, "https://claude.com/changelog"),
                (
                    Provider::Codex,
                    "https://developers.openai.com/codex/changelog/",
                ),
            ] {
                if of.is_none_or(|of| of == p) {
                    let name = format!("{} changelog", p.name());
                    line(&name).open(ui, End::Web(page), |_| {});
                }
            }
        });
        ui.add_space(8.);
    }

    /// One line for each release. The one that is open also shows its text and its note.
    fn releases(&mut self, ui: &mut Ui, ctx: &Context, of: Option<Provider>, none: &str) {
        let mut changed = false;
        let setup = &mut self.setup;
        let (pins, desktop) = (setup.pins_only, setup.desktop_only);
        let items = self.desk.news.items.iter_mut();
        let mut items = items
            .filter(|item| of.is_none_or(|p| item.provider == p))
            .filter(|item| !pins || item.pinned)
            .filter(|item| !desktop || item.desktop())
            .peekable();
        boxed(ui, |ui| {
            if items.peek().is_none() {
                line("Releases").about(none).show(ui, |_| {});
            }
            for (n, item) in items.enumerate() {
                let key = (item.url.clone(), item.title.clone());
                let open = setup.release.as_ref() == Some(&key);
                let mut about = item.date.clone();
                if item.unread {
                    about = format!("New · {about}");
                }
                let note = item.note.lines().next().unwrap_or_default().trim();
                if !note.is_empty() && !open {
                    about = format!("{about} · {note}");
                }
                let (icon, ink) = Icon::route(Route::Single(item.provider));
                let title = item.title.clone();
                let row = line(&title).about(&about).icon(icon, ink);
                // The same release can come twice.
                rows::part(ui, (n, &key), |ui| {
                    let (row, pin) = row.open(ui, End::List(open), |ui| {
                        let text = if item.pinned { "Unpin" } else { "Pin" };
                        let pin = ui
                            .button(text)
                            .on_hover_text("Keep it here with a private note");
                        art::field_name(&pin, &format!("{text} · {title}"));
                        pin.clicked()
                    });
                    if pin {
                        item.pinned = !item.pinned;
                        changed = true;
                    }
                    if row.clicked() {
                        setup.release = (!open).then(|| key.clone());
                        changed |= std::mem::take(&mut item.unread);
                    }
                    if open {
                        changed |= release(ui, item);
                    }
                });
            }
        });
        if changed {
            self.changed(ctx);
        }
    }
}

/// What a release says. Returns whether something was changed.
fn release(ui: &mut Ui, item: &mut news::Item) -> bool {
    let mut changed = false;
    let margin = egui::Margin {
        left: 35,
        right: 14,
        top: 0,
        bottom: 10,
    };
    Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.;
        let text = if item.summary.is_empty() {
            &item.title
        } else {
            &item.summary
        };
        ui.add(egui::Label::new(label(text)).wrap().selectable(true));
        ui.hyperlink_to(RichText::new("Open release notes").size(13.), &item.url)
            .on_hover_text(&item.url);
        if item.pinned {
            let id = ui.make_persistent_id(("release note", &item.url, &item.title));
            let note = caret::multiline(ui, id, &mut item.note)
                .desired_rows(1)
                .desired_width(f32::INFINITY)
                .char_limit(2000)
                .hint_text("What would be useful in initd?");
            changed |= ui.add(note).changed();
        }
    });
    changed
}
