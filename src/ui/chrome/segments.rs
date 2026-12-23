//! A single track for short, mutually exclusive choices. Allocate the track
//! before painting so selected states never change the surrounding layout.
use super::*;

pub(in crate::ui) fn segments<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    draw(
        ui,
        current,
        options.iter().map(|&(value, name)| (value, name, "")),
    )
}

pub(in crate::ui) fn segments_with_hints<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, &str, String)],
) -> bool {
    draw(
        ui,
        current,
        options
            .iter()
            .map(|(value, name, hint)| (*value, *name, hint.as_str())),
    )
}

fn draw<'a, T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    options: impl Iterator<Item = (T, &'a str, &'a str)>,
) -> bool {
    let c = colors();
    let font = FontId::proportional(13.);
    let items = options
        .map(|(value, name, hint)| {
            let text = ui
                .painter()
                .layout_no_wrap(name.to_owned(), font.clone(), c.fg);
            (value, name, hint, text.size().x + 20.)
        })
        .collect::<Vec<_>>();
    let total = items.iter().map(|item| item.3).sum::<f32>();
    if total == 0. {
        return false;
    }
    let width = if ui.is_sizing_pass() {
        total + 4.
    } else {
        (total + 4.).min(ui.available_width().max(4.))
    };
    let (id, track) = ui.allocate_space(vec2(width, 28.));
    ui.painter().rect_filled(track, 8., c.surface);
    let scale = (track.width() - 4.) / total;
    let mut left = track.left() + 2.;
    let mut changed = false;
    // Resolve the click before painting so only one choice is highlighted,
    // including the frame that changes the selection.
    let mut slots = Vec::with_capacity(items.len());
    for (i, (value, name, hint, w)) in items.into_iter().enumerate() {
        let slot = Rect::from_min_size(egui::pos2(left, track.top() + 2.), vec2(w * scale, 24.));
        left = slot.right();
        let mut response = ui.interact(slot, id.with(i), Sense::click());
        if response.clicked() && *current != value {
            *current = value;
            changed = true;
            response.mark_changed();
            ui.ctx().request_repaint();
        }
        slots.push((value, name, hint, w, slot, response));
    }
    for (value, name, hint, w, slot, response) in slots {
        let selected = *current == value;
        choice_background(ui, slot, &response, selected, Color32::TRANSPARENT);
        let ink = if selected || response.hovered() || response.has_focus() {
            c.fg
        } else {
            c.muted
        };
        let clipped = slot.width() < w - 12.;
        if clipped {
            line(
                ui.painter(),
                slot.shrink2(vec2(4., 0.)),
                name,
                font.clone(),
                ink,
            );
        } else {
            ui.painter().text(
                slot.center(),
                egui::Align2::CENTER_CENTER,
                name,
                font.clone(),
                ink,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::RadioButton,
                response.enabled(),
                selected,
                name,
            )
        });
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if !hint.is_empty() {
            response.on_hover_text(hint);
        } else if clipped {
            response.on_hover_text(name);
        }
    }
    changed
}

#[test]
fn segment_targets_stay_put_and_honor_disabled_state() {
    use egui::{Event, PointerButton, RawInput};
    let ctx = Context::default();
    let mut current = 0;
    let mut frame = |enabled, events| {
        let mut changed = false;
        let mut next = Rect::NOTHING;
        let output = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            changed =
                                segments(ui, &mut current, &[(0, "One"), (1, "Second choice")]);
                        });
                        next = ui.button("Next").rect;
                    });
                });
            },
        );
        let centers = ["One", "Second choice"].map(|name| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.galley.rect.translate(t.pos.to_vec2()).center())
                    }
                    _ => None,
                })
                .unwrap()
        });
        (current, changed, centers, next)
    };
    let (_, _, centers, next) = frame(true, vec![]);
    let click = |pos, pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    frame(true, click(centers[1], true));
    assert_eq!(
        frame(true, click(centers[1], false)),
        (1, true, centers, next)
    );
    frame(false, vec![]);
    frame(false, click(centers[0], true));
    assert_eq!(
        frame(false, click(centers[0], false)),
        (1, false, centers, next)
    );
}
