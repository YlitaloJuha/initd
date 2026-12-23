//! Provider update summaries. Keep installer output out of cards and notices.
use super::*;

pub(super) fn version(raw: &str) -> &str {
    raw.split_whitespace()
        .find(|v| semver::Version::parse(v.trim_start_matches('v')).is_ok())
        .unwrap_or(raw)
}

pub(super) fn details(ui: &mut Ui, output: &str) {
    let button = ui.small_button("Details");
    egui::Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(chrome::compact_frame(ui.ctx()).inner_margin(12))
        .show(|ui| {
            ui.set_width((ui.ctx().content_rect().width() - 56.).clamp(120., 480.));
            ui.label(title("Update details"));
            ui.separator();
            ScrollArea::vertical()
                .max_height(ui.ctx().content_rect().height() * 0.4)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(output).monospace().size(12.))
                            .selectable(true)
                            .wrap(),
                    );
                });
        });
}

pub(super) fn indicator(ui: &mut Ui, busy: bool, color: Color32) {
    if busy && ui.style().animation_time > 0. {
        ui.add(egui::Spinner::new().size(15.).color(colors().control));
    } else {
        let (_, r) = ui.allocate_space(egui::vec2(15., 15.));
        if color == colors().good {
            Icon::Check.draw(ui.painter(), r.center(), 15., color);
        } else if busy {
            Icon::Refresh.draw(ui.painter(), r.center(), 15., color);
        } else {
            ui.painter().circle_filled(r.center(), 3., color);
        }
    }
}

// Older profiles store a change as a line with wide separators between
// events and narrow separators within a single event.
fn events(item: &str) -> impl Iterator<Item = &str> {
    item.split("   ·   ").filter(move |s| {
        let Some(name) = s.strip_prefix("New model · ") else {
            return true;
        };
        !item
            .split("   ·   ")
            .any(|part| part.split_once(" → ").is_some_and(|(old, _)| old == name))
    })
}

fn change(ui: &mut Ui, item: &str) {
    for event in events(item) {
        if let Some((old, new)) = event.split_once(" → ") {
            let (old, new) = (version(old), version(new));
            ui.horizontal_wrapped(|ui| {
                let width = ui.available_width();
                ui.add_sized(
                    [width.min(112.), 18.],
                    egui::Label::new(label(old))
                        .halign(egui::Align::Min)
                        .truncate(),
                )
                .on_hover_text(old);
                ui.label(label("→"));
                ui.label(RichText::new(new).family(bold()));
            });
        } else if let Some(name) = event.strip_prefix("New model · ") {
            ui.horizontal_wrapped(|ui| {
                ui.label(label("Added"));
                ui.label(name);
            });
        } else if let Some(v) = event.strip_prefix("Newer CLI on npm · ") {
            ui.label(label(format!("Published on npm · {v}")));
        } else {
            ui.label(event);
        }
    }
}

pub(super) fn changes(ui: &mut Ui, app: &App) {
    let news = &app.desk.news;
    let items = &news.changes;
    if items.is_empty() && news.channels.iter().all(|c| c.latest.is_empty()) {
        return;
    }
    ui.label(title(if items.is_empty() {
        "CLI versions"
    } else {
        "CLI changes"
    }));
    for p in BOTH {
        let mut updates = items
            .iter()
            .filter_map(|s| s.split_once('·'))
            .filter_map(|(name, item)| (name.trim() == p.name()).then_some(item.trim()));
        let first = updates.next();
        let tags = &news.channels[p as usize];
        if first.is_none() && tags.latest.is_empty() {
            continue;
        }
        ui.push_id(p, |ui| {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.;
                ui.horizontal_wrapped(|ui| {
                    let (icon, ink) = Icon::route(Route::Single(p));
                    let (_, r) = ui.allocate_space(egui::vec2(18., 18.));
                    icon.draw(ui.painter(), r.center(), 16., ink);
                    ui.label(RichText::new(format!("{} CLI", p.name())).family(bold()));
                    if !tags.latest.is_empty() {
                        let cached = if app.setup.versions[p as usize].fresh() {
                            ""
                        } else {
                            "Cached · "
                        };
                        ui.label(label(format!("{cached}{}", tags.label())));
                    }
                });
                let Some(first) = first else { return };
                ui.indent("changes", |ui| {
                    change(ui, first);
                    let count = updates.clone().count();
                    if count > 0 {
                        ui.collapsing(format!("History ({count})"), |ui| {
                            for event in updates {
                                ui.separator();
                                change(ui, event);
                            }
                        });
                    }
                });
            });
        });
    }
    for item in items.iter().filter(|s| {
        !s.split_once('·')
            .is_some_and(|(name, _)| BOTH.iter().any(|p| name.trim() == p.name()))
    }) {
        ui.label(label(item));
    }
}

#[test]
fn legacy_changes_keep_real_additions() {
    let line = "Opus 5.5 → Opus 5.6   ·   New model · Opus 5.5   ·   New model · Haiku";
    assert_eq!(
        events(line).collect::<Vec<_>>(),
        ["Opus 5.5 → Opus 5.6", "New model · Haiku"]
    );
    assert_eq!(version("codex-cli 0.180.0"), "0.180.0");
    assert_eq!(version("2.1.357 (Claude Code)"), "2.1.357");
}
