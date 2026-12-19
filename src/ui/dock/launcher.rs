use super::*;
use egui::{Align2, StrokeKind, pos2};

pub(super) const TOOLS: [(Key, &str, Icon, Launch); 4] = [
    (Key::Num4, "Side chat", Icon::Chat, Launch::Chat),
    (Key::Num5, "Terminal", Icon::Terminal, Launch::Terminal),
    (Key::Num6, "Browser", Icon::Globe, Launch::Browser),
    (Key::Num7, "Notes", Icon::File, Launch::Notes),
];

pub(super) struct Launcher {
    query: String,
    focus: bool,
    error: String,
}
impl Launcher {
    pub(super) fn new() -> Self {
        Self {
            query: String::new(),
            focus: true,
            error: String::new(),
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        id: u64,
        app: &mut App,
        active_pane: bool,
    ) -> Option<Action> {
        let area = ui.available_rect_before_wrap();
        let width = (area.width() - 32.).min(636.);
        let compact = area.height() < 250.;
        let height = if compact { 135. } else { 228. };
        let start = pos2(
            area.center().x - width * 0.5,
            area.top() + ((area.height() - height) * 0.43).max(4.),
        );
        let box_rect = Rect::from_min_max(start, pos2(start.x + width, area.bottom()));
        let mut layer = ui.new_child(egui::UiBuilder::new().max_rect(box_rect));
        let ui = &mut layer;
        let mut action = None;
        let ctx = ui.ctx().clone();
        let edit = Frame::new()
            .fill(colors().border)
            .corner_radius(26)
            .inner_margin(egui::Margin::symmetric(16, if compact { 6 } else { 13 }))
            .show(ui, |ui| {
                ui.set_width(width - 32.);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(21., 22.), Sense::hover());
                    Icon::Search.draw(ui.painter(), r.center(), 17., colors().muted);
                    ui.add(
                        TextEdit::singleline(&mut self.query)
                            .id(edit_id(id))
                            .frame(false)
                            .vertical_align(Align::Center)
                            .desired_width(f32::INFINITY)
                            .hint_text("Search files or enter a URL"),
                    )
                })
                .inner
            })
            .inner;
        if self.focus {
            edit.request_focus();
            self.focus = false;
        }
        if edit.changed() {
            self.error.clear();
        }
        let text = self.query.trim();
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if !text.is_empty() {
            let q = text.to_lowercase();
            let ws = &app.explorer[&app.desk.active].workspace;
            let files = ws
                .files
                .iter()
                .filter_map(|path| {
                    let relative = ws.roots.iter().find_map(|r| path.strip_prefix(r).ok())?;
                    let name = relative.to_string_lossy().replace('\\', "/");
                    name.to_lowercase()
                        .contains(&q)
                        .then_some((name, path.clone()))
                })
                .take(8)
                .collect::<Vec<_>>();
            let link = browser::url(text);
            let mut selected = None;
            let mut go = false;
            ScrollArea::vertical()
                .max_height(ui.available_height())
                .show(ui, |ui| {
                    if let Ok(url) = &link
                        && row(
                            ui,
                            format!("Open   {}", chrome::short(url, 68)),
                            files.is_empty(),
                        )
                        .clicked()
                    {
                        go = true;
                    }
                    for (i, (name, path)) in files.iter().enumerate() {
                        if row(ui, name, i == 0).clicked() {
                            selected = Some(path.clone());
                        }
                    }
                    if !self.error.is_empty() {
                        ui.colored_label(colors().warn, &self.error);
                    }
                });
            if enter && !text.contains("://") {
                selected = files.first().map(|(_, p)| p.clone());
            }
            if let Some(path) = selected {
                self.query.clear();
                app.open_file(&ctx, path);
                return Some(Action::Hide);
            }
            if enter || go {
                match link {
                    Ok(url) => return Some(Action::Replace(Launch::Browser, url)),
                    Err(e) => {
                        self.error = e;
                        edit.request_focus();
                    }
                }
            }
            return None;
        }
        if enter {
            return Some(Action::Replace(Launch::Browser, String::new()));
        }
        ui.add_space(if compact { 4. } else { 26. });
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Open")
                    .family(bold())
                    .color(colors().muted)
                    .size(13.),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let options = Icon::More.button(ui, 22., false, "More actions");
                egui::Popup::menu(&options).show(|ui| {
                    if ui.button("Search all files and actions").clicked() {
                        app.open_palette();
                        ui.close();
                    }
                });
            });
        });
        if !compact {
            ui.add_space(8.);
        }
        let gap = if width < 390. { 5. } else { 10. };
        let w = (width - 3. * gap) / 4.;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (key, name, icon, what) in TOOLS {
                let (r, response) = ui
                    .allocate_exact_size(vec2(w, if compact { 62. } else { 94. }), Sense::click());
                let hot = response.hovered() || response.has_focus();
                let pad = if w < 96. { 8. } else { 21. };
                ui.painter().rect_filled(
                    r,
                    15.,
                    if hot {
                        colors().border
                    } else {
                        colors().select
                    },
                );
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        r,
                        15.,
                        Stroke::new(1_f32, colors().accent),
                        StrokeKind::Inside,
                    );
                }
                icon.draw(
                    ui.painter(),
                    r.min + vec2(pad + 8., r.height() * 0.33),
                    16.,
                    colors().fg,
                );
                ui.painter().text(
                    r.left_bottom() + vec2(pad, -r.height() * 0.33),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::new(if w < 85. { 11.5 } else { 13. }, bold()),
                    colors().fg,
                );
                if active_pane && hints::workspace(&ctx) {
                    hints::badge(&ctx, r.right_top() + vec2(-17., 17.), key.name());
                }
                if art::named(response, name)
                    .on_hover_text(shortcut(key.name()))
                    .clicked()
                {
                    action = Some(Action::Replace(what, String::new()));
                }
            }
        });
        action
    }
}
pub(super) fn notes(ui: &mut Ui, id: u64, text: &mut String, app: &mut App) {
    Frame::new().inner_margin(10).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(label("Temporary note"));
            if ui
                .add_enabled(!text.trim().is_empty(), Button::new("Add to chat"))
                .clicked()
            {
                append(app, ui.ctx(), text);
            }
        });
        ui.separator();
        ScrollArea::vertical().show(ui, |ui| {
            ui.add(
                TextEdit::multiline(text)
                    .id(edit_id(id))
                    .hint_text("Write a note…")
                    .frame(false)
                    .desired_width(f32::INFINITY)
                    .desired_rows(12),
            );
        });
    });
}

pub(super) fn chat(ui: &mut Ui, id: u64, index: usize, app: &mut App) {
    let ctx = ui.ctx().clone();
    Frame::new().inner_margin(10).show(ui, |ui| {
        if index == app.desk.active {
            ui.label(label("This conversation is open in the main chat."));
            return;
        }
        let mut activate = false;
        let mut send = false;
        let mut changed = false;
        let pending = app
            .session_jobs(index)
            .any(|job| job.sides.iter().any(|side| !side.requests.is_empty()));
        let mut order = app.desk.chat_order(&app.desk.sessions[index]);
        let s = &mut app.desk.sessions[index];
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if pending {
                    "Review request"
                } else {
                    "Open in main chat"
                })
                .clicked()
            {
                activate = true;
            }
            if let Some(job) = app.jobs.get_mut(&index)
                && ui.button("Stop").clicked()
            {
                job.stop();
            }
            ui.label(label(
                s.folders.first().map_or_else(String::new, |p| file_name(p)),
            ));
        });
        let locked = s.interrupted
            || s.paused
            || s.order
                .route
                .providers()
                .iter()
                .any(|p| s.order.profiles[*p as usize].unrestricted())
            || !s.draft.images.is_empty()
            || !s.draft.markdown.is_empty()
            || app.documents.pending(s);
        if locked {
            ui.label(label(
                "Continue in the main chat to review settings or attachments.",
            ));
        } else {
            egui::TopBottomPanel::bottom(egui::Id::new(("side composer", id)))
                .frame(
                    Frame::new()
                        .fill(colors().bar)
                        .inner_margin(6)
                        .corner_radius(8),
                )
                .show_inside(ui, |ui| {
                    let edit = edit_id(id);
                    if ui.memory(|m| m.has_focus(edit)) {
                        send = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                    }
                    ScrollArea::vertical().max_height(66.).show(ui, |ui| {
                        changed |= ui
                            .add(
                                TextEdit::multiline(&mut s.draft.text)
                                    .frame(false)
                                    .id(edit)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(2)
                                    .hint_text("Message side chat…"),
                            )
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        for p in BOTH {
                            changed |= ui
                                .selectable_value(&mut s.order.route, Route::Single(p), p.name())
                                .changed();
                        }
                        if !s.queue.is_empty() {
                            ui.label(label(format!("{} queued", s.queue.len())));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            send |= Icon::Send
                                .button(ui, 24., false, "Send to side chat")
                                .clicked();
                        });
                    });
                    if order.route != s.order.route {
                        order.route = s.order.route;
                        let p = order.primary();
                        if order.freehand() {
                            order.profiles[p as usize].freehand_meter = s.freehand_meter(p);
                        }
                    }
                    ui.add(egui::Label::new(label(order.describe())).truncate());
                });
        }
        ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
            if s.history.is_empty() {
                ui.label(label("A separate conversation in the same folders."));
            }
            for e in s.history.iter().skip(s.history.len().saturating_sub(50)) {
                ui.label(label(&e.author).color(if e.failed {
                    colors().red
                } else {
                    colors().blue
                }));
                ui.add(egui::Label::new(&e.body).wrap());
                ui.add_space(6.);
            }
            if let Some(job) = app.jobs.get(&index) {
                for &p in job.route.providers() {
                    let side = &job.sides[p as usize];
                    ui.label(label(&side.activity));
                    ui.add(egui::Label::new(&side.answer).wrap());
                }
            }
        });
        if send && !s.draft.text.trim().is_empty() {
            let result = (|| -> Result<()> {
                ensure!(
                    !app.workflows
                        .get(&index)
                        .is_some_and(workflows::Board::active),
                    "A workflow is active. Open the main chat to review it or queue this prompt."
                );
                ensure!(
                    matches!(
                        model::command(&s.draft.text, s.order.route),
                        Command::Prompt
                    ) && !s.draft.text.trim_start().starts_with('/'),
                    "Open the main chat for slash commands."
                );
                let p = Pending {
                    order,
                    draft: s.draft.clone(),
                };
                Prepared::from(&p, s, &app.setup.info)?;
                // As in the main chat, Enter never leaves a prompt waiting.
                s.send_now(p)?;
                s.draft = Draft::default();
                Ok(())
            })();
            if let Err(e) = result {
                app.notice = e.to_string();
            }
            changed = true;
            ctx.request_repaint();
        }
        if changed {
            app.changed(&ctx);
        }
        if activate {
            app.activate(&ctx, index);
        }
    });
}
