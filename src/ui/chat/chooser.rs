use super::*;
use std::collections::BTreeSet;

fn popover(ui: &Ui) -> Frame {
    Frame::popup(ui.style())
        .corner_radius(13)
        .inner_margin(10)
        .stroke(Stroke::new(1_f32, colors().border))
        .fill(colors().bar)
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
    let ink = if profile.unrestricted() {
        colors().warn
    } else {
        colors().muted
    };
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
            icon.draw(ui.painter(), r.rect.center(), 16., colors().warn);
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
                .fill(colors().select)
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
                                        colors().text_select
                                    } else {
                                        colors().border
                                    },
                                );
                            }
                            mode(mode_id).0.draw(
                                ui.painter(),
                                r.center(),
                                17.,
                                if i == current || resp.hovered() {
                                    colors().fg
                                } else {
                                    colors().muted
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
                        colors().warn
                    } else {
                        colors().fg
                    }),
            );
            ui.allocate_ui(vec2(296., 35.), |ui| {
                ui.add(
                    egui::Label::new(RichText::new(mode(id).1).size(13.).color(colors().muted))
                        .wrap(),
                );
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

/// A selectable row with a provider mark. Without a width it fits its text, as a tab.
fn choice(
    ui: &mut Ui,
    (icon, ink): (Icon, Color32),
    text: &str,
    selected: bool,
    width: Option<f32>,
) -> Response {
    let font = FontId::proportional(13.5);
    let width = width.unwrap_or_else(|| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), colors().fg)
            .size()
            .x
            + 36.
    });
    let (r, resp) = ui.allocate_exact_size(vec2(width, 26.), egui::Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    if selected || hot {
        let fill = if selected {
            ui.visuals().selection.bg_fill
        } else {
            colors().select
        };
        ui.painter().rect_filled(r, 5., fill);
    }
    icon.draw(ui.painter(), r.left_center() + vec2(14., 0.), 14., ink);
    chrome::line(
        ui.painter(),
        egui::Rect::from_min_max(r.min + vec2(28., 0.), r.max - vec2(6., 0.)),
        text,
        font,
        colors().fg,
    );
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, text)
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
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
                    format!(" · {}", model::effort_name(&prof.effort))
                };
                format!("{name}{effort}{}", if prof.fast { " · Fast" } else { "" })
            }
        };
        let mut name = caption.clone();
        let font = FontId::proportional(13.5);
        let mark = Icon::route(self.order.route);
        let max = (available - 49.).max(40.);
        while ui
            .painter()
            .layout_no_wrap(name.clone(), font.clone(), colors().fg)
            .size()
            .x
            > max
            && name.chars().count() > 4
        {
            name = chrome::short(&name, name.chars().count() - 1);
        }
        let button =
            chrome::tinted(ui, Some(mark), &name, colors().fg, true, font).on_hover_text(format!(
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
                        let on = self.order.route == route;
                        if choice(ui, Icon::route(route), route.name(), on, None).clicked() && !on {
                            self.order.route = route;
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
                                let on = filter.side == p as usize;
                                let mark = Icon::route(Route::Single(p));
                                if choice(ui, mark, p.name(), on, None).clicked() {
                                    filter.side = p as usize;
                                }
                            }
                        });
                        BOTH[filter.side]
                    }
                };
                let i = p as usize;
                let info = &self.info[i];
                let profile = &mut self.order.profiles[i];
                let stars = &mut self.stars[i];
                let mark = Icon::route(Route::Single(p));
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
                                    let row = (ui.available_width() - 35.).max(45.);
                                    if query.is_empty()
                                        && !filter.starred
                                        && choice(
                                            ui,
                                            mark,
                                            "CLI default",
                                            profile.model.is_empty(),
                                            Some(row),
                                        )
                                        .clicked()
                                        && !profile.model.is_empty()
                                    {
                                        profile.model.clear();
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
                                            let on = profile.model == m.id;
                                            if choice(ui, mark, &m.name, on, Some(row))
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
                                                    colors().warn,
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
                                let default =
                                    model.and_then(|m| m.default_effort.as_deref()).map_or_else(
                                        || "Default".to_owned(),
                                        |e| format!("Default · {}", model::effort_name(e)),
                                    );
                                ui.selectable_value(&mut profile.effort, String::new(), default);
                                if let Some(m) = model {
                                    for e in &m.efforts {
                                        let name = model::effort_name(e);
                                        ui.selectable_value(&mut profile.effort, e.clone(), name)
                                            .on_hover_text(format!("/effort {e}"));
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
