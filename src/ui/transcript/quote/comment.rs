//! The box for an optional comment on quoted text.
use super::*;
use egui::{FontId, Galley, Modifiers, Pos2};

/// Quoted text and the comment being written on it, kept for each chat.
#[derive(Clone, Default)]
pub(super) struct Comment {
    quote: String,
    note: String,
    spots: Vec<Spot>,
    /// Where the selection ended, and the scroll position then.
    at: Pos2,
    offset: f32,
    height: f32,
    fresh: bool,
}

/// The selected part of one text, and where that text was.
#[derive(Clone)]
pub(super) struct Spot {
    /// The text up to the end of the selection. A reply that is still being
    /// written only adds to it.
    text: String,
    from: usize,
    to: usize,
    pos: Pos2,
}

impl Spot {
    /// `rows` are the selected parts of the rows, from the first to the last.
    pub(super) fn new(text: &egui::epaint::TextShape, rows: &[Rect]) -> Option<Self> {
        let (first, last) = (rows.first()?, rows.last()?);
        let galley = &text.galley;
        let from = galley.cursor_from_pos(first.left_center().to_vec2()).index;
        let to = galley.cursor_from_pos(last.right_center().to_vec2()).index;
        Some(Self {
            text: galley.text().chars().take(to).collect(),
            from,
            to,
            pos: text.pos,
        })
    }

    /// How far `text` is from where this was, if it is the same text.
    fn distance(&self, text: &egui::epaint::TextShape) -> Option<f32> {
        // Short words are found again only near their place.
        const FAR: f32 = 60.;
        let distance = text.pos.distance(self.pos);
        (text.galley.text().starts_with(&self.text) && (distance < FAR || self.to >= 24))
            .then_some(distance)
    }

    /// The selected part of each row, in a text that may have wrapped anew.
    fn rows(&self, galley: &Galley) -> Vec<Rect> {
        let cursor = |at| galley.layout_from_cursor(egui::text::CCursor::new(at));
        let (from, to) = (cursor(self.from), cursor(self.to));
        let rows = galley.rows.iter().enumerate();
        rows.skip(from.row)
            .take((to.row + 1).saturating_sub(from.row))
            .map(|(n, row)| {
                let left = if n == from.row {
                    row.x_offset(from.column)
                } else {
                    0.
                };
                let right = if n == to.row {
                    row.x_offset(to.column)
                } else {
                    row.size.x
                };
                Rect::from_min_max(egui::pos2(left, 0.), egui::pos2(right, row.size.y))
                    .translate(row.pos.to_vec2())
            })
            .filter(|rect| rect.width() > 0.)
            .collect()
    }

    pub(super) fn shift(&mut self, by: egui::Vec2) {
        self.pos += by;
    }
}

/// What to add to the message: the quote and its comment.
pub(in crate::ui::transcript) struct Quoted {
    pub(in crate::ui::transcript) text: String,
    pub(in crate::ui::transcript) note: String,
}

impl Comment {
    pub(super) fn new(quote: String, mut spots: Vec<Spot>, at: Pos2, offset: f32) -> Self {
        // The long ones are found anywhere, and tell where the short ones went.
        spots.sort_by_key(|spot| std::cmp::Reverse(spot.to));
        Self {
            quote,
            note: String::new(),
            spots,
            at,
            offset,
            height: 92.,
            fresh: true,
        }
    }

    pub(super) fn blank(&self) -> bool {
        self.note.trim().is_empty()
    }

    /// Whether the message column has room for the box.
    pub(super) fn fits(column: Rect) -> bool {
        column.width() >= 220. && column.height() >= 110.
    }

    /// Keep the quoted text marked, also when a reply above it grows. Returns
    /// the area of the marks that are in view.
    fn mark(&mut self, ui: &Ui, offset: f32) -> Option<Rect> {
        let shift = vec2(0., self.offset - offset);
        self.offset = offset;
        self.at += shift;
        let view = ui.clip_rect();
        let fill = ui.visuals().selection.bg_fill;
        let mut area: Option<Rect> = None;
        let mut moved: Option<egui::Vec2> = None;
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(ui.layer_id());
            let mut marks: HashMap<usize, Vec<Rect>> = HashMap::new();
            for spot in &mut self.spots {
                spot.pos += shift + moved.unwrap_or_default();
                let found = list
                    .all_entries()
                    .enumerate()
                    .filter_map(|(n, entry)| match &entry.shape {
                        egui::Shape::Text(text) => Some((n, entry.clip_rect, text)),
                        _ => None,
                    })
                    .filter_map(|(n, clip, text)| Some((spot.distance(text)?, n, clip, text)))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, n, clip, text)) = found {
                    let by = text.pos - spot.pos;
                    moved = Some(moved.unwrap_or_default() + by);
                    spot.pos = text.pos;
                    for row in spot.rows(&text.galley) {
                        let rect = row.translate(text.pos.to_vec2());
                        if clip.intersect(view).intersects(rect) {
                            area = Some(area.map_or(rect, |a| a.union(rect)));
                        }
                        marks.entry(n).or_default().push(rect);
                    }
                }
            }
            // Behind the text, so it stays as readable as while it was selected.
            for (n, rects) in marks {
                list.mutate_shape(egui::layers::ShapeIdx(n), |entry| {
                    let text = std::mem::replace(&mut entry.shape, egui::Shape::Noop);
                    let marks = rects
                        .into_iter()
                        .map(|rect| egui::Shape::rect_filled(rect, 0., fill));
                    entry.shape = egui::Shape::Vec(marks.chain([text]).collect());
                });
            }
        });
        self.at += moved.unwrap_or_default();
        area
    }

    /// Below the marked text, or above it when only that side has room. It stays in view when the
    /// text does not.
    fn place(&self, column: Rect, marked: Option<Rect>) -> Rect {
        let room = column.shrink2(vec2(6., 6.));
        let size = vec2(room.width().min(400.), self.height);
        let marked = marked.unwrap_or(Rect::from_center_size(self.at, vec2(0., 20.)));
        let below = marked.bottom() + 8.;
        let above = marked.top() - 8. - size.y;
        let top = if below + size.y > room.bottom() && above >= room.top() {
            above.min(room.bottom() - size.y)
        } else {
            below.min(room.bottom() - size.y).max(room.top())
        };
        let left = (self.at.x - size.x * 0.5)
            .min(room.right() - size.x)
            .max(room.left());
        Rect::from_min_size(egui::pos2(left, top), size)
    }

    /// Draws the box. `None` keeps it open, `Some(None)` closes it.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        offset: f32,
        column: Rect,
    ) -> Option<Option<Quoted>> {
        let marked = self.mark(ui, offset);
        let rect = self.place(column, marked);
        let field = ui.id().with("quote comment");
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("quote comment box")
                .max_rect(rect),
        );
        let start = motion::dialog::mark(&ui);
        // Clicks between the controls do not reach the conversation below.
        // It is no stop for the keyboard.
        let back = egui::Sense::CLICK | egui::Sense::DRAG;
        ui.interact(rect, field.with("back"), back);
        let (mut add, mut cancel) = (false, false);
        // egui can take the focus away before the field sees Escape.
        if ui.memory(|m| m.has_focus(field) || m.had_focus_last_frame(field)) {
            scroll::keep_place(&ui);
            ui.input_mut(|i| {
                cancel = i.consume_key(Modifiers::NONE, Key::Escape);
                add = !i.modifiers.shift
                    && (i.consume_key(Modifiers::COMMAND, Key::Enter)
                        || i.consume_key(Modifiers::CTRL, Key::Enter)
                        || i.consume_key(Modifiers::NONE, Key::Enter));
            });
        }
        let shown = Frame::new()
            .inner_margin(egui::Margin {
                left: 14,
                right: 10,
                top: 12,
                bottom: 10,
            })
            .corner_radius(16)
            .fill(colors().bar)
            .stroke(Stroke::new(1_f32, colors().edge))
            .shadow(ui.visuals().popup_shadow)
            .show(&mut ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(6., 8.);
                ScrollArea::vertical()
                    .id_salt("quote comment text")
                    .max_height((column.height() - 80.).clamp(22., 130.))
                    .show(ui, |ui| {
                        let hint = "Add an optional comment…";
                        let edit = caret::multiline(ui, field, &mut self.note)
                            .desired_width(f32::INFINITY)
                            .desired_rows(1)
                            .font(FontId::proportional(14.))
                            .frame(false)
                            .hint_text(RichText::new(hint).size(14.).color(colors().faint));
                        let response = ui.add(edit);
                        art::field_name(&response, "Comment on the quote");
                        if std::mem::take(&mut self.fresh) {
                            response.request_focus();
                        }
                    });
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 28.),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        let widgets = &mut ui.visuals_mut().widgets;
                        for state in [
                            &mut widgets.inactive,
                            &mut widgets.hovered,
                            &mut widgets.active,
                        ] {
                            state.corner_radius = egui::CornerRadius::same(14);
                        }
                        ui.spacing_mut().button_padding = vec2(13., 4.);
                        let size = vec2(0., 28.);
                        add |= ui
                            .add(theme::primary("Add").min_size(size))
                            .tip("Add to your message · Enter")
                            .clicked();
                        cancel |= ui.add(Button::new("Cancel").min_size(size)).clicked();
                    },
                );
            });
        motion::dialog::popover(&ui, field, start);
        let rect = shown.response.rect;
        if (self.height - rect.height()).abs() > 0.5 {
            self.height = rect.height();
            ui.ctx().request_discard("quote comment resized");
        }
        if add {
            return Some(Some(Quoted {
                text: std::mem::take(&mut self.quote),
                note: std::mem::take(&mut self.note),
            }));
        }
        // An empty box goes away like a menu. A written comment stays.
        let away = self.blank()
            && ui.input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
            });
        (cancel || away).then_some(None)
    }
}
