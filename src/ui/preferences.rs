use super::*;
use crate::store::{Appearance, Scheme, ThemePair};
use egui::{Align2, FontId, Rect, Sense, StrokeKind, vec2};

// Compact controls leave room for one preview of the actual chat typography
// and Flick, including the active scheme's glow and accent.
fn schemes(ui: &mut Ui, prefs: &mut Appearance) {
    let c = colors();
    let compact = ui.available_width() < 430.;
    if compact {
        ui.label(title("Color scheme"));
    }
    ui.horizontal(|ui| {
        if !compact {
            ui.label(title("Color scheme"));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (id, track) = ui.allocate_space(vec2(ui.available_width().min(274.), 30.));
            ui.painter().rect_filled(track, 8., c.surface);
            let width = (track.width() - 4.) / 3.;
            let options = [
                (Scheme::System, Icon::Monitor, "System"),
                (Scheme::Light, Icon::Sun, "Light"),
                (Scheme::Dark, Icon::Moon, "Dark"),
            ];
            for (i, (scheme, icon, name)) in options.into_iter().enumerate() {
                let r = Rect::from_min_size(
                    track.min + vec2(2. + width * i as f32, 2.),
                    vec2(width, 26.),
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
                    egui::WidgetInfo::selected(
                        egui::WidgetType::RadioButton,
                        resp.enabled(),
                        active,
                        name,
                    )
                });
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    prefs.scheme = scheme;
                }
            }
        });
    });
}

fn preview(ui: &mut Ui, prefs: &Appearance, pair: &ThemePair) {
    let short = ui.ctx().content_rect().height() < 770. && ui.available_width() >= 560.;
    let height = if short { 64. } else { 112. };
    let inset = if short { 6. } else { 10. };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(r);
    let tone = rgb(if colors().light {
        pair.light
    } else {
        pair.dark
    });
    let base = mix(colors().canvas, colors().edge, 0.29);
    let glow = mix(
        base,
        tone,
        prefs.glow as f32 * if colors().light { 0.0026 } else { 0.0032 },
    );
    p.rect_filled(r, 8., base);
    // Keep the preview smooth at fractional scale factors too.
    let start = r.left() + 16.;
    p.rect_filled(
        Rect::from_min_max(r.min, egui::pos2(start, r.bottom())),
        egui::CornerRadius {
            nw: 8,
            sw: 8,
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
        7.,
        colors().bar,
    );
    Flick::Tail.draw(&p, center, 32.);
    let compact = r.width() < 470.;
    if !compact {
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
    }
    let content = Rect::from_min_max(
        r.min + vec2(if compact { 78. } else { 210. }, inset),
        r.max - vec2(10., inset),
    );
    p.rect_filled(content, 6., colors().bar);
    p.rect_stroke(
        content,
        6.,
        Stroke::new(1_f32, colors().edge),
        StrokeKind::Inside,
    );
    let bubble = Rect::from_center_size(
        content.right_center() - vec2(76., if short { 0. } else { 21.5 }),
        vec2(130., 29.),
    );
    p.rect_filled(bubble, 6., colors().bubble);
    p.text(
        bubble.center(),
        Align2::CENTER_CENTER,
        "Ready, Flick?",
        FontId::proportional(13.),
        colors().fg,
    );
    let line = Rect::from_min_size(
        content.min + vec2(14., if short { 3.5 } else { 41. }),
        vec2(content.width() - if short { 162. } else { 28. }, 24.),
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
        colors().muted,
    );
    p.rect_stroke(r, 8., Stroke::new(1_f32, colors().edge), StrokeKind::Inside);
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
        let label = ui.label(name);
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
        let label = ui.label(name);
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

fn draw_switch(ui: &Ui, rail: Rect, response: &egui::Response, on: bool, enabled: bool) {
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

impl App {
    pub(super) fn theme_choices(&mut self, ui: &mut Ui) -> bool {
        let prefs = &mut self.desk.appearance;
        let custom = &mut self.desk.themes;
        let mut changed = false;
        schemes(ui, prefs);
        let selected = theme_at(prefs.theme, custom);
        preview(ui, prefs, &selected);
        ui.add_space(6.);
        ui.label(title("Themes"));
        let total = PRESETS.len() + custom.len();
        let columns = ((ui.available_width() + 7.) / 155.).floor().clamp(2., 5.) as usize;
        let ids = (0..PRESETS.len())
            .chain([JETBRAINS_GREY])
            .chain(PRESETS.len()..total)
            .collect::<Vec<_>>();
        for row in ids.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.;
                let w = (ui.available_width() + 7.) / columns as f32 - 7.;
                for &i in row {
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
        setting_slider(ui, "Frame glow", &mut prefs.glow, 0..=140, 1., "%");
        setting_switch(ui, &mut prefs.reduce_motion, "Reduce motion");
        ui.separator();
        ui.label(title("Typography and layout"));
        changed
    }
}
