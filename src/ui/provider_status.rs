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

/// The latest change in a few words.
fn brief(item: &str) -> String {
    let parts = events(item).map(|event| {
        if let Some((old, new)) = event.split_once(" → ") {
            format!("{} → {}", version(old), version(new))
        } else if let Some(name) = event.strip_prefix("New model · ") {
            format!("Added {name}")
        } else {
            event.to_owned()
        }
    });
    parts.collect::<Vec<_>>().join(" · ")
}

/// One line for each CLI with its versions, and all that changed when it is selected.
pub(super) fn changes(ui: &mut Ui, app: &App, of: Option<Provider>) {
    let news = &app.desk.news;
    let own = |s: &str, p: Provider| {
        let (name, item) = s.split_once('·')?;
        (name.trim() == p.name()).then(|| item.trim().to_owned())
    };
    let sides = BOTH
        .into_iter()
        .filter(|p| of.is_none_or(|of| of == *p))
        .map(|p| {
            let updates: Vec<_> = news.changes.iter().filter_map(|s| own(s, p)).collect();
            (p, updates, &news.channels[p as usize])
        })
        .filter(|(_, updates, tags)| !updates.is_empty() || !tags.latest.is_empty())
        .collect::<Vec<_>>();
    let others = news
        .changes
        .iter()
        .filter(|s| of.is_none() && BOTH.iter().all(|&p| own(s, p).is_none()))
        .collect::<Vec<_>>();
    if sides.is_empty() && others.is_empty() {
        return;
    }
    rows::boxed(ui, |ui| {
        for (p, updates, tags) in sides {
            let mut about = updates.first().map(|item| brief(item)).unwrap_or_default();
            if !tags.latest.is_empty() {
                if !about.is_empty() {
                    about.push_str(" · ");
                }
                if !app.setup.versions[p as usize].fresh() {
                    about.push_str("Cached · ");
                }
                about.push_str(&tags.label());
            }
            let name = format!("{} CLI", p.name());
            let (icon, ink) = Icon::route(Route::Single(p));
            let row = rows::line(&name).about(&about).icon(icon, ink);
            rows::part(ui, p, |ui| {
                if updates.is_empty() {
                    row.show(ui, |_| {});
                    return;
                }
                let id = ui.id().with("changes");
                let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
                if row.open(ui, rows::End::List(open), |_| {}).0.clicked() {
                    ui.data_mut(|d| d.insert_temp(id, !open));
                }
                if open {
                    let margin = egui::Margin {
                        left: 35,
                        right: 14,
                        top: 0,
                        bottom: 10,
                    };
                    Frame::new().inner_margin(margin).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 3.;
                        for item in &updates {
                            change(ui, item);
                        }
                    });
                }
            });
        }
        for item in others {
            rows::contents(ui, std::slice::from_ref(item), rows::PAD, false);
        }
    });
    ui.add_space(8.);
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
