//! The search bar shared by the terminal, the open file and the chat. Each keeps its own matches.
use super::*;
use egui::{Id, vec2};

#[derive(Default)]
pub(super) struct Bar {
    pub query: String,
    pub edited: bool,
    pub step: i32,
    /// The next match is further up.
    pub up: bool,
}

impl Bar {
    /// Returns true on dismissal. Consume navigation before the text edit or
    /// terminal can interpret Enter/Escape as input.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        id: Id,
        hint: &str,
        (current, count): (Option<usize>, usize),
        focus: bool,
    ) -> bool {
        // Letters typed in the same frame belong in the bar.
        if focus {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.is_enabled() && ui.memory(|m| m.has_focus(id));
        if focused {
            self.step = ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::SHIFT, Key::Enter) {
                    -1
                } else if i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                    1
                } else {
                    0
                }
            });
        }
        let c = colors();
        let caption = if self.query.is_empty() {
            String::new()
        } else if count == 0 {
            "No results".to_owned()
        } else if let Some(i) = current {
            format!("{} / {count}", i + 1)
        } else {
            format!("{count} found")
        };
        // Never shorten the count. Part of a number reads as a smaller one.
        let count_text = egui::WidgetText::from(label(caption)).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        let room = count_text.size().x.max(68.);
        let width = (ui.available_width() - 142. - room).max(60.);
        let edit = Frame::new()
            .fill(c.canvas)
            .corner_radius(6)
            .stroke(Stroke::new(1_f32, if focused { c.accent } else { c.edge }))
            .outer_margin(egui::Margin::symmetric(0, 3))
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| {
                let (_, r) = ui.allocate_space(vec2(15., 18.));
                Icon::Search.draw(ui.painter(), r.center(), 14., c.muted);
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .id(id)
                        .frame(false)
                        .hint_text(hint)
                        .desired_width(width),
                )
            })
            .inner;
        art::field_name(&edit, hint);
        // egui can clear keyboard focus before dispatching Escape to the edit.
        if ui.is_enabled()
            && (focused || edit.lost_focus())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            return true;
        }
        self.edited = edit.changed();
        ui.add_sized(vec2(room, 22.), egui::Label::new(count_text));
        ui.spacing_mut().button_padding.x = 4.;
        for (glyph, up) in [("↑", true), ("↓", false)] {
            let (name, step) = if up == self.up {
                ("Next match · Enter", 1)
            } else {
                ("Previous match · Shift+Enter", -1)
            };
            let button = ui.add_enabled(count > 0, Button::new(glyph).min_size(vec2(24., 24.)));
            if art::named(button, name).clicked() {
                self.step = step;
            }
        }
        if focus || self.step != 0 {
            edit.request_focus();
        }
        Icon::Close
            .button(ui, 22., false, "Close search · Esc")
            .clicked()
    }
}
