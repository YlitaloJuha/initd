use super::*;
use crate::{locations::Location, model::Session};

enum Action {
    Open(PathBuf),
    Jump(Location),
    Share(Provider, String),
    Discard,
    Accept(Provider),
}

impl App {
    pub(super) fn transcript(&mut self, ui: &mut Ui, ctx: &Context, duet: bool) {
        let index = self.desk.active;
        let mut action = None;
        ScrollArea::vertical()
            .id_salt(("chat", index, duet))
            .stick_to_bottom(!duet)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !duet && self.desk.session().history.is_empty() {
                    self.welcome(ui, ctx);
                }
                let session = self.desk.session();
                if !duet {
                    history(
                        ui,
                        session,
                        self.show_history.entry(index).or_insert(60),
                        &mut action,
                    );
                }
                if let Some(job) = self.jobs.get_mut(&index) {
                    if duet {
                        ui.label(title("Duet"));
                        if let Some(prompt) = session.history.iter().rev().find(|e| e.input) {
                            ui.add(egui::Label::new(&prompt.body).wrap());
                            macros(ui, prompt);
                        }
                        ui.add_space(6.);
                        if let Some(r) = &job.review {
                            if let Some(msg) = &job.conflict {
                                ui.colored_label(WARN, msg);
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Discard both").clicked() {
                                    action = Some(Action::Discard);
                                }
                                ui.label(label(
                                    "Keep applies the chosen provider’s complete set of changes.",
                                ));
                            });
                            file_picker(ui, r, &mut job.compare_file);
                        }
                    }
                    if duet && ui.available_width() >= 600. {
                        ui.columns(2, |cols| {
                            for p in BOTH {
                                side(&mut cols[p as usize], p, job, &mut action);
                            }
                        });
                    } else {
                        for &p in job.route.providers() {
                            side(ui, p, job, &mut action);
                        }
                    }
                }
            });
        match action {
            None => {}
            Some(Action::Jump(loc)) => self.open_at(ctx, loc.path.clone(), Some(loc)),
            Some(Action::Open(p)) => self.open_file(ctx, p),
            Some(Action::Share(p, text)) => {
                let s = self.desk.session_mut();
                s.order.route = Route::Single(p);
                s.draft.text = text;
                self.focus_prompt = true;
                self.changed(ctx);
            }
            Some(Action::Discard) => {
                let failed = self.jobs[&index]
                    .review
                    .as_ref()
                    .is_some_and(|r| r.errors.iter().any(Option::is_some));
                self.jobs.remove(&index);
                let s = self.desk.session_mut();
                s.note("Both results discarded.", false);
                s.finish(!failed);
                self.save_now();
                ctx.request_repaint();
            }
            Some(Action::Accept(p)) => {
                let review = self.jobs[&index].review.as_ref().unwrap();
                let blocked = self.explorer.iter().find_map(|(&i, ex)| {
                    ex.docs
                        .iter()
                        .filter(|d| d.dirty())
                        .map(|d| &d.path)
                        .chain(&ex.saving)
                        .find(|path| review.affects(p, path))
                        .map(|path| (self.desk.sessions[i].name(), file_name(path)))
                });
                if let Some((session, file)) = blocked {
                    self.notice =
                        format!("Save or close {file} in “{session}” before keeping this result.");
                } else if let Err(e) = self.jobs.get_mut(&index).unwrap().accept(p, ctx.clone()) {
                    self.notice = e.to_string();
                } else {
                    self.notice.clear();
                }
            }
        }
    }
}

fn history(ui: &mut Ui, s: &Session, show: &mut usize, action: &mut Option<Action>) {
    if s.history.len() > *show && ui.button("Load earlier messages").clicked() {
        *show += 60;
    }
    for (n, entry) in s
        .history
        .iter()
        .enumerate()
        .skip(s.history.len().saturating_sub(*show))
    {
        ui.push_id(n, |ui| {
            ui.add_space(8.);
            let line = if entry.input {
                card().fill(PROMPT).stroke(Stroke::NONE)
            } else {
                Frame::new().inner_margin(6)
            };
            line.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let colour = if entry.failed {
                        WARN
                    } else if entry.input {
                        MUTED
                    } else {
                        BLUE
                    };
                    ui.label(RichText::new(&entry.author).strong().color(colour));
                    if !entry.body.is_empty() && ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(entry.body.clone());
                    }
                    if !entry.failed
                        && !entry.input
                        && s.draft.text.is_empty()
                        && s.draft.images.is_empty()
                    {
                        let other = match entry.author.as_str() {
                            "Claude" => Some(Provider::Codex),
                            "Codex" => Some(Provider::Claude),
                            _ => None,
                        };
                        if let Some(other) = other
                            && ui
                                .small_button(format!("Ask {}", other.name()))
                                .on_hover_text(
                                    "Place this reply in an editable draft. Nothing is sent yet.",
                                )
                                .clicked()
                        {
                            *action = Some(Action::Share(other, entry.body.clone()));
                        }
                    }
                });
                macros(ui, entry);
                if !entry.body.is_empty() {
                    if entry.input || entry.failed {
                        ui.add(egui::Label::new(&entry.body).wrap().selectable(true));
                    } else {
                        answer(ui, &entry.body);
                    }
                }
                for question in &entry.questions {
                    if !entry.body.contains(&question.title) {
                        ui.add(egui::Label::new(RichText::new(&question.title).strong()).wrap());
                    }
                    ui.horizontal_wrapped(|ui| {
                        for option in &question.options {
                            if ui
                                .add_enabled(
                                    !entry.failed
                                        && s.draft.text.is_empty()
                                        && s.draft.images.is_empty(),
                                    Button::new(option),
                                )
                                .on_hover_text("Draft this answer for Codex")
                                .clicked()
                            {
                                *action = Some(Action::Share(
                                    Provider::Codex,
                                    format!("{}\n{}", question.title, option),
                                ));
                            }
                        }
                    });
                }
                if !entry.locations.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for loc in &entry.locations {
                            if ui
                                .link(format!("{}:{}", file_name(&loc.path), loc.line))
                                .on_hover_text(loc.path.display().to_string())
                                .clicked()
                            {
                                *action = Some(Action::Jump(loc.clone()));
                            }
                        }
                    });
                }
                if !entry.files.is_empty() {
                    let group = if entry.input {
                        "Attachments"
                    } else {
                        "Files and media"
                    };
                    egui::CollapsingHeader::new(format!("{group}   {}", entry.files.len())).show(
                        ui,
                        |ui| {
                            for path in &entry.files {
                                let name = file_name(path);
                                let name = if name.len() == 68 && name.ends_with(".png") {
                                    format!("Image · {}", name.chars().take(8).collect::<String>())
                                } else {
                                    name
                                };
                                if ui
                                    .link(name)
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    *action = Some(Action::Open(path.clone()));
                                }
                            }
                        },
                    );
                }
            });
        });
    }
}
fn macros(ui: &mut Ui, entry: &Entry) {
    for (p, prefix) in &entry.macros {
        egui::CollapsingHeader::new(format!("{} macro", p.name())).show(ui, |ui| {
            ui.add(egui::Label::new(prefix).wrap().selectable(true));
        });
    }
}
fn answer(ui: &mut Ui, text: &str) {
    // Split fenced code only. No HTML, URL previews or remote image requests.
    for (i, part) in text.split("\x60\x60\x60").enumerate() {
        if part.trim().is_empty() {
            continue;
        }
        if i % 2 == 0 {
            ui.add(egui::Label::new(part.trim_end()).wrap().selectable(true));
        } else {
            let (lang, code) = part.split_once('\n').unwrap_or(("", part));
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(label(lang));
                    if ui.small_button("Copy code").clicked() {
                        ui.ctx().copy_text(code.into());
                    }
                });
                ui.add(
                    egui::Label::new(RichText::new(code.trim_end()).monospace())
                        .selectable(true)
                        .wrap(),
                );
            });
        }
    }
}

fn file_picker(ui: &mut Ui, review: &crate::duet::Review, selected: &mut usize) {
    let files = &review.files;
    if files.is_empty() {
        return;
    }
    let total = files.len();
    let status = |file: &crate::duet::Compared| {
        if review.errors.iter().any(Option::is_some) {
            "One result available"
        } else if file.same {
            "Same change"
        } else if file.sides[0].is_none() {
            "Codex only"
        } else if file.sides[1].is_none() {
            "Claude only"
        } else {
            "Different changes"
        }
    };
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if total > 1 {
            if ui.button("Previous").clicked() {
                *selected = (*selected + total - 1) % total;
            }
            ui.label(label(format!("{} / {total}", *selected + 1)));
            if ui.button("Next").clicked() {
                *selected = (*selected + 1) % total;
            }
        }
        let current = &files[*selected];
        let name = chrome::short(
            &current.name,
            if ui.max_rect().width() < 580. { 29 } else { 52 },
        );
        let button = chrome::control(
            ui,
            Some(Icon::File),
            &name,
            FG,
            total > 1,
            egui::FontId::monospace(12.),
        )
        .on_hover_text(&current.name);
        if total > 1 {
            egui::Popup::menu(&button).show(|ui| {
                ui.set_width(430.);
                ScrollArea::vertical()
                    .max_height(280.)
                    .show_rows(ui, 24., total, |ui, range| {
                        for i in range {
                            let file = &files[i];
                            let name =
                                format!("{}   ·   {}", chrome::short(&file.name, 40), status(file));
                            if ui
                                .selectable_value(selected, i, name)
                                .on_hover_text(&file.name)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    });
            });
        }
        ui.label(label(status(&files[*selected])));
    });
}

fn side(ui: &mut Ui, p: Provider, job: &Job, action: &mut Option<Action>) {
    let i = p as usize;
    let live = &job.sides[i];
    if !live.requests.is_empty() && live.answer.is_empty() {
        return;
    }
    ui.push_id(p, |ui| {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(title(p.name()));
                if let Some(r) = &job.review
                    && r.errors[i].is_none()
                {
                    let count = r.changes[i].len();
                    ui.label(label(if count == 1 {
                        "1 changed file".into()
                    } else {
                        format!("{count} changed files")
                    }));
                }
                if !live.answer.is_empty() && ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(live.answer.clone());
                }
            });
            if let Some(r) = &job.review {
                if let Some(err) = &r.errors[i] {
                    ui.colored_label(WARN, err);
                } else if let Some(file) = r.files.get(job.compare_file) {
                    if let Some(n) = file.sides[i] {
                        let item = &r.changes[i][n];
                        ui.add(egui::Label::new(label(&item.label)).truncate())
                            .on_hover_text(&item.label);
                        let mut layout = egui::text::LayoutJob::default();
                        for line in item.diff.split_inclusive('\n') {
                            let ink = if line.starts_with('+') {
                                GOOD
                            } else if line.starts_with('-') {
                                RED
                            } else {
                                MUTED
                            };
                            layout.append(
                                line,
                                0.,
                                egui::TextFormat {
                                    font_id: egui::FontId::monospace(12.5),
                                    color: ink,
                                    line_height: Some(18.),
                                    ..Default::default()
                                },
                            );
                        }
                        Frame::new()
                            .fill(CANVAS)
                            .corner_radius(5)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ScrollArea::vertical()
                                    .id_salt(("diff", n))
                                    .max_height(320.)
                                    .show(ui, |ui| {
                                        if layout.text.is_empty() {
                                            ui.label(label("Empty file"));
                                        } else {
                                            ui.add(
                                                egui::Label::new(layout).wrap().selectable(true),
                                            );
                                        }
                                    });
                            });
                    } else {
                        ui.label(label("No changes to this file."));
                    }
                }
            } else if live.requests.is_empty() {
                ui.label(label(if live.activity.is_empty() {
                    "Preparing…"
                } else {
                    &live.activity
                }));
            }
            if !live.answer.is_empty() {
                answer(ui, &live.answer);
            }
            if let Some(r) = &job.review
                && r.errors[i].is_none()
            {
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    if ui.add(primary(&format!("Keep {}", p.name()))).clicked() {
                        *action = Some(Action::Accept(p));
                    }
                });
            }
        });
    });
}
