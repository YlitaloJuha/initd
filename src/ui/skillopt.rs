//! Settings → Learning, and the rules in the macro of a model. Users see SkillOpt as Project rules
//! and Sleep as Suggest rules. Both use the model and the folders of the chat.
mod review;
mod runner;
mod sources;

use super::*;
use crate::store::skills::{Plan, Rules};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Page {
    #[default]
    Instructions,
    Review,
    Sleep,
}

#[derive(Default)]
struct Editor {
    page: Page,
    include_project: bool,
    initial_text: String,
    session: String,
    export_status: String,
    plan: Option<Plan>,
    selected: runner::Selection,
    inspecting: Option<(String, usize)>,
    consent: bool,
    recurring: bool,
}

pub(super) struct Learning {
    editor: Editor,
    #[cfg(test)]
    pub(super) analyze:
        fn(crate::sleep::Request, &std::sync::atomic::AtomicBool) -> Result<crate::sleep::Proposal>,
    job: Option<runner::Job>,
    status: String,
    pub(super) unsaved_disable: bool,
    activity: Instant,
    next_check: Instant,
}

impl Default for Learning {
    fn default() -> Self {
        Self {
            editor: Editor::default(),
            #[cfg(test)]
            analyze: |_, _| anyhow::bail!("No Sleep fixture configured"),
            job: None,
            status: String::new(),
            unsaved_disable: false,
            activity: Instant::now(),
            next_check: Instant::now(),
        }
    }
}

impl App {
    pub(super) fn learning_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.spacing_mut().item_spacing.y = 0.;
        self.unsaved_learning(ui);
        let mut enabled = self.desk.skills.enabled;
        let mut sleep = self.desk.skills.allows_sleep();
        rows::boxed(ui, |ui| {
            rows::line("Project rules")
                .about("Use the rules you approved")
                .switch(ui, &mut enabled)
                .on_hover_text(
                    "Turn them on for a chat in Macro, then check Preview prompt before sending.",
                );
            sleep &= enabled;
            rows::part(ui, "suggest", |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                rows::line("Suggest rules")
                    .about("A model reads past chats · uses tokens")
                    .switch(ui, &mut sleep)
                    .on_hover_text("This starts nothing. Each run once and each plan for idle time asks for consent, and may incur provider charges.");
            })
            });
            self.idle_line(ui, ctx);
        });
        if (enabled, sleep) != (self.desk.skills.enabled, self.desk.skills.sleep_enabled) {
            self.desk.skills.enabled = enabled;
            self.desk.skills.sleep_enabled = sleep;
            if !sleep {
                self.learning.stop();
                self.desk.skills.idle = None;
                self.learning.editor = Editor::default();
            }
            self.learning.unsaved_disable = !self.save_now();
            ctx.request_repaint();
        }
        ui.add_space(preferences::GAP);
        if enabled {
            self.learning_here(ui, ctx, sleep);
            ui.add_space(preferences::GAP);
        }
        rows::boxed(ui, |ui| {
            let (how, ()) = rows::line("How it works").open(ui, rows::End::Page, |_| {});
            if how.clicked() {
                self.open_page(settings::Page::Learning, rows::from_key(ui, &how), ctx);
            }
        });
    }

    /// The rules for the folders and the model of this chat.
    fn learning_here(&mut self, ui: &mut Ui, ctx: &Context, sleep: bool) {
        let session = self.desk.session();
        let p = session.order.route.provider();
        let model = &session.order.profiles[p as usize].model;
        if model.is_empty() || model == "default" || session.folders.is_empty() {
            ui.label(label(
                "Choose a folder and a specific model in chat to manage project rules.",
            ));
            return;
        }
        let project = self.desk.skills.project(&session.folders);
        let count = project.map_or(0, |project| {
            let texts = [project.learned(p, model), Some(&project.shared)];
            let lines = texts.into_iter().flatten().flat_map(|r| r.text.lines());
            lines.filter(|line| !line.trim().is_empty()).count()
        });
        let pending = project.is_some_and(|project| project.pending(p, model));
        let rules = match count {
            _ if pending => "Changes to review".to_owned(),
            0 => "None yet".to_owned(),
            count => format!("{count} approved"),
        };
        let here = names(&session.folders);
        ui.add(egui::Label::new(label(format!("{here} · {} · {model}", p.name()))).truncate());
        ui.add_space(6.);
        let mut open = None;
        rows::boxed(ui, |ui| {
            let (row, ()) = rows::line("Rules")
                .about(&rules)
                .open(ui, rows::End::Page, |_| {});
            if row.clicked() {
                open = Some((settings::Page::Rules, rows::from_key(ui, &row)));
            }
            if sleep {
                let stopping = self.learning.stopping();
                let about = if stopping {
                    "Stopping…"
                } else if self.learning.running() {
                    "Running…"
                } else {
                    "Once or when idle"
                };
                let row = rows::line("Suggestions").about(about);
                let (row, ()) = row.open(ui, rows::End::Page, |ui| {
                    if self.learning.running() && !stopping {
                        dots::show(ui, Sign::Think);
                    }
                });
                if row.clicked() {
                    open = Some((settings::Page::Suggestions, rows::from_key(ui, &row)));
                }
            }
        });
        if let Some((page, back)) = open
            && self.edit_learning(p).is_some()
        {
            self.open_page(page, back, ctx);
        }
    }

    /// What the rules or the suggestions are about, while that is still in front.
    fn learning_plan(&self, sleep: bool) -> Option<Plan> {
        let plan = self.learning.editor.plan.clone();
        plan.filter(|plan| {
            self.editing(plan.provider, &plan.model)
                && self.desk.skills.enabled
                && (!sleep || self.desk.skills.allows_sleep())
        })
    }

    /// Close their page before it is drawn without anything on it.
    pub(super) fn check_learning_page(&mut self) {
        use settings::Page::{Rules, Suggestions};
        if let Some(page @ (Rules | Suggestions)) = self.page
            && self.learning_plan(page == Suggestions).is_none()
        {
            self.page = None;
        }
    }

    /// The rules or the suggestions for this chat, over the settings.
    pub(super) fn learning_page(&mut self, ui: &mut Ui, ctx: &Context, sleep: bool) {
        let Some(plan) = self.learning_plan(sleep) else {
            return;
        };
        ui.spacing_mut().item_spacing.y = 6.;
        let (p, id) = (plan.provider, plan.model.as_str());
        ui.label(label(format!("{} · {id}", p.name())).size(13.));
        self.learning_panel(ui, ctx, p, id, sleep);
        ui.add_space(8.);
    }

    /// What the switches do in full, and whose ideas these are.
    pub(super) fn learning_help(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 6.;
        ui.add_space(4.);
        for (name, text) in [
            (
                "Project rules",
                "Instructions for one model or for the whole project. You review each change. Turn approved rules on for a chat in Macro, then check Preview prompt before sending.",
            ),
            (
                "Suggest rules",
                "A model reads finished turns and proposes a change for you to review. The switch starts no runs. A single run uses the turns you select. Runs when idle can use future turns. Both require separate consent and may incur provider charges.",
            ),
            (
                "Turning them off",
                "Saved rules, handwritten macros and existing queued or scheduled prompts stay. Turning off Suggest rules also cancels runs when idle.",
            ),
        ] {
            ui.label(rows::name(name));
            ui.add(egui::Label::new(label(text).size(13.)).wrap());
            ui.add_space(6.);
        }
        rows::boxed(ui, |ui| {
            for (name, about, page) in [
                (
                    "SkillOpt",
                    "Microsoft · Behind Project rules",
                    "https://github.com/microsoft/SkillOpt",
                ),
                (
                    "SkillOpt-Sleep",
                    "Microsoft · Behind Suggest rules",
                    "https://github.com/microsoft/SkillOpt/blob/main/docs/sleep/README.md",
                ),
            ] {
                rows::line(name)
                    .about(about)
                    .open(ui, rows::End::Web(page), |_| {});
            }
        });
        ui.add_space(8.);
    }

    fn unsaved_learning(&mut self, ui: &mut Ui) {
        if self.learning.unsaved_disable {
            ui.colored_label(
                colors().warn,
                "Settings could not be saved. Previous settings may return after restart.",
            );
            if ui.button("Retry saving").clicked() {
                self.save_now();
            }
            ui.add_space(8.);
        }
    }

    fn forget_idle(&mut self, ctx: &Context) {
        self.desk.skills.idle = None;
        self.learning.stop_automatic();
        self.learning.unsaved_disable = !self.save_now();
        self.learning.editor.consent = false;
        ctx.request_repaint();
    }

    /// The plan for idle time can belong to other folders than those of this chat.
    fn idle_line(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(idle) = &self.desk.skills.idle else {
            return;
        };
        let to = format!("{} → {}", idle.sources(), idle.provider.name());
        // Two folders can have the same name, so the line has the whole path.
        let paths = idle.folders.iter().map(|path| path.display().to_string());
        let paths: Vec<_> = paths.collect();
        let about = format!("{} · {to} · {}", paths.join(", "), idle.model);
        let more = format!(
            "{to} · {} · {}\n{}",
            idle.model,
            mode(idle),
            paths.join("\n")
        );
        let (row, off) = rows::line("When idle").about(&about).show(ui, |ui| {
            let off = ui.button("Turn off");
            art::field_name(&off, "Turn off suggestions when idle");
            off.clicked()
        });
        row.on_hover_text(more);
        if off {
            self.forget_idle(ctx);
        }
    }

    fn idle_plan(&mut self, ui: &mut Ui, ctx: &Context) {
        self.unsaved_learning(ui);
        if let Some(idle) = &self.desk.skills.idle {
            ui.label(format!(
                "On when idle · {} → {} · {} · {}",
                idle.sources(),
                idle.provider.name(),
                idle.model,
                mode(idle)
            ));
            for path in &idle.folders {
                ui.label(label(path.display().to_string()));
            }
            if ui.button("Turn off").clicked() {
                self.forget_idle(ctx);
            }
            ui.separator();
        }
    }

    #[cfg(test)]
    pub(super) fn example_tab(&mut self, sleep: bool) {
        self.learning.editor.page = if sleep { Page::Sleep } else { Page::Review };
    }

    pub(super) fn open_macro(&mut self, p: Provider) {
        if let Some(id) = self.edit_learning(p) {
            self.dialog = Dialog::Macro(p, id);
        }
    }

    /// Start with what is saved for the model of this chat, if it has one.
    pub(super) fn edit_learning(&mut self, p: Provider) -> Option<String> {
        let i = p as usize;
        let s = self.desk.session();
        let profile = &s.order.profiles[i];
        let id = &profile.model;
        if id.is_empty() || id == "default" {
            return None;
        }
        let include_project = self.desk.skills.enabled && profile.includes_project(&s.folders);
        let enabled = !profile.steering.is_empty() || include_project;
        let text = if enabled {
            profile.steering.clone()
        } else {
            self.desk.macros[i].get(id).cloned().unwrap_or_default()
        };
        self.macro_form = MacroForm { text, enabled };
        self.learning.editor = Editor {
            initial_text: self.macro_form.text.clone(),
            session: s.id.clone(),
            include_project,
            plan: Some(Plan {
                folders: s.folders.clone(),
                model: id.clone(),
                provider: p,
                source: Some(p),
                freehand: self.desk.freehand_models[i].contains(id),
            }),
            ..Default::default()
        };
        Some(id.clone())
    }

    /// Whether the chat still is the one that the editor was opened for.
    fn editing(&self, p: Provider, id: &str) -> bool {
        let s = self.desk.session();
        self.learning.editor.plan.as_ref().is_some_and(|plan| {
            self.learning.editor.session == s.id
                && plan.provider == p
                && plan.model == id
                && plan.folders == s.folders
                && s.order.profiles[p as usize].model == id
        })
    }

    pub(super) fn save_macro(&mut self, ctx: &Context, p: Provider, id: &str) {
        let i = p as usize;
        if self.desk.session().order.profiles[i].model != id || id.is_empty() || id == "default" {
            return;
        }
        let MacroForm { text, enabled } = std::mem::take(&mut self.macro_form);
        // Changing a switch in an older chat must not overwrite a newer
        // handwritten macro saved from another chat.
        if text != self.learning.editor.initial_text {
            if text.trim().is_empty() {
                self.desk.macros[i].remove(id);
            } else {
                self.desk.macros[i].insert(id.to_owned(), text.clone());
            }
        }
        let skillopt = self.desk.skills.enabled;
        let s = self.desk.session_mut();
        let profile = &mut s.order.profiles[i];
        if skillopt {
            profile.project_rules.clear();
        }
        if enabled && self.learning.editor.include_project {
            profile.project_rules.clone_from(&s.folders);
        }
        profile.steering = if enabled && !text.trim().is_empty() {
            text
        } else {
            String::new()
        };
        self.dialog = Dialog::None;
        self.changed(ctx);
    }

    pub(super) fn model_macro(&mut self, ui: &mut Ui, ctx: &Context, p: Provider, id: &str) {
        if self.learning.editor.plan.is_none() {
            return;
        }
        if !self.editing(p, id) {
            self.dialog = Dialog::None;
            return;
        }
        let folders = &self.desk.session().folders;
        let pending = self
            .desk
            .skills
            .project(folders)
            .is_some_and(|pr| pr.pending(p, id));
        let page = &mut self.learning.editor.page;
        if !self.desk.skills.enabled || (*page == Page::Sleep && !self.desk.skills.allows_sleep()) {
            *page = Page::Instructions;
        }
        let heading = format!("{}  ·  {id}", p.name());
        ui.horizontal(|ui| {
            // Reserve the commands before fitting long model IDs.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.desk.skills.enabled {
                    let pages = [
                        (Page::Instructions, "Macro"),
                        (
                            Page::Review,
                            if pending {
                                "Review changes"
                            } else {
                                "Project rules"
                            },
                        ),
                        (Page::Sleep, "Suggest rules"),
                    ];
                    let count = if self.desk.skills.allows_sleep() {
                        3
                    } else {
                        2
                    };
                    chrome::segments(ui, page, &pages[..count]);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(title(&heading)).truncate())
                        .on_hover_text(heading);
                });
            });
        });
        ui.add_space(4.);
        if *page == Page::Instructions {
            self.instructions(ui, ctx, p, id);
            return;
        }
        let sleep = *page == Page::Sleep;
        self.learning_panel(ui, ctx, p, id, sleep);
    }

    fn learning_panel(&mut self, ui: &mut Ui, ctx: &Context, p: Provider, id: &str, sleep: bool) {
        let folders = &self.desk.session().folders;
        if folders.is_empty() && !sleep {
            ui.label("Choose a working folder to use project rules.");
            return;
        }
        let project = self.desk.skills.project(folders);
        let pending = project.is_some_and(|project| project.pending(p, id));
        for folder in folders {
            ui.add(egui::Label::new(label(folder.display().to_string())).truncate())
                .on_hover_text(folder.display().to_string());
        }
        ui.add_space(4.);
        if sleep {
            self.sleep_settings(ui, ctx, pending);
        } else {
            self.review(ui, ctx, p, id);
        }
    }

    fn instructions(&mut self, ui: &mut Ui, ctx: &Context, p: Provider, id: &str) {
        section(ui, "Your instructions");
        ui.label(label("Saved for this model on this computer."));
        let field = ui.make_persistent_id(("macro", p, id));
        ui.add(
            caret::multiline(ui, field, &mut self.macro_form.text)
                .desired_width(f32::INFINITY)
                .desired_rows(5)
                .char_limit(4000)
                .hint_text("Write your own guidance for this model…"),
        );
        let valid = !self.macro_form.text.trim_start().starts_with('/');
        if !valid {
            ui.colored_label(colors().warn, "Use text instead of a slash command.");
        }
        preferences::setting_switch(
            ui,
            &mut self.macro_form.enabled,
            "Use for this model in this session",
        );
        let s = self.desk.session();
        if self.desk.skills.enabled && !s.folders.is_empty() {
            ui.add_enabled_ui(self.macro_form.enabled, |ui| {
                preferences::setting_switch(
                    ui,
                    &mut self.learning.editor.include_project,
                    "Include approved model rules and the shared project skill",
                );
            });
            ui.label(label("Review approved changes under Project rules."));
        }
        ui.label(label("New chats and model changes start off. Commands skip macros. Queues and schedules keep their original text."));
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(valid, primary("Save")).clicked() {
                self.save_macro(ctx, p, id);
            }
            if ui.button("Cancel").clicked() {
                self.dialog = Dialog::None;
            }
            if self.desk.macros[p as usize].contains_key(id) && ui.button("Remove macro").clicked()
            {
                self.desk.macros[p as usize].remove(id);
                self.macro_form = MacroForm::default();
                self.save_macro(ctx, p, id);
            }
        });
        if self.macro_form.enabled {
            let s = self.desk.session();
            let text = if self.learning.editor.include_project {
                self.desk
                    .skills
                    .compose(&s.folders, p, id, &self.macro_form.text)
            } else {
                self.macro_form.text.clone()
            };
            if s.draft.text.trim_start().starts_with('/') {
                ui.label(label("The current command will be sent without a macro."));
            } else if !text.trim().is_empty() {
                ui.label(label("Prompt preview"));
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(text).wrap());
                    ui.add_space(5.);
                    ui.add(
                        egui::Label::new(if s.draft.text.is_empty() {
                            label("Your prompt")
                        } else {
                            RichText::new(&s.draft.text)
                        })
                        .wrap(),
                    );
                });
            }
        }
    }

    fn sleep_settings(&mut self, ui: &mut Ui, ctx: &Context, pending: bool) {
        self.learning.stop_button(ui);
        if !self.learning.status.is_empty() {
            ui.add(
                egui::Label::new(label(&self.learning.status))
                    .wrap()
                    .selectable(true),
            );
        }
        ui.add_space(4.);
        self.idle_plan(ui, ctx);
        if self.desk.session().folders.is_empty() {
            ui.label("Choose a working folder to get suggestions.");
            return;
        }
        let ready = !self.learning.running() && !pending;
        let form = &mut self.learning.editor;
        let Some(plan) = &mut form.plan else { return };
        let before = (plan.source, form.recurring);
        ui.horizontal_wrapped(|ui| {
            ui.label("Use turns from");
            chrome::segments(
                ui,
                &mut plan.source,
                &[
                    (Some(BOTH[0]), BOTH[0].name()),
                    (Some(BOTH[1]), BOTH[1].name()),
                    (None, "Both"),
                ],
            );
            ui.label(label(format!("· {} chats", mode(plan))));
        });
        chrome::segments(
            ui,
            &mut form.recurring,
            &[(false, "Run once"), (true, "When idle")],
        );
        if before != (plan.source, form.recurring) {
            form.inspecting = None;
            form.consent = false;
            form.selected.clear();
        }
        if form.recurring {
            ui.label(format!("Send the newest 4–{} completed turns in this project, including future turns. Runs after 30 minutes idle in initd with no jobs or queue, at most once per 24 hours with new replies.", sources::LIMIT));
        } else {
            let pairs = sources::eligible(&self.desk, plan);
            if form
                .selected
                .iter()
                .any(|id| !pairs.iter().any(|pair| &pair.id == id))
            {
                form.selected.clear();
                form.consent = false;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} of {} recent turns selected",
                    form.selected.len(),
                    pairs.len()
                ));
                if !pairs.is_empty() && ui.button("Select all").clicked() {
                    form.selected = pairs.iter().map(|pair| pair.id.clone()).collect();
                    form.consent = false;
                }
                if !form.selected.is_empty() && ui.button("Clear selection").clicked() {
                    form.selected.clear();
                    form.consent = false;
                }
            });
            ScrollArea::vertical()
                .id_salt("sleep turns")
                .max_height(136.)
                .show(ui, |ui| {
                    for pair in &pairs {
                        ui.push_id(&pair.id, |ui| {
                            ui.horizontal(|ui| {
                                let mut checked = form.selected.contains(&pair.id);
                                if theme::checkbox(ui, &mut checked, pair.provider.name()).changed()
                                {
                                    form.consent = false;
                                    if checked {
                                        form.selected.insert(pair.id.clone());
                                    } else {
                                        form.selected.remove(&pair.id);
                                    }
                                }
                                let open = form.inspecting.as_ref() == Some(&pair.id);
                                if ui.button(if open { "Hide" } else { "View" }).clicked() {
                                    form.inspecting = (!open).then(|| pair.id.clone());
                                }
                                ui.add(
                                    egui::Label::new(
                                        pair.user.body.lines().next().unwrap_or_default(),
                                    )
                                    .truncate(),
                                );
                            });
                            if form.inspecting.as_ref() == Some(&pair.id) {
                                caret::wrapped(ui, &pair.user.body);
                                ui.separator();
                                caret::wrapped(ui, &pair.reply.body);
                                ui.separator();
                            }
                        });
                    }
                });
            ui.label(label(if pairs.is_empty() {
                "No eligible chat pairs since the latest context clear. Suggestions need four distinct turns."
            } else {
                "Select at least four distinct turns. Use View to check the full text before sharing."
            }));
        }
        let plan = plan.clone();
        if plan.source != Some(plan.provider) {
            ui.colored_label(
                colors().warn,
                format!(
                    "Cross-provider sharing sends {} transcript text to {}.",
                    crate::model::other(plan.provider).name(),
                    plan.provider.name()
                ),
            );
        }
        inset().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(format!("{} · {}", plan.provider.name(), plan.model));
            ui.label(
                "The provider receives prompt and reply text, approved rules and the shared skill.",
            );
            ui.label(
                label(format!(
                    "Redaction can miss secrets. Up to {} CLI calls may incur charges.",
                    runner::CALLS
                ))
                .color(colors().warn),
            );
        });
        if pending {
            ui.label(label("Review pending changes before asking for more."));
        }
        let recurring = form.recurring;
        theme::checkbox(
            ui,
            &mut form.consent,
            if recurring {
                "I allow daily sharing and usage for this project"
            } else {
                "I allow sharing these selected turns and using my account once"
            },
        );
        let eligible = if recurring {
            self.desk.skills.idle.is_none()
        } else {
            form.selected.len() >= runner::MIN_TURNS
        };
        if ui
            .add_enabled(
                ready && eligible && form.consent,
                primary(if recurring {
                    "Suggest when idle"
                } else {
                    "Suggest now"
                }),
            )
            .clicked()
        {
            if recurring {
                form.consent = false;
                self.desk.skills.idle = Some(plan);
                if !self.save_now() {
                    self.desk.skills.idle = None;
                    self.learning.status = "Save failed. Suggestions when idle stay off.".into();
                }
            } else {
                let selected = form.selected.clone();
                if let Err(e) = self.start_sleep(ctx, plan, selected, false) {
                    self.learning.status = e.to_string();
                }
            }
        }
    }
}

fn names(folders: &[PathBuf]) -> String {
    let names: Vec<_> = folders.iter().map(|path| file_name(path)).collect();
    names.join(", ")
}

fn mode(plan: &Plan) -> &'static str {
    if plan.freehand {
        "FreeHand"
    } else {
        "Ordinary"
    }
}
