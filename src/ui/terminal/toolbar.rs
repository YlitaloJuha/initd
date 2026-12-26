use super::*;
use egui::{Align, Layout};

pub(super) enum Action {
    None,
    Find,
    CloseFind,
    Restart,
    Interrupt,
    Copy,
    AddSelection,
    Report(String),
    Paste,
    CancelPaste,
}

impl Terminal {
    pub(super) fn toolbar(&mut self, ui: &mut Ui, find_id: Id, focus_find: bool) -> Action {
        let c = colors();
        let mut action = Action::None;
        if let Some(paste) = &self.paste {
            let preview = paste.chars().take(500).collect::<String>();
            let room = ui.available_height();
            inset()
                .stroke(Stroke::new(1_f32, c.warn))
                .inner_margin(7)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        label(format!(
                            "Pasting {} lines may run commands immediately.",
                            paste.lines().count()
                        ))
                        .color(c.warn),
                    );
                    if room > 180. {
                        ScrollArea::vertical()
                            .max_height((room - 155.).min(88.))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&preview).monospace().size(12.))
                                        .wrap(),
                                );
                                if preview.len() < paste.len() {
                                    ui.label(label("Preview truncated"));
                                }
                            });
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            action = Action::CancelPaste;
                        }
                        // All of the lines could be higher than the window.
                        let mut hint: Vec<_> = preview.lines().take(8).collect();
                        if hint.join("\n").len() < paste.trim_end().len() {
                            hint.push("…");
                        }
                        let hint = hint.join("\n");
                        if ui.add(primary("Paste")).on_hover_text(hint).clicked() {
                            action = Action::Paste;
                        }
                    });
                });
            return action;
        }
        ui.horizontal(|ui| {
            ui.set_height(34.);
            ui.add_space(5.);
            action = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| self.controls(ui))
                .inner;
        });
        if let Some(find) = &mut self.find {
            ui.horizontal(|ui| {
                ui.set_height(32.);
                ui.add_space(5.);
                if find.bar(ui, find_id, focus_find) {
                    action = Action::CloseFind;
                }
            });
        }
        action
    }

    fn controls(&self, ui: &mut Ui) -> Action {
        let c = colors();
        let mut action = Action::None;
        let exit = self.shell.as_ref().and_then(|shell| shell.exit.as_ref());
        let exit = exit.map(|(Ok(text) | Err(text))| text.as_str());
        ui.spacing_mut().item_spacing.x = 3.;
        ui.add_space(3.);
        // A double-click on Ctrl+C must not also start again what it ended.
        let repeated = repeated(ui);
        if exit.is_some() {
            let again = if self.job.is_some() {
                "Run again"
            } else {
                "Restart"
            };
            if ui.button(again).clicked() && !repeated {
                action = Action::Restart;
            }
        } else if interrupt(ui) {
            action = Action::Interrupt;
        }
        ui.add_space(2.);
        let copied = ui.input(|i| i.time) < self.copied_until;
        let copy = if copied { Icon::Check } else { Icon::Copy };
        let hint = if copied {
            "Copied"
        } else {
            "Copy selection or visible screen. Drag to copy text or double-click to copy a row."
        };
        if copy.button(ui, 26., copied, hint).clicked() {
            action = Action::Copy;
        }
        if Icon::Search
            .button(
                ui,
                26.,
                self.find.is_some(),
                &format!("Find in terminal · {}", shortcut("F")),
            )
            .clicked()
        {
            action = Action::Find;
        }
        if self.selection.is_some() {
            if add_to_chat(ui, "Append the selection to your draft without sending") {
                action = Action::AddSelection;
            }
        } else if (exit.is_none() || self.job.is_some())
            && let Some(shell) = &self.shell
            && let Some(failed) = &shell.screen.lock().unwrap().callbacks().tracker.failure
        {
            let hint = format!(
                "{}\nAppend the command, exit code and output to your draft. \
                        Check for secrets before sending.",
                failed.command
            );
            if add_to_chat(ui, &hint) {
                action = Action::Report(failed.report.clone());
            }
            ui.add_space(3.);
            let code = exit.map_or_else(|| format!("Exit {}", failed.code), str::to_owned);
            ui.label(label(code).color(c.red))
                .on_hover_text(&failed.command);
            if ui.available_width() >= 34. {
                ui.add(
                    egui::Label::new(RichText::new(&failed.command).monospace().size(12.))
                        .truncate(),
                )
                .on_hover_text(&failed.command);
                return action;
            }
        }
        self.status(ui, exit, copied);
        action
    }

    fn status(&self, ui: &mut Ui, exit: Option<&str>, copied: bool) {
        let c = colors();
        let space = ui.available_width();
        if space < 52. {
            return;
        }
        ui.allocate_ui_with_layout(
            vec2(space, 26.),
            Layout::left_to_right(Align::Center),
            |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12., 16.), Sense::hover());
                let dot = if exit.is_some() { c.muted } else { c.good };
                ui.painter()
                    .circle_filled(r.center(), 6., mix(c.surface, dot, 0.12));
                ui.painter().circle_filled(r.center(), 3.4, dot);
                ui.add_space(2.);
                if let Some(status) = exit {
                    ui.add(egui::Label::new(label(status)).truncate())
                        .on_hover_text(status);
                } else if !self.notice.is_empty() {
                    ui.add(egui::Label::new(label(&self.notice).color(c.warn)).truncate())
                        .on_hover_text(&self.notice);
                } else if copied {
                    ui.label(label("Copied").color(c.good));
                } else if let Some(job) = &self.job {
                    ui.add(egui::Label::new(label(&job.command)).truncate())
                        .on_hover_text(format!("Runs in {}", self.cwd.display()));
                } else {
                    if space > 165. {
                        ui.label(RichText::new(SHELL).family(bold()).size(12.5).color(c.fg));
                        ui.add_space(4.);
                        ui.label(label("/"));
                        ui.add_space(4.);
                    }
                    ui.add(egui::Label::new(label(file_name(&self.cwd))).truncate())
                        .on_hover_text(format!("Started in {}", self.cwd.display()));
                }
            },
        );
    }
}

fn add_to_chat(ui: &mut Ui, hint: &str) -> bool {
    ui.add(Button::new(RichText::new("Add to chat").size(12.)).min_size(vec2(80., 24.)))
        .tip(hint)
        .clicked()
}

fn interrupt(ui: &mut Ui) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(63., 24.), Sense::click());
    let c = colors();
    let hot = resp.hovered() || resp.has_focus();
    let ink = if hot { c.red } else { c.muted };
    let p = ui.painter();
    choice_background(ui, r, &resp, false, c.bar);
    p.rect_filled(
        Rect::from_center_size(r.left_center() + vec2(12., 0.), vec2(7., 7.)),
        2.,
        ink,
    );
    p.text(
        r.left_center() + vec2(21., 0.),
        Align2::LEFT_CENTER,
        "Ctrl+C",
        FontId::proportional(11.5),
        ink,
    );
    art::named(resp, "Interrupt running command · Ctrl+C").clicked()
}
