use super::*;

// Overlap a bounded window of picture cards. Front cards are painted last,
// while the exposed strip of every earlier card remains its own stable click
// target. Agents are a text list above the composer instead.
//
// Where a card sits depends only on the area, the number of pictures and the
// first card shown, never on the message being read. Scrolling the
// conversation moves the highlight, not the cards.
struct Slot {
    index: usize,
    rect: Rect,
    hit: Rect,
}

/// The card size, the length of the stack and the most cards that fit in it.
fn fit(area: Rect, wide: bool) -> (egui::Vec2, f32, usize) {
    let size = if wide {
        vec2(area.width().min(98.), 69.)
    } else {
        vec2(57., 39.)
    }
    .min(area.size());
    let (extent, card, step) = if wide {
        (area.height(), size.y, 34.)
    } else {
        (area.width(), size.x, 26.)
    };
    let capacity = 1 + ((extent - card) / step).floor() as usize;
    (size, extent, capacity)
}

/// The first card of a window of `len` out of `count`. The window keeps its
/// place while the card in focus is inside it and otherwise moves only as far
/// as needed to show that card.
fn window(count: usize, len: usize, start: usize, focus: usize) -> usize {
    let start = start.min(count - len);
    if focus < start {
        focus
    } else if focus >= start + len {
        focus + 1 - len
    } else {
        start
    }
}

fn slots(area: Rect, count: usize, start: usize, wide: bool) -> Vec<Slot> {
    let (size, extent, capacity) = fit(area, wide);
    let len = count.min(capacity);
    if len == 0 {
        return vec![];
    }
    let card = if wide { size.y } else { size.x };
    let gaps = len.saturating_sub(1).max(1) as f32;
    let stride = ((extent - card) / gaps).min(card * 0.8);
    let used = (len - 1) as f32 * stride + card;
    (0..len)
        .map(|i| {
            let index = start + i;
            let offset = stride * i as f32;
            // Keyed to the picture, so a card keeps its slant when the window moves.
            let stagger = if len == 1 {
                0.
            } else if index.is_multiple_of(2) {
                -2.
            } else {
                2.
            };
            let pos = if wide {
                area.center_top() + vec2(-size.x / 2. + stagger, offset)
            } else {
                area.right_center() + vec2(-used + offset, -size.y / 2. + stagger)
            };
            let rect = Rect::from_min_size(pos, size);
            let mut hit = rect;
            if i + 1 < len {
                if wide {
                    hit.max.y = hit.min.y + stride;
                } else {
                    hit.max.x = hit.min.x + stride;
                }
            }
            Slot { index, rect, hit }
        })
        .collect()
}

impl App {
    pub(in crate::ui) fn stack_counts(&self) -> (usize, usize) {
        let prefs = self.desk.appearance;
        (
            if prefs.agents {
                self.stacks.agents.len()
            } else {
                0
            },
            if prefs.thumbnails {
                self.stacks.files.len()
            } else {
                0
            },
        )
    }

    pub(in crate::ui) fn stack_cards(&mut self, ui: &mut Ui, region: Rect, wide: bool) {
        let (_, files) = self.stack_counts();
        if files == 0 || region.height() < 24. || region.width() < 44. {
            return;
        }
        let focus = self.stacks.focus();
        let mut f = region;
        let more = self.stacks.new_file && wide && f.height() >= 120.;
        if more {
            f.max.y -= 31.;
        }
        let len = files.min(fit(f, wide).2);
        let start = window(files, len, self.stacks.start, focus);
        self.stacks.start = start;
        let cards = slots(f, files, start, wide);
        let mut hot = None;
        let mut top = None;
        for (i, c) in cards.iter().enumerate() {
            let id = ui.id().with(("chat stack", self.desk.active, c.index));
            let resp = ui.interact(c.hit, id, Sense::click());
            let item = &self.stacks.files[c.index];
            let hint = format!(
                "{} · {} of {}\n{}\n{}",
                item.name(&self.store.media),
                c.index + 1,
                files,
                item.origin(self.desk.session()),
                item.path.display()
            );
            if resp.hovered() || resp.has_focus() {
                hot = Some(i);
            }
            if art::named(resp, &hint).clicked() {
                self.open_stack(Kind::Files, c.index, Some(id));
            }
            if c.index == focus {
                top = Some(i);
            }
        }
        let hidden = files - cards.len();
        for i in (0..cards.len()).filter(|i| Some(*i) != hot).chain(hot) {
            let slot = &cards[i];
            let raised = Some(i) == hot;
            let lift = if self.desk.appearance.reduce_motion {
                0.
            } else {
                ui.ctx()
                    .animate_bool(ui.id().with(("lift", slot.index)), raised)
            };
            let r = slot.rect.translate(if wide {
                vec2(-5. * lift, 0.)
            } else {
                vec2(0., -3. * lift)
            });
            let active = Some(i) == top;
            let p = ui.painter();
            p.rect_filled(
                r.expand(1.5).translate(vec2(0., 1.5)),
                9.,
                Color32::from_black_alpha(42),
            );
            p.rect_filled(r, 8., colors().surface);
            self.file_card(ui, r, slot.index, wide);
            p.rect_stroke(
                r,
                8.,
                Stroke::new(
                    if raised || active { 1.5_f32 } else { 1. },
                    if raised {
                        colors().blue
                    } else if active {
                        colors().accent
                    } else {
                        colors().border
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if hidden > 0 && i + 1 == cards.len() {
                let badge = Rect::from_min_size(r.right_bottom() - vec2(35., 19.), vec2(33., 17.));
                p.rect_filled(badge, 6., colors().select);
                p.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    if hidden > 99 {
                        "99+".into()
                    } else {
                        format!("+{hidden}")
                    },
                    FontId::proportional(11.),
                    colors().fg,
                );
            }
        }
        if more {
            let r = Rect::from_min_size(f.left_bottom() + vec2(0., 4.), vec2(f.width(), 24.));
            if ui.put(r, Button::new("New image")).clicked() {
                self.stacks.new_file = false;
                self.stacks.jump = Some(self.desk.session().history.len());
                ui.ctx().request_repaint();
            }
        }
    }

    fn file_card(&mut self, ui: &Ui, r: Rect, index: usize, wide: bool) {
        let path = &self.stacks.files[index].path;
        let p = ui.painter();
        match self.paint.thumbnail(path, ui.ctx(), &self.tx) {
            Ok(Some(tex)) => {
                let mut image = egui::Image::new(tex).corner_radius(6.);
                let size = tex.size_vec2();
                let crop = (size.x / size.y) / (r.width() / r.height());
                let extent = vec2((1. / crop).min(1.), crop.min(1.));
                image = image.uv(Rect::from_center_size(egui::pos2(0.5, 0.5), extent));
                image.paint_at(ui, r.shrink(2.));
            }
            Ok(None) => Icon::Media.draw(p, r.center(), 16., colors().faint),
            Err(()) => {
                if wide {
                    p.text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        "Unavailable",
                        FontId::proportional(11.),
                        colors().warn,
                    );
                } else {
                    Icon::Info.draw(p, r.center(), 16., colors().warn);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_window_moves_only_to_keep_the_focus_in_view() {
        // All 15 fit: nothing ever moves.
        for focus in 0..15 {
            assert_eq!(window(15, 15, 0, focus), 0);
        }
        // 200 pictures, 17 shown, starting at the end.
        let start = window(200, 17, 0, 199);
        assert_eq!(start, 183);
        for focus in (183..200).rev() {
            assert_eq!(window(200, 17, start, focus), start);
        }
        assert_eq!(window(200, 17, start, 182), 182);
        assert_eq!(window(200, 17, 182, 199), 183);
        // A shorter stack after a resize still starts in range.
        assert_eq!(window(200, 5, 199, 199), 195);
    }
}
