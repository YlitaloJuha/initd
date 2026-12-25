use super::*;
use crate::store::{Appearance, Scheme, ThemePair};
use egui::{FontId, Rect, Sense, StrokeKind, vec2};

fn schemes(ui: &mut Ui, prefs: &mut Appearance) {
    let c = colors();
    let (id, track) = ui.allocate_space(vec2(ui.available_width().min(258.), 26.));
    ui.painter().rect_filled(track, 7., c.surface);
    let width = (track.width() - 4.) / 3.;
    let options = [
        (Scheme::System, Icon::Monitor, "System"),
        (Scheme::Light, Icon::Sun, "Light"),
        (Scheme::Dark, Icon::Moon, "Dark"),
    ];
    for (i, (scheme, icon, name)) in options.into_iter().enumerate() {
        let r = Rect::from_min_size(
            track.min + vec2(2. + width * i as f32, 2.),
            vec2(width, 22.),
        );
        let resp = ui.interact(r, id.with(i), Sense::click());
        let active = prefs.scheme == scheme;
        choice_background(ui, r, &resp, active, Color32::TRANSPARENT);
        let ink = if active || resp.hovered() || resp.has_focus() {
            c.fg
        } else {
            c.muted
        };
        let p = ui.painter();
        let text = p.layout_no_wrap(name.to_owned(), FontId::proportional(13.), ink);
        let start = r.center() - vec2((22. + text.size().x) * 0.5, 0.);
        icon.draw(p, start + vec2(8., 0.), 15., ink);
        p.galley(start + vec2(22., -text.size().y * 0.5), text, ink);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, resp.enabled(), active, name)
        });
        if resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            prefs.scheme = scheme;
        }
    }
}

fn theme_button(ui: &mut Ui, width: f32, pair: &ThemePair, selected: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 35.), Sense::click());
    let p = ui.painter();
    let c = colors();
    let tone = rgb(if c.light { pair.light } else { pair.dark });
    choice_background(ui, r, &resp, selected, c.surface);
    // Pixel terminal prompt, echoed from the app icon.
    let center = r.left_center() + vec2(20., 0.);
    p.rect_filled(
        Rect::from_center_size(center, vec2(22., 22.)),
        5.,
        mix(tone, Color32::BLACK, 0.22),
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
        Icon::Check.draw(p, r.right_center() - vec2(14., 0.), 15., c.fg);
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            resp.enabled(),
            selected,
            &pair.name,
        )
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&pair.name)
        .clicked()
}

// Keep each label at the leading edge and give all five rails the same
// width. Use separate native controls so both remain keyboard accessible.
pub(super) fn setting_slider<T: egui::emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    step: f64,
    suffix: &str,
) -> egui::Response {
    ui.horizontal(|ui| {
        let label = ui.label(rows::name(name));
        let width = (ui.max_rect().width() - 208.).clamp(72., 148.);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let style = ui.style_mut();
            style.spacing.slider_width = width;
            style.spacing.slider_rail_height = 4.;
            style.spacing.item_spacing.x = 12.;
            style.spacing.interact_size = vec2(66., 21.);
            style.spacing.button_padding = vec2(6., 3.);
            style
                .text_styles
                .insert(egui::TextStyle::Monospace, FontId::monospace(12.));
            let c = colors();
            let visuals = &mut style.visuals;
            visuals.override_text_color = Some(c.fg);
            visuals.selection.bg_fill = c.control;
            let widgets = &mut visuals.widgets;
            widgets.inactive.bg_fill = mix(c.bar, c.muted, 0.30);
            widgets.hovered.bg_fill = c.bar;
            widgets.active.bg_fill = c.bar;
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.fg_stroke = Stroke::new(1.5_f32, c.control);
                state.corner_radius = 5.into();
            }
            widgets.inactive.expansion = -2.;
            widgets.hovered.expansion = -1.;
            widgets.active.expansion = -1.5;
            let rail = ui
                .add(
                    egui::Slider::new(value, range.clone())
                        .step_by(step)
                        .show_value(false)
                        .handle_shape(egui::style::HandleShape::Circle)
                        .trailing_fill(true),
                )
                .labelled_by(label.id);
            let start = range.start().to_f64();
            let end = range.end().to_f64();
            let mut number = value.to_f64();
            let field = ui
                .add(
                    egui::DragValue::new(&mut number)
                        .range(start..=end)
                        .speed(step)
                        .max_decimals(0)
                        .suffix(suffix),
                )
                .labelled_by(label.id);
            if field.changed() {
                let snapped = start + ((number - start) / step).round() * step;
                *value = T::from_f64(snapped.clamp(start, end));
            }
            rail | field
        })
        .inner
    })
    .inner
}

/// A name with a list of choices, as wide as the longest of them.
pub(super) fn setting_list<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    choices: &[(T, impl AsRef<str>)],
) -> egui::Response {
    let current = choices.iter().find(|(c, _)| c == value);
    let current = current.map_or("", |(_, text)| text.as_ref()).to_owned();
    let font = FontId::proportional(14.);
    let widths = choices.iter().map(|(_, text)| {
        let text = text.as_ref().to_owned();
        let galley = ui
            .painter()
            .layout_no_wrap(text, font.clone(), Color32::WHITE);
        galley.size().x
    });
    let width = widths.fold(0., f32::max) + 56.;
    ui.horizontal(|ui| {
        let label = ui.label(rows::name(name));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ComboBox::from_id_salt(name)
                .width(width)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (choice, text) in choices {
                        if chrome::menu_choice(ui, text.as_ref(), value == choice).clicked() {
                            *value = *choice;
                            ui.close();
                        }
                    }
                })
                .response
                .labelled_by(label.id)
        })
        .inner
    })
    .inner
}

/// A switch without a caption of its own, for rows that already have a name.
pub(super) fn switch(ui: &mut Ui, on: bool, enabled: bool, name: &str) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, response) = ui.allocate_exact_size(vec2(30., 24.), sense);
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, on, name));
    if ui.is_rect_visible(r) {
        let rail = Rect::from_center_size(r.center(), vec2(30., 18.));
        draw_switch(ui, rail, &response, on, enabled);
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub(super) fn draw_switch(ui: &Ui, rail: Rect, response: &egui::Response, on: bool, enabled: bool) {
    let c = colors();
    let paint = ui.painter();
    let t = if ui.style().animation_time == 0. {
        f32::from(on)
    } else {
        ui.ctx().animate_bool_with_time(response.id, on, 0.15)
    };
    let faded = |ink| if enabled { ink } else { mix(ink, c.bar, 0.55) };
    let color = faded(mix(mix(c.border, c.muted, 0.2), c.control, t));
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
            Stroke::new(1_f32, c.control),
            StrokeKind::Outside,
        );
    }
    let thumb = rail.left_center() + vec2(9. + t * 12., 0.);
    paint.circle_filled(thumb + vec2(0., 1.), 7., Color32::from_black_alpha(25));
    paint.circle_filled(
        thumb,
        7.,
        faded(mix(if c.light { c.bar } else { c.fg }, c.on_accent, t)),
    );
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
        let rail = Rect::from_center_size(row.right_center() - vec2(15., 0.), vec2(30., 18.));
        draw_switch(ui, rail, &response, *value, true);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn themes(ui: &mut Ui, prefs: &mut Appearance, custom: &mut Vec<ThemePair>) -> bool {
    let total = PRESETS.len() + custom.len();
    let columns = ((ui.available_width() + 7.) / 155.).floor().clamp(2., 5.) as usize;
    let ids = (0..PRESETS.len())
        .chain([JETBRAINS_GREY])
        .chain(PRESETS.len()..total)
        .collect::<Vec<_>>();
    ui.spacing_mut().item_spacing = vec2(7., 6.);
    for row in ids.chunks(columns) {
        ui.horizontal(|ui| {
            let w = (ui.available_width() + 7.) / columns as f32 - 7.;
            for &i in row {
                if theme_button(ui, w, &theme_at(i, custom), prefs.theme == i) {
                    prefs.theme = i;
                }
            }
        });
    }
    let own = prefs.theme >= PRESETS.len() && prefs.theme < total;
    let remove = own && ui.button("Remove selected custom theme").clicked();
    if remove {
        custom.remove(prefs.theme - PRESETS.len());
        prefs.theme = 0;
    }
    remove
}

/// Between two boxes.
pub(super) const GAP: f32 = 14.;

impl App {
    pub(super) fn appearance(&mut self, ui: &mut Ui, ctx: &Context) {
        let before = self.desk.appearance;
        let prefs = &mut self.desk.appearance;
        let custom = &mut self.desk.themes;
        let mut changed = false;
        ui.spacing_mut().item_spacing.y = 0.;
        rows::boxed(ui, |ui| {
            rows::line("Mode").show(ui, |ui| schemes(ui, prefs));
            let margin = egui::Margin {
                left: rows::PAD as i8,
                right: rows::PAD as i8,
                top: 8,
                bottom: 10,
            };
            let area = Frame::new().inner_margin(margin).show(ui, |ui| {
                ui.set_width(ui.available_width());
                changed = themes(ui, prefs, custom);
            });
            rows::divide(ui, area.response.rect, false);
            rows::plain(ui, |ui| {
                setting_slider(ui, "Frame glow", &mut prefs.glow, 0..=140, 1., "%");
            });
            rows::line("Reduce motion").switch(ui, &mut prefs.reduce_motion);
        });
        ui.add_space(GAP);
        rows::boxed(ui, |ui| {
            // Fixed steps: a slider would rescale under the pointer.
            let scales = SCALES.map(|scale| (scale, format!("{scale}%")));
            let keys = format!(
                "{} larger · {} smaller · {} resets",
                shortcut("+"),
                shortcut("−"),
                shortcut("0")
            );
            rows::plain(ui, |ui| {
                setting_list(ui, "Interface scale", &mut prefs.scale, &scales).on_hover_text(keys);
            });
            rows::plain(ui, |ui| {
                setting_slider(ui, "Chat text", &mut prefs.chat_size, 11..=24, 1., " px");
            });
            rows::plain(ui, |ui| {
                setting_slider(ui, "Code", &mut prefs.code_size, 10..=22, 1., " px")
                    .on_hover_text("In chat and in the editor");
            });
            rows::plain(ui, |ui| {
                setting_slider(ui, "Chat width", &mut prefs.width, 640..=1160, 20., " px");
            });
            rows::plain(ui, |ui| {
                let range = super::SCROLL_SPEEDS;
                setting_slider(ui, "Scroll speed", &mut prefs.scroll, range, 25., "%")
                    .on_hover_text("Mouse wheel and trackpad, everywhere in initd");
            });
        });
        ui.add_space(GAP);
        if ui.button("Restore defaults").clicked() {
            // The other pages keep their choices.
            let new = Appearance::default();
            prefs.scheme = new.scheme;
            prefs.theme = new.theme;
            prefs.glow = new.glow;
            prefs.reduce_motion = new.reduce_motion;
            prefs.scale = new.scale;
            prefs.chat_size = new.chat_size;
            prefs.code_size = new.code_size;
            prefs.width = new.width;
            prefs.scroll = new.scroll;
        }
        if changed || before != *prefs {
            self.changed(ctx);
        }
    }

    pub(super) fn chat_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        let before = self.desk.appearance;
        let prefs = &mut self.desk.appearance;
        ui.spacing_mut().item_spacing.y = 0.;
        rows::boxed(ui, |ui| {
            rows::line("Thumbnails").switch(ui, &mut prefs.thumbnails);
            rows::line("Agent list").switch(ui, &mut prefs.agents);
        });
        ui.add_space(GAP);
        rows::boxed(ui, |ui| {
            rows::line("Suggest next reply")
                .about("Uses tokens")
                .switch(ui, &mut prefs.reply_suggestions)
                .on_hover_text("After a reply, ask the provider for a short draft. Both providers may use an extra request. Press Tab to edit it before sending.");
            rows::line("Save tool output")
                .switch(ui, &mut prefs.keep_details)
                .on_hover_text("With reasoning summaries, for new replies only. Tool output can contain sensitive data. Saved locally without encryption.");
            if cfg!(any(windows, target_os = "macos")) {
                rows::line("Stay awake while agents work")
                    .switch(ui, &mut prefs.keep_awake)
                    .on_hover_text("The screen can still turn off. Closing the lid still puts the computer to sleep.");
            }
        });
        if before != *prefs {
            self.changed(ctx);
        }
    }

    pub(super) fn notification_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        let before = self.desk.appearance;
        let prefs = &mut self.desk.appearance;
        ui.spacing_mut().item_spacing.y = 0.;
        let system = cfg!(any(windows, target_os = "macos"));
        if system {
            notices::settings(ui, prefs, &mut self.notices);
            ui.add_space(GAP);
        }
        rows::boxed(ui, |ui| {
            if system {
                rows::line("Show chat names")
                    .about("Also on the lock screen")
                    .switch(ui, &mut prefs.notify_names);
                rows::line("Sound").switch(ui, &mut prefs.notify_sound);
            }
            rows::line(if cfg!(target_os = "macos") {
                "Bounce Dock icon"
            } else {
                "Flash taskbar button"
            })
            .switch(ui, &mut prefs.alerts)
            .on_hover_text("When a chat finishes or needs you while you work in another app");
        });
        if before != *prefs {
            self.changed(ctx);
        }
    }
}
