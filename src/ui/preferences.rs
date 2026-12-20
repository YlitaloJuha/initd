use super::*;
use crate::store::{Appearance, Scheme, ThemePair};
use egui::{Align2, FontId, Rect, Sense, StrokeKind, vec2};

#[derive(Default)]
pub(super) enum ThemeEditor {
    #[default]
    Closed,
    Create(ThemePair),
    Import(String),
}

// Compact controls leave room for one preview of the actual chat typography
// and Flick, including the active scheme's glow and accent.
fn schemes(ui: &mut Ui, prefs: &mut Appearance) {
    ui.horizontal(|ui| {
        ui.label(title("Color scheme"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (scheme, name) in [
                (Scheme::Dark, "Dark"),
                (Scheme::Light, "Light"),
                (Scheme::System, "System"),
            ] {
                let active = prefs.scheme == scheme;
                let (r, resp) = ui.allocate_exact_size(vec2(90., 30.), Sense::click());
                let p = ui.painter();
                let ink = if active {
                    colors().blue
                } else {
                    colors().muted
                };
                let fill = if active {
                    colors().text_select
                } else if resp.hovered() || resp.has_focus() {
                    colors().hover
                } else {
                    colors().bar
                };
                p.rect_filled(r, 9., fill);
                let pt = r.left_center() + vec2(17., 0.);
                let stroke = Stroke::new(1.35_f32, ink);
                match scheme {
                    Scheme::System => {
                        let screen = Rect::from_center_size(pt - vec2(0., 1.5), vec2(14., 10.));
                        p.rect_stroke(screen, 2., stroke, StrokeKind::Middle);
                        p.line_segment([pt + vec2(-4., 6.), pt + vec2(4., 6.)], stroke);
                    }
                    Scheme::Light => {
                        p.circle_stroke(pt, 3.2, stroke);
                        for i in 0..8 {
                            let dir = egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 8.);
                            p.line_segment([pt + dir * 5.4, pt + dir * 7.], stroke);
                        }
                    }
                    Scheme::Dark => {
                        p.circle_filled(pt, 6.7, ink);
                        p.circle_filled(pt + vec2(3.1, -2.8), 5.7, fill);
                    }
                }
                p.text(
                    r.left_center() + vec2(31., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(13.),
                    colors().fg,
                );
                if art::named(resp, name).clicked() {
                    prefs.scheme = scheme;
                }
            }
        });
    });
}

fn preview(ui: &mut Ui, prefs: &Appearance, pair: &ThemePair) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 112.), Sense::hover());
    let p = ui.painter_at(r);
    let tone = rgb(if colors().light {
        pair.light
    } else {
        pair.dark
    });
    let base = colors().canvas;
    let glow = mix(
        base,
        tone,
        prefs.glow as f32 * if colors().light { 0.0031 } else { 0.0037 },
    );
    p.rect_filled(r, 14., base);
    // Keep the preview smooth at fractional scale factors too.
    let start = r.left() + 16.;
    p.rect_filled(
        Rect::from_min_max(r.min, egui::pos2(start, r.bottom())),
        egui::CornerRadius {
            nw: 14,
            sw: 14,
            ne: 0,
            se: 0,
        },
        glow,
    );
    let mut mesh = egui::Mesh::default();
    for (x, ink) in [
        (start, glow),
        (start + r.width() * 0.32, mix(glow, base, 0.65)),
        (start + r.width() * 0.72, base),
    ] {
        mesh.colored_vertex(egui::pos2(x, r.top()), ink);
        mesh.colored_vertex(egui::pos2(x, r.bottom()), ink);
    }
    for i in [0, 2] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 2, i + 3);
    }
    p.add(mesh);
    let center = r.left_center() + vec2(39., 0.);
    p.rect_filled(
        Rect::from_center_size(center, vec2(46., 46.)),
        12.,
        Color32::from_rgb(15, 20, 32),
    );
    Flick::Tail.draw(&p, center, 32.);
    let label_r = Rect::from_min_size(center + vec2(34., -23.), vec2(134., 25.));
    chrome::line(
        &p,
        label_r,
        &pair.name,
        FontId::new(16., bold()),
        colors().fg,
    );
    p.text(
        center + vec2(34., 11.),
        Align2::LEFT_CENTER,
        if colors().light {
            "Light mode"
        } else {
            "Dark mode"
        },
        FontId::proportional(12.),
        colors().muted,
    );
    let content = Rect::from_min_max(r.min + vec2(210., 10.), r.max - vec2(10., 10.));
    p.rect_filled(content, 12., colors().bar);
    p.rect_stroke(
        content,
        12.,
        Stroke::new(1_f32, colors().edge),
        StrokeKind::Inside,
    );
    let bubble = Rect::from_min_size(content.right_top() + vec2(-141., 10.), vec2(130., 29.));
    p.rect_filled(bubble, 13., colors().bubble);
    p.text(
        bubble.center(),
        Align2::CENTER_CENTER,
        "Ready, Flick?",
        FontId::proportional(13.),
        colors().fg,
    );
    let line = Rect::from_min_size(
        content.min + vec2(14., 41.),
        vec2(content.width() - 28., 24.),
    );
    chrome::line(
        &p,
        line,
        "Ready when you are.",
        FontId::proportional(prefs.chat_size as f32),
        colors().fg,
    );
    chrome::line(
        &p,
        line.translate(vec2(0., 21.)),
        "let status = \"ready\";",
        FontId::monospace(prefs.code_size as f32),
        colors().blue,
    );
    p.rect_stroke(
        r,
        14.,
        Stroke::new(1_f32, colors().edge),
        StrokeKind::Inside,
    );
}

fn theme_button(ui: &mut Ui, width: f32, pair: &ThemePair, selected: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 39.), Sense::click());
    let p = ui.painter();
    let hot = resp.hovered() || resp.has_focus();
    let tone = rgb(if colors().light {
        pair.light
    } else {
        pair.dark
    });
    let edge = if selected {
        colors().blue
    } else if hot {
        colors().muted
    } else {
        colors().edge
    };
    let fill = if selected {
        mix(colors().bar, tone, 0.12)
    } else if hot {
        colors().hover
    } else {
        colors().bar
    };
    p.rect_filled(r, 10., fill);
    p.rect_stroke(
        r,
        10.,
        Stroke::new(if selected { 1.6_f32 } else { 1. }, edge),
        StrokeKind::Inside,
    );
    // Pixel terminal prompt, echoed from the app icon.
    let center = r.left_center() + vec2(20., 0.);
    p.rect_filled(
        Rect::from_center_size(center, vec2(24., 24.)),
        6.,
        mix(tone, Color32::BLACK, 0.18),
    );
    for (x, y) in [
        (0, 0),
        (1, 1),
        (2, 2),
        (1, 3),
        (0, 4),
        (3, 4),
        (4, 4),
        (5, 4),
    ] {
        let pos = center + vec2(x as f32 * 2. - 6., y as f32 * 2. - 5.);
        p.rect_filled(Rect::from_min_size(pos, vec2(2., 2.)), 0., Color32::WHITE);
    }
    let label = Rect::from_min_max(
        r.min + vec2(40., 0.),
        r.max - vec2(if selected { 24. } else { 8. }, 0.),
    );
    chrome::line(p, label, &pair.name, FontId::proportional(13.), colors().fg);
    if selected {
        Icon::Check.draw(p, r.right_center() - vec2(14., 0.), 14., colors().blue);
    }
    art::named(resp, &pair.name).clicked()
}

fn check_name(pair: &ThemePair, custom: &[ThemePair]) -> Result<()> {
    let name = pair.name.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 32 && !pair.name.chars().any(char::is_control),
        "Use a name of 1–32 characters."
    );
    ensure!(
        !PRESETS.iter().any(|t| t.0.eq_ignore_ascii_case(name))
            && !custom.iter().any(|t| t.name.eq_ignore_ascii_case(name)),
        "Choose a different name."
    );
    ensure!(
        custom.len() < 32,
        "Remove a custom theme before adding another."
    );
    Ok(())
}

impl ThemeEditor {
    fn show(&mut self, ui: &mut Ui, custom: &mut Vec<ThemePair>, prefs: &mut Appearance) -> bool {
        let mut changed = false;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let pair = match self {
                Self::Closed => return,
                Self::Create(pair) => {
                    ui.horizontal(|ui| {
                        ui.label("Name");
                        ui.add(
                            TextEdit::singleline(&mut pair.name)
                                .char_limit(32)
                                .hint_text("Theme name"),
                        );
                    });
                    ui.horizontal(|ui| {
                        for (name, c) in [
                            ("Light glow", &mut pair.light),
                            ("Dark glow", &mut pair.dark),
                            ("Accent", &mut pair.accent),
                        ] {
                            ui.color_edit_button_srgb(c);
                            ui.label(name);
                            ui.add_space(6.);
                        }
                    });
                    Ok(pair.clone())
                }
                Self::Import(data) => {
                    ui.add(
                        TextEdit::multiline(data)
                            .desired_rows(2)
                            .char_limit(1024)
                            .desired_width(f32::INFINITY)
                            .hint_text("Paste theme JSON copied from initd"),
                    );
                    serde_json::from_str::<ThemePair>(data).context("Paste a valid initd theme.")
                }
            };
            let pair = pair.and_then(|mut t| {
                check_name(&t, custom)?;
                t.name = t.name.trim().to_owned();
                Ok(t)
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(pair.is_ok(), primary("Save theme"))
                    .clicked()
                    && let Ok(pair) = &pair
                {
                    prefs.theme = PRESETS.len() + custom.len();
                    custom.push(pair.clone());
                    *self = Self::Closed;
                    changed = true;
                }
                if ui.button("Cancel").clicked() {
                    *self = Self::Closed;
                }
                if let Err(e) = pair {
                    ui.label(label(e.to_string()));
                }
            });
        });
        changed
    }
}

// Keep egui's slider behavior (keyboard steps, editable values and accessibility)
// while using the compact control column from the rest of Appearance.
pub(super) fn setting_slider(ui: &mut Ui, name: &str, slider: egui::Slider<'_>) -> egui::Response {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let width = (ui.available_width() - 80.).clamp(72., 148.);
            let style = ui.style_mut();
            style.spacing.slider_width = width;
            style.spacing.slider_rail_height = 6.;
            style.spacing.item_spacing.x = 12.;
            style.spacing.interact_size = vec2(66., 21.);
            style.spacing.button_padding = vec2(6., 3.);
            style
                .text_styles
                .insert(egui::TextStyle::Monospace, FontId::monospace(12.));
            let c = colors();
            let visuals = &mut style.visuals;
            visuals.override_text_color = Some(c.fg);
            visuals.selection.bg_fill = c.accent;
            let widgets = &mut visuals.widgets;
            widgets.inactive.bg_fill = mix(c.bar, c.muted, 0.22);
            widgets.hovered.bg_fill = c.bar;
            widgets.active.bg_fill = c.bar;
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.fg_stroke = Stroke::new(2_f32, c.accent);
                state.corner_radius = 5.into();
            }
            widgets.inactive.expansion = -1.;
            widgets.hovered.expansion = 0.;
            widgets.active.expansion = -1.5;
            ui.add(
                slider
                    .text(name)
                    .handle_shape(egui::style::HandleShape::Circle)
                    .trailing_fill(true),
            )
        })
        .inner
    })
    .inner
}

pub(super) fn setting_switch(ui: &mut Ui, value: &mut bool, name: &str) -> egui::Response {
    let c = colors();
    let width = ui.available_width();
    let text = ui.painter().layout(
        name.to_owned(),
        FontId::proportional(14.),
        c.fg,
        (width - 44.).max(1.),
    );
    let (row, mut response) =
        ui.allocate_exact_size(vec2(width, text.size().y.max(24.)), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, response.enabled(), *value, name)
    });
    if ui.is_rect_visible(row) {
        let paint = ui.painter();
        paint.galley(
            row.left_center() - vec2(0., text.size().y * 0.5),
            text,
            c.fg,
        );
        let t = if ui.style().animation_time == 0. {
            f32::from(*value)
        } else {
            ui.ctx().animate_bool_with_time(response.id, *value, 0.15)
        };
        let rail = Rect::from_center_size(row.right_center() - vec2(15., 0.), vec2(30., 18.));
        let color = mix(c.border, c.accent, t);
        paint.rect_filled(
            rail,
            9.,
            if response.hovered() {
                mix(color, c.fg, 0.08)
            } else {
                color
            },
        );
        if response.has_focus() {
            paint.rect_stroke(
                rail.expand(2.),
                11.,
                Stroke::new(1_f32, c.accent),
                StrokeKind::Outside,
            );
        }
        let thumb = rail.left_center() + vec2(9. + t * 12., 0.);
        paint.circle_filled(thumb + vec2(0., 1.), 7., Color32::from_black_alpha(25));
        paint.circle_filled(
            thumb,
            7.,
            if c.light {
                Color32::WHITE
            } else {
                mix(c.muted, c.canvas, t)
            },
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl App {
    pub(super) fn theme_choices(&mut self, ui: &mut Ui) -> bool {
        let prefs = &mut self.desk.appearance;
        let custom = &mut self.desk.themes;
        let mut changed = false;
        schemes(ui, prefs);
        let selected = theme_at(prefs.theme, custom);
        if let ThemeEditor::Create(draft) = &self.theme_editor {
            preview(ui, prefs, draft);
        } else {
            preview(ui, prefs, &selected);
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.label(title("Themes"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Import")
                    .on_hover_text("Import an initd theme from JSON")
                    .clicked()
                {
                    self.theme_editor = ThemeEditor::Import(String::new());
                }
                if ui
                    .button("Copy theme")
                    .on_hover_text("Copy the current theme as JSON")
                    .clicked()
                {
                    ui.ctx()
                        .copy_text(serde_json::to_string(&selected).unwrap());
                }
                if ui.button("Create theme").clicked() {
                    let mut pair = theme_at(prefs.theme, custom);
                    pair.name.clear();
                    self.theme_editor = ThemeEditor::Create(pair);
                }
            });
        });
        if !matches!(self.theme_editor, ThemeEditor::Closed) {
            changed |= self.theme_editor.show(ui, custom, prefs);
        }
        let total = PRESETS.len() + custom.len();
        for row in (0..total).step_by(4) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.;
                let w = (ui.available_width() - 21.) * 0.25;
                for i in row..(row + 4).min(total) {
                    if theme_button(ui, w, &theme_at(i, custom), prefs.theme == i) {
                        prefs.theme = i;
                    }
                }
            });
        }
        if prefs.theme >= PRESETS.len()
            && prefs.theme < total
            && ui.button("Remove selected custom theme").clicked()
        {
            custom.remove(prefs.theme - PRESETS.len());
            prefs.theme = 0;
            changed = true;
        }
        ui.add_space(4.);
        setting_slider(
            ui,
            "Frame glow",
            egui::Slider::new(&mut prefs.glow, 0..=140).suffix("%"),
        );
        setting_switch(ui, &mut prefs.reduce_motion, "Reduce motion");
        ui.separator();
        ui.label(title("Typography and layout"));
        changed
    }

    pub(super) fn provider_defaults(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut changed = false;
        ui.label(title("FreeHand"));
        ui.label(label("Applies to this provider and model in existing and new chats. Queued and scheduled prompts keep their original settings."));
        ui.hyperlink_to(
            "Microsoft FreeHand on GitHub",
            "https://github.com/microsoft/FreeHand",
        );
        for p in BOTH {
            let i = p as usize;
            let model = &self.desk.sessions[self.desk.active].order.profiles[i].model;
            let name = if model.is_empty() {
                "CLI default"
            } else {
                model.as_str()
            };
            let models = &mut self.desk.freehand_models[i];
            let mut active = models.contains(model);
            if setting_switch(ui, &mut active, &format!("{} · {name}", p.name())).changed() {
                if active {
                    models.insert(model.clone());
                } else {
                    models.remove(model);
                }
                changed = true;
            }
        }
        ui.separator();
        ui.label(title("New chats"));
        ui.horizontal_wrapped(|ui| {
            ui.label("Start with");
            for (route, name) in [
                (None, "Last used"),
                (Some(Route::Single(Provider::Claude)), "Claude"),
                (Some(Route::Single(Provider::Codex)), "Codex"),
            ] {
                changed |= ui
                    .selectable_value(&mut self.desk.default_route, route, name)
                    .changed();
            }
        });
        ui.label(label(
            "Model and permission defaults affect new chats only. Full access always requires confirmation.",
        ));
        for p in BOTH {
            let i = p as usize;
            let saved = &mut self.desk.defaults[i];
            let models = &self.setup.info[i].models;
            let before = saved.clone();
            egui::CollapsingHeader::new(format!("{} defaults", p.name())).show(ui, |ui| {
                let mut fixed = saved.is_some();
                if ui.checkbox(&mut fixed, "Use custom defaults").changed() {
                    *saved = fixed.then(|| model::Profile::new(p));
                }
                let Some(profile) = saved else {
                    ui.label(label(
                        "Reuse the previous model and reasoning level. Ask first for permissions.",
                    ));
                    return;
                };
                let name = models.iter().find(|m| m.id == profile.model).map_or_else(
                    || {
                        if profile.model.is_empty() {
                            "CLI default"
                        } else {
                            &profile.model
                        }
                    },
                    |m| m.name.as_str(),
                );
                let old = profile.model.clone();
                ComboBox::from_id_salt(("new model", p))
                    .selected_text(name)
                    .width(265.)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut profile.model, String::new(), "CLI default");
                        for m in models {
                            ui.selectable_value(&mut profile.model, m.id.clone(), &m.name);
                        }
                    });
                if old != profile.model {
                    profile.model_changed();
                }
                let model = models.iter().find(|m| m.id == profile.model);
                if let Some(model) = model {
                    if !model.efforts.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Reasoning");
                            ui.selectable_value(&mut profile.effort, String::new(), "Default");
                            for effort in &model.efforts {
                                let name = crate::model::effort_name(effort);
                                ui.selectable_value(&mut profile.effort, effort.clone(), name);
                            }
                        });
                    }
                } else if !profile.model.is_empty() {
                    ui.colored_label(
                        colors().warn,
                        "Model unavailable. Check your installation or choose CLI default.",
                    );
                }
                ui.label(label(
                    "FreeHand changes apply across chats for the selected model.",
                ));
                ui.horizontal_wrapped(|ui| {
                    changed |=
                        chat::model_modes(ui, profile, models, &mut self.desk.freehand_models[i]);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Permissions");
                    for &(mode, label) in p.modes() {
                        if matches!(mode, "danger-full-access" | "bypassPermissions")
                            || (mode == "auto" && !model.is_some_and(|m| m.auto))
                        {
                            continue;
                        }
                        ui.selectable_value(&mut profile.mode, mode.to_string(), label);
                    }
                });
            });
            changed |= *saved != before;
        }
        if changed {
            self.changed(ctx);
        }
    }
}
