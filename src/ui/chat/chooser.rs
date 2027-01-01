use super::*;
use egui::{Align, Align2, Layout, Rect, Sense, UiBuilder};
use std::collections::BTreeSet;

fn selectable(resp: Response, selected: bool, label: &str) -> Response {
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            resp.enabled(),
            selected,
            label,
        )
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn mode(id: &str) -> (Icon, &'static str) {
    match id {
        "read-only" => (Icon::Lock, "Read project files without writing changes."),
        "plan" => (
            Icon::FileText,
            "Explore the project and plan changes before editing.",
        ),
        "manual" | "untrusted" => (Icon::Lock, "Ask before actions that need your approval."),
        "acceptEdits" => (
            Icon::Pencil,
            "Accept file edits. Other tools may still ask.",
        ),
        "on-request" => (Icon::Pencil, "Edit the workspace and ask for extra access."),
        "never" => (
            Icon::ShieldX,
            "Work inside the workspace. Deny requests for more access.",
        ),
        "dontAsk" => (Icon::ShieldX, "Deny tools that would require a prompt."),
        "auto" => (
            Icon::ShieldCheck,
            "Let Claude review tool requests automatically.",
        ),
        "danger-full-access" | "bypassPermissions" => (
            Icon::ShieldOff,
            "Run commands and edits and read your shared browser tab without asking.",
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
        // Size the trigger to the committed mode. Hover previews stay inside the popup.
        let caption = if id == "never" {
            "Workspace · deny"
        } else {
            name
        };
        let response = chrome::tinted(
            ui,
            Some((icon, ink)),
            caption,
            ink,
            true,
            FontId::proportional(12.5),
        );
        let hint = format!("Permissions · {name}");
        art::field_name(&response, &hint);
        response.tip(hint)
    } else {
        let r = icon.button(ui, 28., false, &format!("Permissions · {name}"));
        if profile.unrestricted() {
            icon.draw(ui.painter(), r.rect.center(), 16., colors().warn);
        }
        r
    };
    egui::Popup::from_toggle_button_response(&button)
        .id(egui::Id::new("composer permissions"))
        .align(egui::emath::RectAlign::TOP_END)
        .align_alternatives(&[])
        .gap(6.)
        .frame(chrome::compact_frame(ui.ctx()).inner_margin(egui::Margin::symmetric(12, 10)))
        .show(|ui| {
            let c = colors();
            let width = (ui.ctx().content_rect().width() - 42.).clamp(190., 272.);
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.;
            // Reserve exact rows so previewing another segment never moves the popup.
            let line = |ui: &mut Ui, height, text: &str, size, ink| {
                let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                chrome::line(ui.painter(), r, text, FontId::proportional(size), ink);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
            };
            line(ui, 16., "Permissions", 12., c.muted);
            ui.add_space(6.);
            let mut show = current;
            let mut chosen = None;
            let (_, strip) = ui.allocate_space(vec2(width, 28.));
            ui.painter().rect_filled(strip, 8., c.bubble);
            let strip = strip.shrink(2.);
            let w = strip.width() / modes.len() as f32;
            for (i, &(key, title)) in modes.iter().enumerate() {
                let r = Rect::from_min_size(
                    strip.min + vec2(i as f32 * w, 0.),
                    vec2(w, strip.height()),
                );
                let resp = ui.interact(r, ui.id().with(("permission", key)), Sense::click());
                let hot = resp.hovered() || resp.has_focus();
                if hot {
                    show = i;
                }
                choice_background(ui, r, &resp, i == current, Color32::TRANSPARENT);
                mode(key).0.draw(
                    ui.painter(),
                    r.center(),
                    15.,
                    if i == current || hot { c.fg } else { c.muted },
                );
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::RadioButton,
                        resp.enabled(),
                        i == current,
                        title,
                    )
                });
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    chosen = Some(key);
                }
            }
            ui.add_space(6.);
            let (id, name) = modes[show];
            let title_color = if mode(id).0 == Icon::ShieldOff {
                c.warn
            } else {
                c.fg
            };
            line(ui, 20., name, 14., title_color);
            ui.add_space(2.);
            // Reserve two lines, or the tallest hint if a platform font needs more.
            let hints: Vec<_> = modes
                .iter()
                .map(|(key, _)| {
                    ui.painter().layout(
                        mode(key).1.into(),
                        FontId::proportional(12.),
                        c.muted,
                        width,
                    )
                })
                .collect();
            let height = hints.iter().map(|g| g.size().y).fold(32., f32::max);
            let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, mode(id).1)
            });
            ui.painter().galley(r.min, hints[show].clone(), c.muted);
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

fn pane(ui: &mut Ui, id: &str, rect: Rect) -> Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    child.spacing_mut().item_spacing = vec2(0., 2.);
    child
}

/// Provider marks only appear once, in a rail shared by both lists.
fn rail(ui: &mut Ui, rect: Rect, order: &mut model::Order, filter: &mut Filter) {
    let c = colors();
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius {
            nw: 7,
            ..Default::default()
        },
        c.bubble,
    );
    let mut ui = pane(ui, "provider rail", rect.shrink(4.));
    tooltip::column(ui.ctx(), rect);
    ui.spacing_mut().item_spacing.y = 4.;
    let side = egui::Vec2::splat(36.);
    let (r, resp) = ui.allocate_exact_size(side, Sense::click());
    choice_background(&ui, r, &resp, filter.starred, Color32::TRANSPARENT);
    Icon::Star.draw(
        ui.painter(),
        r.center(),
        19.,
        if filter.starred { c.fg } else { c.muted },
    );
    if selectable(resp, filter.starred, "Favorite models")
        .tip("Favorite models")
        .clicked()
    {
        filter.starred = !filter.starred;
    }
    for p in BOTH {
        let on = order.primary() == p;
        let (r, resp) = ui.allocate_exact_size(side, Sense::click());
        choice_background(&ui, r, &resp, on, Color32::TRANSPARENT);
        let (icon, tint) = Icon::route(Route::Single(p));
        icon.draw(
            ui.painter(),
            r.center(),
            20.,
            if !on && p == Provider::Codex {
                c.muted
            } else {
                tint
            },
        );
        if on {
            let marker = Rect::from_center_size(r.right_center() - vec2(1.5, 0.), vec2(3., 20.));
            ui.painter().rect_filled(marker, 2., c.accent);
        }
        if selectable(resp, on, &format!("{} models", p.name()))
            .tip(p.name())
            .clicked()
        {
            if !on {
                order.set_primary(p);
                *filter = Filter::default();
            } else {
                filter.starred = false;
            }
        }
    }
}

fn search(ui: &mut Ui, rect: Rect, filter: &mut Filter) {
    let c = colors();
    let mut field = pane(ui, "model search", rect.shrink2(vec2(12., 0.)));
    field.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        let (_, mark) = ui.allocate_space(vec2(16., 16.));
        Icon::Search.draw(ui.painter(), mark.center(), 16., c.muted);
        let edit = ui.add(
            TextEdit::singleline(&mut filter.query)
                .hint_text(RichText::new("Search models…").color(c.muted))
                .font(FontId::proportional(14.))
                .frame(false)
                .margin(egui::Margin::ZERO)
                .desired_width(f32::INFINITY),
        );
        art::field_name(&edit, "Search models");
        let line = if edit.has_focus() { c.muted } else { c.edge };
        ui.painter().hline(
            mark.left()..=rect.right() - 12.,
            rect.bottom() - 1.,
            Stroke::new(1_f32, line),
        );
    });
}

fn reasoning_title(ui: &mut Ui, rect: Rect, name: &str) {
    let c = colors();
    let r = rect.shrink2(vec2(12., 0.));
    let title = ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        "Reasoning",
        FontId::proportional(14.),
        c.muted,
    );
    let width = r.right() - title.right() - 8.;
    if width > 24. {
        let font = FontId::proportional(12.);
        let full = ui
            .painter()
            .layout_no_wrap(name.into(), font.clone(), c.muted)
            .size()
            .x;
        let w = full.min(width);
        let right = r.with_min_x(r.right() - w);
        chrome::line(ui.painter(), right, name, font, c.muted);
        // Only a name that is cut off has more to say.
        if full > width {
            ui.interact(right, ui.id().with("reasoning model"), Sense::hover())
                .on_hover_text(name);
        }
    }
    ui.painter()
        .hline(r.x_range(), r.bottom() - 1., Stroke::new(1_f32, c.edge));
}

/// The star has its own hit target and never changes the selected model.
fn row(
    ui: &mut Ui,
    text: &str,
    selected: bool,
    model: bool,
    favorite: Option<bool>,
) -> (Response, bool) {
    let c = colors();
    let (id, r) = ui.allocate_space(vec2(ui.available_width(), 32.));
    let mut target = r;
    if favorite.is_some() {
        target.max.x -= 28.;
    }
    let resp = ui.interact(target, id, Sense::click());
    choice_background(ui, r, &resp, model && selected, Color32::TRANSPARENT);
    let mut line = target.shrink2(vec2(8., 0.));
    if selected {
        let center = target.right_center() - vec2(if favorite.is_some() { 9. } else { 15. }, 0.);
        Icon::Check.draw(ui.painter(), center, 15., c.fg);
        line.max.x = center.x - 11.;
    }
    chrome::line(ui.painter(), line, text, FontId::proportional(14.), c.fg);
    let resp = selectable(resp, selected, text);
    let toggled = favorite.is_some_and(|fav| {
        let star = r.with_min_x(target.right());
        let mark = ui.interact(star, id.with("favorite"), Sense::click());
        let hot = mark.hovered() || mark.has_focus();
        choice_background(ui, star.shrink(2.), &mark, false, Color32::TRANSPARENT);
        let ink = if fav {
            c.warn
        } else if hot {
            c.fg
        } else {
            c.muted
        };
        Icon::Star.draw(ui.painter(), star.center(), 14., ink);
        let action = if fav { "Remove favorite" } else { "Favorite" };
        selectable(mark, fav, &format!("{action} · {text}"))
            .tip(action)
            .clicked()
    });
    (resp, toggled)
}

fn reasoning(ui: &mut Ui, p: Provider, profile: &mut model::Profile, model: Option<&model::Model>) {
    let default = model.and_then(|m| m.default_effort.as_deref()).map_or_else(
        || "Default".to_owned(),
        |e| format!("Default · {}", model::effort_name(e)),
    );
    if row(ui, &default, profile.effort.is_empty(), false, None)
        .0
        .on_hover_text(&default)
        .clicked()
    {
        profile.effort.clear();
    }
    let Some(m) = model else {
        ui.add(egui::Label::new(label("Choose a model to see available levels.").size(12.)).wrap());
        return;
    };
    match m.efforts.as_slice() {
        [] => {}
        // Nothing to slide between.
        [only] => {
            if row(
                ui,
                &model::effort_name(only),
                *only == profile.effort,
                false,
                None,
            )
            .0
            .on_hover_text(format!("/effort {only}"))
            .clicked()
            {
                profile.effort.clone_from(only);
            }
        }
        // A handle that is held does not go on with another model.
        levels => {
            ui.push_id((p, &m.id), |ui| {
                scale(ui, profile, levels, m.default_effort.as_ref());
            });
        }
    }
    if !profile.effort.is_empty() && !m.efforts.contains(&profile.effort) {
        ui.add_space(6.);
        let text = format!(
            "{} is no longer available for this model.",
            model::effort_name(&profile.effort)
        );
        ui.horizontal(|ui| {
            ui.add_space(8.);
            ui.add(egui::Label::new(RichText::new(text).size(12.).color(colors().warn)).wrap());
        });
    }
}

/// The levels from the lowest to the highest, with the name of the current
/// one above. The level counts from the release, not on the way there.
fn scale(ui: &mut Ui, profile: &mut model::Profile, levels: &[String], default: Option<&String>) {
    let c = colors();
    let place = |effort: &String| levels.iter().position(|e| e == effort).map(|n| n as f64);
    let level = |at: f64| &levels[at as usize];
    let name = |at: f64| model::effort_name(level(at));
    // A level that the model no longer offers has no place, not that of Default.
    let gone = !profile.effort.is_empty() && place(&profile.effort).is_none();
    let default = default.filter(|_| !gone).and_then(place);
    let missing = model::effort_name(&profile.effort);
    let unset = if gone { &missing } else { "Default" };
    ui.add_space(6.);
    let width = ui.available_width();
    let line = |ui: &mut Ui, height| {
        let (_, r) = ui.allocate_space(vec2(width, height));
        r.shrink2(vec2(8., 0.))
    };
    let title = line(ui, 22.);
    let slid = ui
        .horizontal(|ui| {
            ui.add_space(4.);
            motion::slider::Slider::new("Reasoning", 0.0..=(levels.len() - 1) as f64, 1.)
                .width(width - 8.)
                .text(name)
                .rest(default, unset)
                .lively()
                .show(ui, place(&profile.effort))
        })
        .inner;
    if let Some(at) = slid.picked {
        profile.effort.clone_from(level(at));
    }
    if let Some(over) = slid.over {
        let hint = format!("{} · /effort {}", name(over), level(over));
        slid.response.tip(hint);
    }

    let small = FontId::proportional(11.5);
    let right = |ui: &Ui, r: Rect, text: String| {
        let align = Align2::RIGHT_CENTER;
        let p = ui.painter();
        p.text(r.right_center(), align, text, small.clone(), c.muted)
            .left()
    };
    let part = |at: f64| at as f32 / (levels.len() - 1) as f32;
    let (text, font, ink) = match slid.at {
        Some(at) => (
            name(at),
            FontId::new(15., bold()),
            motion::slider::glow::ink(part(at)),
        ),
        None if gone => (missing, FontId::new(15., bold()), c.warn),
        None => (
            default.map_or_else(|| "Choose a level".into(), name),
            FontId::proportional(14.),
            c.muted,
        ),
    };
    let mut free = title;
    if let Some(at) = slid.at {
        // What the glow means, in words.
        let note = if levels.len() > 3 && part(at) >= 0.75 {
            "Higher usage".into()
        } else {
            format!("{} / {}", at + 1., levels.len())
        };
        free.max.x = right(ui, title, note) - 6.;
    }
    chrome::line(ui.painter(), free, &text, font, ink);
    let mut ends = line(ui, 16.);
    ends.max.x = right(ui, ends, name((levels.len() - 1) as f64)) - 6.;
    chrome::line(ui.painter(), ends, &name(0.), small.clone(), c.muted);
}

/// Measure the longer name so changing a mode cannot move the next action.
pub(super) fn toggle(ui: &mut Ui, icon: Icon, name: &str, active: bool) -> Response {
    let c = colors();
    let enabled = format!("{name} on");
    let font = FontId::proportional(13.);
    let width = ui
        .painter()
        .layout_no_wrap(enabled.clone(), font.clone(), c.fg)
        .size()
        .x
        + 32.;
    let (r, resp) = ui.allocate_exact_size(vec2(width, 26.), Sense::click());
    choice_background(ui, r, &resp, active, Color32::TRANSPARENT);
    let ink = if active || resp.hovered() || resp.has_focus() {
        c.fg
    } else {
        c.muted
    };
    let text = if active { &enabled } else { name };
    // The icon and the word stand in the middle together, also when the word is the short one.
    let word = ui.painter().layout_no_wrap(text.into(), font, ink);
    let (icon_size, gap) = (14., 6.);
    let left = r.center().x - (icon_size + gap + word.size().x) / 2.;
    let at = egui::pos2(left + icon_size / 2., r.center().y);
    icon.draw(ui.painter(), at, icon_size, ink);
    let at = egui::pos2(left + icon_size + gap, r.center().y - word.size().y / 2.);
    ui.painter().galley(at, word, ink);
    selectable(resp, active, text)
}

/// The model with its reasoning and Fast, such as `Opus 5.6 · High`.
fn choice(profile: &model::Profile, info: &Installation, unset: &str) -> String {
    let known = info.models.iter().find(|m| m.id == profile.model);
    let mut text = match known {
        Some(m) => m.name.clone(),
        None if profile.model.is_empty() => unset.to_owned(),
        None => profile.model.clone(),
    };
    if !profile.effort.is_empty() {
        text = format!("{text} · {}", model::effort_name(&profile.effort));
    }
    if profile.fast {
        text += " · Fast";
    }
    text
}

/// What new chats start with for this provider, at the foot of its choices. Returns whether it
/// was set or cleared.
fn default_button(
    ui: &mut Ui,
    rect: Rect,
    p: Provider,
    profile: &model::Profile,
    default: &mut Option<model::Profile>,
    info: &Installation,
) -> bool {
    let c = colors();
    ui.painter()
        .hline(rect.x_range(), rect.top(), Stroke::new(1_f32, c.edge));
    let r = rect.shrink(4.);
    let resp = ui.interact(r, ui.id().with(("model default", p)), Sense::click());
    let set = default.as_ref().is_some_and(|d| d.same_choice(profile));
    choice_background(ui, r, &resp, set, Color32::TRANSPARENT);
    // The same check as sending. The model, its level or Fast may no longer be offered.
    let gone = default.as_ref().is_some_and(|d| {
        let check = d.as_default(p).check(p, &info.models, false);
        !info.models.is_empty() && check.is_err()
    });
    let now = default.as_ref().map(|d| choice(d, info, "CLI default"));
    let title = if set {
        "Default for new chats"
    } else {
        "Set as default"
    };
    let detail = match &now {
        Some(now) if gone => format!("Gone: {now}"),
        _ if set => "Click to clear".to_owned(),
        Some(now) => format!("Now {now}"),
        None if profile.fast => "New chats leave out Fast".to_owned(),
        None => "New chats copy this one".to_owned(),
    };
    let mut text = r.shrink2(vec2(8., 0.));
    if set {
        let center = egui::pos2(text.left() + 6., text.center().y);
        Icon::Check.draw(ui.painter(), center, 14., c.accent);
        text.min.x += 20.;
    }
    let font = |size| FontId::proportional(size);
    // A low window has no room for the second line, and the tip says the same.
    if r.height() > 36. {
        let (top, bottom) = text.split_top_bottom_at_fraction(0.5);
        let ink_below = if gone { c.warn } else { c.muted };
        chrome::line(
            ui.painter(),
            top.translate(vec2(0., 2.)),
            title,
            font(13.),
            c.fg,
        );
        let bottom = bottom.translate(vec2(0., -2.));
        chrome::line(ui.painter(), bottom, &detail, font(11.5), ink_below);
    } else {
        chrome::line(ui.painter(), text, title, font(13.), c.fg);
    }
    let tip = if let Some(now) = &now
        && set
        && gone
    {
        format!("{now} is no longer offered, so new chats cannot send with it.\nClick to clear it.")
    } else if set {
        format!(
            "New chats and @{} in them start with this.\nClick to clear it.",
            p.name()
        )
    } else {
        let chosen = choice(profile, info, "CLI default");
        let name = p.name();
        let detail = match &now {
            None => format!("Without a default, {}.", detail.replacen("New", "new", 1)),
            Some(_) => format!("{detail}."),
        };
        format!("Start new chats and @{name} in them with {chosen}.\n{detail}")
    };
    let clicked = selectable(resp, set, &format!("{title} · {}", p.name()))
        .tip(tip)
        .clicked();
    if clicked {
        *default = (!set).then(|| profile.as_default(p));
    }
    clicked
}

#[derive(Default, Clone)]
struct Filter {
    query: String,
    starred: bool,
}

pub(super) struct Picker<'a> {
    pub order: &'a mut model::Order,
    pub folders: &'a [PathBuf],
    pub info: &'a [Installation; 2],
    pub stars: &'a mut [BTreeSet<String>; 2],
    pub defaults: &'a mut [Option<model::Profile>; 2],
    pub freehand_models: &'a mut [BTreeSet<String>; 2],
    pub dialog: &'a mut Dialog,
    pub edit_macro: &'a mut Option<Provider>,
}
impl Picker<'_> {
    pub fn show(&mut self, ui: &mut Ui, available: f32) -> bool {
        let caption = {
            let p = self.order.primary();
            let i = p as usize;
            choice(&self.order.profiles[i], &self.info[i], p.name())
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
        let button = chrome::tinted(ui, Some(mark), &name, colors().fg, true, font).tip(format!(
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
        // The caption grows to the left as effort or Fast changes. Pin the
        // popup to the fixed right edge so it cannot flip across the chat.
        egui::Popup::from_toggle_button_response(&button)
            .id(egui::Id::new("composer models"))
            .align(egui::emath::RectAlign::TOP_END)
            .align_alternatives(&[])
            .gap(6.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(chrome::compact_frame(ui.ctx()))
            .show(|ui| {
                let w = (ui.ctx().content_rect().width() - 24.).clamp(288., 552.);
                let footer = if w < 528. { 78. } else { 44. };
                let h = (button.rect.top() - ui.ctx().content_rect().top() - footer - 18.)
                    .clamp(128., 346.);
                ui.set_width(w);
                let (_, area) = ui.allocate_space(vec2(w, h + footer));
                let body = area.with_max_y(area.top() + h);
                let rail_rect = body.with_max_x(body.left() + 44.);
                let right = body.with_min_x(body.right() - (w * 0.35).clamp(116., 192.));
                let left = body.with_min_x(rail_rect.right()).with_max_x(right.left());
                rail(ui, rail_rect, self.order, &mut filter);
                let rule = Stroke::new(1_f32, colors().edge);
                ui.painter().vline(left.left(), body.y_range(), rule);
                ui.painter().vline(right.left(), body.y_range(), rule);
                ui.painter().hline(body.x_range(), body.bottom(), rule);
                let p = self.order.primary();
                let i = p as usize;
                let profile = &mut self.order.profiles[i];
                let info = &self.info[i];
                let stars = &mut self.stars[i];
                let current = info.models.iter().find(|m| m.id == profile.model);
                let name = match current {
                    Some(m) => m.name.as_str(),
                    None if profile.model.is_empty() => "CLI default",
                    None => &profile.model,
                };
                let header_y = body.top() + 43.;
                search(ui, left.with_max_y(header_y), &mut filter);
                reasoning_title(ui, right.with_max_y(header_y), name);
                let list_area = |rect: Rect| rect.shrink2(vec2(8., 6.)).with_min_y(header_y + 10.);
                let query = filter.query.to_lowercase();
                let mut models = pane(ui, "models", list_area(left));
                ScrollArea::vertical()
                    .id_salt(("models", p, filter.starred, &query))
                    .auto_shrink([false, false])
                    .show(&mut models, |ui| {
                        if query.is_empty()
                            && !filter.starred
                            && row(ui, "CLI default", profile.model.is_empty(), true, None)
                                .0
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
                            let on = profile.model == m.id;
                            let (pick, toggle) = row(ui, &m.name, on, true, Some(fav));
                            if pick.on_hover_text(&m.id).clicked() && !on {
                                profile.model.clone_from(&m.id);
                                profile.model_changed();
                            }
                            if toggle {
                                if fav {
                                    stars.remove(&m.id);
                                } else {
                                    stars.insert(m.id.clone());
                                }
                                changed = true;
                            }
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
                let height = if h < 220. { 34. } else { 50. };
                let default = right.with_min_y(right.bottom() - height);
                let right = right.with_max_y(default.top());
                let mut efforts = pane(ui, "reasoning", list_area(right));
                ScrollArea::vertical()
                    .id_salt(("effort", p, &profile.model))
                    .auto_shrink([false, false])
                    .show(&mut efforts, |ui| {
                        reasoning(
                            ui,
                            p,
                            profile,
                            info.models.iter().find(|m| m.id == profile.model),
                        );
                    });
                changed |= default_button(ui, default, p, profile, &mut self.defaults[i], info);
                let foot = area.with_min_y(body.bottom()).shrink2(vec2(8., 0.));
                changed |= self.controls(ui, foot, p);
            });
        ui.data_mut(|d| d.insert_temp(id, filter));
        changed
    }
    fn controls(&mut self, ui: &mut Ui, foot: Rect, p: Provider) -> bool {
        let c = colors();
        let i = p as usize;
        let profile = &mut self.order.profiles[i];
        let freehand = &mut self.freehand_models[i];
        let mut changed = false;
        let mut edit = false;
        let compact = foot.height() > 50.;
        let top = if compact {
            foot.with_max_y(foot.center().y)
        } else {
            foot
        };
        let lower = if compact {
            foot.with_min_y(top.bottom())
        } else {
            foot
        };
        let mut modes = pane(ui, "conversation mode", top);
        modes.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            let enabled = freehand.contains(&profile.model);
            if mode_button(ui, Icon::Paintbrush, "FreeHand", enabled, FREEHAND_HINT) {
                if enabled {
                    freehand.remove(&profile.model);
                } else {
                    freehand.insert(profile.model.clone());
                }
                changed = true;
            }
            ui.label(label("Separate conversation").size(12.))
                .on_hover_text(FREEHAND_HINT);
        });
        let mut actions = lower.with_max_x(foot.right() - 62.);
        if !compact {
            actions.min.x = foot.left() + 250.;
        }
        let mut tools = pane(ui, "model actions", actions);
        tools.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            let available = !profile.model.is_empty() && profile.model != "default";
            let active = !profile.steering.is_empty() || profile.includes_project(self.folders);
            let macro_button = ui.add_enabled_ui(available, |ui| {
                toggle(ui, Icon::TextQuote, "Macro", active)
            }).inner;
            edit = macro_button.tip("Edit this model’s macro")
                .on_disabled_hover_text("Choose a model to add a macro").clicked();

            let supports_fast = self.info[i].models.iter().any(|m| m.id == profile.model && m.fast.is_some());
            if supports_fast {
                if mode_button(ui,Icon::Speed,"Fast",profile.fast,"Fast mode · Additional usage or charges may apply") {
                    profile.fast = !profile.fast;
                    changed = true;
                }
            } else if profile.fast && ui.button("Turn off Fast").on_hover_text(
                "Fast is unavailable for this model. Turn it off to continue with the same model."
            ).clicked() {
                profile.fast = false;
                changed = true;
            }
        });
        let done = Rect::from_center_size(foot.right_center() - vec2(31., 0.), vec2(54., 27.));
        let resp = ui.interact(done, ui.id().with("done"), Sense::click());
        choice_background(ui, done, &resp, false, c.bubble);
        ui.painter().text(
            done.center(),
            Align2::CENTER_CENTER,
            "Done",
            FontId::proportional(13.),
            c.fg,
        );
        if edit {
            *self.edit_macro = Some(p);
        }
        if art::named(resp, "Done").clicked() || edit {
            ui.close();
        }
        changed
    }
}
