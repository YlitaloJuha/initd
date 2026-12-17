use super::*;
use std::collections::BTreeSet;

fn popover(ui: &Ui) -> Frame {
    Frame::popup(ui.style())
        .corner_radius(13)
        .inner_margin(10)
        .stroke(Stroke::new(1_f32, BORDER))
        .fill(Color32::from_rgb(19, 19, 21))
}

fn mode(id: &str) -> (Icon, &'static str) {
    match id {
        "read-only" => (Icon::Lock, "Read project files without writing changes."),
        "plan" => (
            Icon::File,
            "Explore the project and plan changes before editing.",
        ),
        "manual" | "untrusted" => (Icon::Lock, "Ask before actions that need your approval."),
        "acceptEdits" => (
            Icon::Pencil,
            "Accept file edits. Other tools may still ask.",
        ),
        "on-request" => (Icon::Pencil, "Edit the workspace and ask for extra access."),
        "never" => (
            Icon::Shield,
            "Work inside the workspace. Deny requests for more access.",
        ),
        "dontAsk" => (Icon::Shield, "Deny tools that would require a prompt."),
        "auto" => (
            Icon::Sparkle,
            "Let Claude review tool requests automatically.",
        ),
        "danger-full-access" | "bypassPermissions" => (
            Icon::Unlocked,
            "Allow commands and edits without approval prompts.",
        ),
        _ => (Icon::Lock, "Check the provider’s available permissions."),
    }
}

pub(super) fn permissions(
    ui: &mut Ui,
    p: Provider,
    profile: &mut model::Profile,
    info: &Installation,
    dialog: &mut Dialog,
    full: bool,
) {
    let auto = info.models.iter().any(|m| m.id == profile.model && m.auto);
    let modes = p
        .modes()
        .iter()
        .copied()
        .filter(|(id, _)| *id != "auto" || auto)
        .collect::<Vec<_>>();
    let current = modes
        .iter()
        .position(|(id, _)| *id == profile.mode)
        .unwrap_or(0);
    let (id, name) = modes[current];
    let icon = mode(id).0;
    let ink = if profile.unrestricted() { WARN } else { MUTED };
    let button = if full {
        chrome::control(
            ui,
            Some(icon),
            if id == "never" {
                "Workspace · deny"
            } else {
                name
            },
            ink,
            false,
            FontId::proportional(12.5),
        )
        .on_hover_text("Permissions")
    } else {
        let r = icon.button(ui, 28., false, &format!("Permissions · {name}"));
        if profile.unrestricted() {
            icon.draw(ui.painter(), r.rect.center(), 16., WARN);
        }
        r
    };
    egui::Popup::menu(&button)
        .id(egui::Id::new("composer permissions"))
        .frame(popover(ui))
        .show(|ui| {
            ui.set_width(296.);
            ui.label(label("Permissions").family(bold()));
            ui.add_space(4.);
            let mut show = current;
            let mut chosen = None;
            Frame::new()
                .fill(SELECT)
                .corner_radius(9)
                .inner_margin(3)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.;
                        let w = (ui.available_width() + 1.) / modes.len() as f32 - 1.;
                        for (i, &(mode_id, title)) in modes.iter().enumerate() {
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(w, 30.), egui::Sense::click());
                            if resp.hovered() || resp.has_focus() {
                                show = i;
                            }
                            if i == current || resp.hovered() || resp.has_focus() {
                                ui.painter().rect_filled(
                                    r,
                                    7.,
                                    if i == current {
                                        Color32::from_gray(62)
                                    } else {
                                        BORDER
                                    },
                                );
                            }
                            mode(mode_id).0.draw(
                                ui.painter(),
                                r.center(),
                                17.,
                                if i == current || resp.hovered() {
                                    FG
                                } else {
                                    MUTED
                                },
                            );
                            if art::named(resp, title).clicked() {
                                chosen = Some(mode_id);
                            }
                        }
                    });
                });
            let (id, name) = modes[show];
            ui.add_space(3.);
            ui.label(
                RichText::new(name)
                    .size(15.)
                    .color(if mode(id).0 == Icon::Unlocked {
                        WARN
                    } else {
                        FG
                    }),
            );
            ui.allocate_ui(vec2(296., 35.), |ui| {
                ui.add(egui::Label::new(RichText::new(mode(id).1).size(13.).color(MUTED)).wrap());
            });
            if let Some(id) = chosen {
                if matches!(id, "danger-full-access" | "bypassPermissions") {
                    *dialog = Dialog::Unsafe(p, id.into());
                } else {
                    profile.mode = id.to_owned();
                }
                ui.close();
            }
        });
}

#[derive(Default, Clone)]
struct Filter {
    query: String,
    starred: bool,
    side: usize,
}

pub(super) struct Picker<'a> {
    pub order: &'a mut model::Order,
    pub info: &'a [Installation; 2],
    pub stars: &'a mut [BTreeSet<String>; 2],
    pub dialog: &'a mut Dialog,
    pub edit_macro: &'a mut Option<Provider>,
}
impl Picker<'_> {
    pub fn show(&mut self, ui: &mut Ui, available: f32) -> bool {
        let caption = match self.order.route {
            Route::Duet => "Duet".to_string(),
            Route::Single(p) => {
                let prof = &self.order.profiles[p as usize];
                let name = self.info[p as usize]
                    .models
                    .iter()
                    .find(|m| m.id == prof.model)
                    .map_or_else(
                        || {
                            if prof.model.is_empty() {
                                p.name()
                            } else {
                                &prof.model
                            }
                        },
                        |m| m.name.as_str(),
                    );
                let effort = if prof.effort.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", prof.effort)
                };
                format!("{name}{effort}{}", if prof.fast { " · Fast" } else { "" })
            }
        };
        let mut name = caption.clone();
        let font = FontId::proportional(13.5);
        let max = (available - 30.).max(40.);
        while ui
            .painter()
            .layout_no_wrap(name.clone(), font.clone(), FG)
            .size()
            .x
            > max
            && name.chars().count() > 4
        {
            name = chrome::short(&name, name.chars().count() - 1);
        }
        let button = chrome::control(ui, None, &name, FG, true, font).on_hover_text(format!(
            "{} · {caption}\nModel and reasoning",
            self.order.route.name()
        ));
        let mut changed = false;
        let id = button.id.with("filter");
        let mut filter = if button.clicked() {
            Filter::default()
        } else {
            ui.data_mut(|d| d.get_temp::<Filter>(id))
                .unwrap_or_default()
        };
        egui::Popup::menu(&button)
            .id(egui::Id::new("composer models"))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(popover(ui))
            .show(|ui| {
                let w = (ui.ctx().content_rect().width() - 56.).clamp(290., 484.);
                ui.set_width(w);
                ui.horizontal(|ui| {
                    for route in [
                        Route::Single(Provider::Claude),
                        Route::Single(Provider::Codex),
                        Route::Duet,
                    ] {
                        if ui
                            .selectable_value(&mut self.order.route, route, route.name())
                            .changed()
                        {
                            filter = Filter::default();
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Icon::Star
                            .button(ui, 25., filter.starred, "Favorite models")
                            .clicked()
                        {
                            filter.starred = !filter.starred;
                        }
                    });
                });
                let p = match self.order.route {
                    Route::Single(p) => p,
                    Route::Duet => {
                        ui.horizontal(|ui| {
                            ui.label(label("Configure"));
                            for p in BOTH {
                                ui.selectable_value(&mut filter.side, p as usize, p.name());
                            }
                        });
                        BOTH[filter.side]
                    }
                };
                let i = p as usize;
                let info = &self.info[i];
                let profile = &mut self.order.profiles[i];
                let stars = &mut self.stars[i];
                ui.separator();
                ui.add(
                    TextEdit::singleline(&mut filter.query)
                        .desired_width(f32::INFINITY)
                        .hint_text("Search models…"),
                );
                ui.add_space(4.);
                let query = filter.query.to_lowercase();
                let rows = (info.models.len() + 1).clamp(5, 8);
                let height =
                    (ui.ctx().content_rect().height() - 300.).clamp(116., rows as f32 * 31.);
                ui.horizontal_top(|ui| {
                    ui.set_height(height);
                    let left = w * 0.61;
                    ui.allocate_ui_with_layout(
                        vec2(left, height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(left);
                            ScrollArea::vertical()
                                .id_salt(("models", p, filter.starred, &query))
                                .max_height(height)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if query.is_empty()
                                        && !filter.starred
                                        && ui
                                            .selectable_value(
                                                &mut profile.model,
                                                String::new(),
                                                "CLI default",
                                            )
                                            .changed()
                                    {
                                        profile.model_changed();
                                    }
                                    let mut found = false;
                                    for m in &info.models {
                                        let fav = stars.contains(&m.id);
                                        if (filter.starred && !fav)
                                            || (!m.name.to_lowercase().contains(&query)
                                                && !m.id.to_lowercase().contains(&query))
                                        {
                                            continue;
                                        }
                                        found = true;
                                        ui.horizontal(|ui| {
                                            let width = (ui.available_width() - 35.).max(45.);
                                            if ui
                                                .add_sized(
                                                    [width, 26.],
                                                    Button::selectable(
                                                        profile.model == m.id,
                                                        &m.name,
                                                    )
                                                    .truncate(),
                                                )
                                                .on_hover_text(&m.id)
                                                .clicked()
                                                && profile.model != m.id
                                            {
                                                profile.model.clone_from(&m.id);
                                                profile.model_changed();
                                            }
                                            let star = Icon::Star.button(
                                                ui,
                                                23.,
                                                fav,
                                                if fav { "Remove favorite" } else { "Favorite" },
                                            );
                                            if fav {
                                                Icon::Star.draw(
                                                    ui.painter(),
                                                    star.rect.center(),
                                                    14.,
                                                    WARN,
                                                );
                                            }
                                            if star.clicked() {
                                                if fav {
                                                    stars.remove(&m.id);
                                                } else {
                                                    stars.insert(m.id.clone());
                                                }
                                                changed = true;
                                            }
                                        });
                                    }
                                    if !found {
                                        if info.models.is_empty() {
                                            if ui.button("Check providers…").clicked() {
                                                *self.dialog = Dialog::Setup;
                                                ui.close();
                                            }
                                        } else {
                                            ui.label(label(if filter.starred {
                                                "No favorites"
                                            } else {
                                                "No matches"
                                            }));
                                        }
                                    }
                                });
                        },
                    );
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.label(label("Reasoning").family(bold()));
                        ScrollArea::vertical()
                            .id_salt(("effort", p))
                            .max_height(height - 27.)
                            .show(ui, |ui| {
                                let model = info.models.iter().find(|m| m.id == profile.model);
                                ui.selectable_value(&mut profile.effort, String::new(), "Default");
                                if let Some(m) = model {
                                    for e in &m.efforts {
                                        ui.selectable_value(&mut profile.effort, e.clone(), e);
                                    }
                                } else {
                                    ui.label(label("Choose a model to see available levels."));
                                }
                            });
                    });
                });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    speed_button(ui, profile, info, true);
                    if macro_button(ui, profile, true) {
                        *self.edit_macro = Some(p);
                        ui.close();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Done").clicked() {
                            ui.close();
                        }
                    });
                });
            });
        ui.data_mut(|d| d.insert_temp(id, filter));
        changed
    }
}
