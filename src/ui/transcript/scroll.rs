//! Keep the first visible message in place while the reader is away from
//! the end. New rows and layout changes below it need no compensation.
use super::*;
use egui::{Id, Rect, vec2};

#[derive(Clone, Copy, Default)]
struct Position {
    // History is append-only. A row is identified by its absolute index,
    // even when an earlier page of the conversation is loaded.
    first: Option<(usize, f32)>,
    away_since: Option<f64>,
    seen: usize,
    streamed: usize,
    hold: bool,
    glide: Option<Glide>,
}

/// A short scroll to a place in the conversation.
#[derive(Clone, Copy)]
struct Glide {
    /// None is the end, also when it moves on meanwhile.
    row: Option<usize>,
    start: f64,
    from: Option<f32>,
}

pub(super) struct Anchors {
    previous: Position,
    first: Option<(usize, f32)>,
    origin: f32,
    view: Rect,
    shift: f32,
    target: Option<f32>,
}

// The main transcript is drawn once per pass. A disclosure can change its
// row immediately or on the next pass, depending on how it stores its state.
pub(super) fn keep_place(ui: &Ui) {
    ui.data_mut(|d| d.insert_temp(Id::new("hold transcript"), true));
}

/// Open or close a disclosure without moving the rows being read.
pub(super) fn flip(ui: &Ui, id: Id, open: bool) {
    keep_place(ui);
    ui.data_mut(|d| d.insert_temp(id, !open));
    ui.ctx().request_repaint();
}

/// Return to the end and follow it again. A new reply can arrive between the
/// click and the next layout pass, so this never aims at a particular row.
pub(super) fn to_latest(viewport: &Ui, reduce_motion: bool) {
    let id = viewport.id();
    let start = viewport.input(|i| i.time);
    viewport.data_mut(|d| {
        if reduce_motion {
            d.remove::<Position>(id);
        } else {
            d.get_temp_mut_or_default::<Position>(id).glide = Some(Glide {
                row: None,
                start,
                from: None,
            });
        }
    });
}

impl Anchors {
    pub(super) fn new(viewport: &Ui) -> Self {
        let previous = viewport
            .data(|d| d.get_temp(viewport.id()))
            .unwrap_or_default();
        Self {
            previous,
            first: None,
            origin: 0.,
            view: Rect::NOTHING,
            shift: 0.,
            target: None,
        }
    }

    pub(super) fn chapter(&mut self, ui: &Ui, row: usize) {
        self.previous.glide = Some(Glide {
            row: Some(row),
            start: ui.input(|i| i.time),
            from: None,
        });
    }

    pub(super) fn retain(&self, show: &mut usize, entries: usize, jump: Option<usize>) {
        // A session can receive new replies while a different tab is active.
        // Keep the remembered row in the rendered range on the first frame back.
        let reading = self.previous.away_since.and(self.previous.first);
        if let Some(n) = jump
            .or_else(|| self.previous.glide.and_then(|g| g.row))
            .or_else(|| reading.map(|(n, _)| n))
        {
            *show = (*show).max(entries.saturating_sub(n));
        }
    }

    pub(super) fn begin(&mut self, ui: &Ui, view: Rect) {
        self.origin = ui.max_rect().top();
        self.view = view;
    }

    pub(super) fn row(&mut self, n: usize, rect: Rect) {
        let top = rect.top() - self.origin;
        if self.previous.glide.is_some_and(|g| g.row == Some(n)) {
            self.target = Some(top);
        }
        if self.first.is_none() && rect.bottom() - self.origin > self.view.top() {
            self.first = Some((n, top));
        }
        if let Some((old, before)) = self.previous.first
            && n == old
        {
            // Content coordinates exclude the user's own scroll movement.
            self.shift = top - before;
        }
    }

    pub(super) fn first_row(&self) -> Option<usize> {
        self.first.map(|(row, _)| row)
    }

    pub(super) fn adjust(&mut self, ui: &Ui, jumping: bool) {
        let clicked = ui
            .data_mut(|d| d.remove_temp::<bool>(Id::new("hold transcript")))
            .is_some();
        let hold = clicked || self.previous.hold;
        self.previous.hold = clicked;
        if jumping || ui.input(|i| i.pointer.any_pressed() || i.raw_scroll_delta.y != 0.) {
            self.previous.glide = None;
        }
        if jumping {
            return;
        }
        // Loading earlier history prepends rows. Account for that height
        // before interpolating, so the first frame still shows the old turn.
        let end = (ui.min_size().y - self.view.height()).max(0.);
        let glide = self.previous.glide.take().and_then(|g| {
            let target = g.row.map_or(Some(end), |_| self.target)?;
            Some((g, target.min(end)))
        });
        let delta = if let Some((mut g, target)) = glide {
            let from = *g.from.get_or_insert(self.view.top() + self.shift);
            let t = ((ui.input(|i| i.time) - g.start) / 0.2).clamp(0., 1.) as f32;
            if t < 1. {
                self.previous.glide = Some(g);
                ui.ctx().request_repaint();
            }
            egui::lerp(from..=target, t * t * (3. - 2. * t)) - self.view.top()
        } else if hold || self.previous.away_since.is_some() {
            self.shift
        } else {
            // Follow only when already at the bottom. egui applies a wheel
            // gesture after this adjustment, so it always releases following.
            end - self.view.top()
        };
        if delta.abs() > 0.5 {
            ui.scroll_with_delta(vec2(0., -delta));
            ui.ctx().request_discard("keep chat reading position");
        }
    }

    // None hides the button. Wait a moment before showing it to avoid a flash
    // when the user briefly scrolls up or the layout is still settling.
    pub(super) fn save(
        self,
        viewport: &Ui,
        bottom: bool,
        history: &[Entry],
        streamed: usize,
    ) -> Option<bool> {
        let mut position = self.previous;
        position.first = self.first;
        let now = viewport.input(|i| i.time);
        if bottom || position.away_since.is_none() {
            position.seen = history.len();
            position.streamed = streamed;
            position.away_since = (!bottom).then_some(now);
        }
        viewport.data_mut(|d| d.insert_temp(viewport.id(), position));
        let elapsed = now - position.away_since?;
        // Already on the way there.
        if position.glide.is_some_and(|g| g.row.is_none()) {
            return None;
        }
        if elapsed < 0.15 {
            viewport
                .ctx()
                .request_repaint_after(Duration::from_millis(150));
            return None;
        }
        Some(
            streamed > position.streamed
                || history
                    .iter()
                    .skip(position.seen)
                    .any(|e| !e.input && e.author != "initd"),
        )
    }
}

/// Centred under the visible message column, which may be narrower than the
/// scroll area around it.
pub(super) fn jump_button(ui: &Ui, column: Rect, new_reply: bool) -> bool {
    let width = column.width();
    if column.height() < 42. || width < 40. {
        return false;
    }
    let name = if new_reply {
        "New reply"
    } else {
        "Jump to latest"
    };
    let ink = if new_reply {
        colors().accent
    } else {
        colors().fg
    };
    let painter = ui.painter();
    let caption = painter.layout_no_wrap(name.into(), egui::FontId::proportional(12.5), ink);
    let full = caption.size().x + 42.;
    let compact = full + 12. > width;
    let size = vec2(if compact { 30. } else { full }, 30.);
    let center = column.center_bottom() + vec2(0., -23.);
    let rect = Rect::from_center_size(center, size);
    let caption = (!compact).then_some(caption);
    let response = floating(ui, "latest", rect, Icon::Down, caption, ink, ink);
    art::named(response, "Jump to latest").clicked()
}

/// A control floating over the conversation, round when it has no caption.
/// `edge` outlines it while it is active.
pub(super) fn floating(
    ui: &Ui,
    id: &str,
    rect: Rect,
    icon: Icon,
    caption: Option<std::sync::Arc<egui::Galley>>,
    ink: Color32,
    edge: Color32,
) -> egui::Response {
    let response = ui.interact(rect, ui.id().with(id), egui::Sense::click());
    let c = colors();
    let (fill, edge) = if response.hovered() || response.has_focus() {
        (c.select, edge)
    } else {
        (c.bar, c.edge)
    };
    let (radius, x) = if caption.is_some() {
        (6., 17.)
    } else {
        (15., 15.)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, radius, fill);
    let stroke = Stroke::new(1_f32, edge);
    painter.rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
    icon.draw(painter, rect.left_center() + vec2(x, 0.), 14., ink);
    if let Some(caption) = caption {
        let at = rect.left_center() + vec2(29., -caption.size().y * 0.5);
        painter.galley(at, caption, ink);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caption(out: &egui::FullOutput, name: &str) -> egui::Pos2 {
        out.shapes
            .iter()
            .find_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                let p = t.pos + t.galley.size() * 0.5;
                (t.galley.text() == name && s.clip_rect.contains(p)).then_some(p)
            })
            .unwrap_or_else(|| panic!("{name} should be visible"))
    }

    #[test]
    fn prepend_resize_and_switch_while_reading_then_resume_following() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (store, mut desk) = Store::open(dir.path().join("store"))?;
        desk.session_mut().history.extend((0..180).map(|i| {
            // An old reply is not a new one, however long ago it came.
            let author = if i == 0 { "Claude" } else { "initd" };
            Entry::output(author, format!("Line {i}"))
        }));
        desk.sessions
            .push(Session::new(vec![], Route::Single(Provider::Codex)));
        desk.sessions[1]
            .history
            .push(Entry::output("initd", "Other session"));
        let mut app = App::new(store, desk);
        let ctx = Context::default();
        configure(&ctx);
        let draw = |app: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(430., 360.))),
                time: Some(ctx.input(|i| i.time) + 0.2),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.sync_stacks();
                    app.transcript(ui, ctx, 0.);
                });
            })
        };
        draw(&mut app, vec![]);
        assert!(app.stacks.at_bottom);
        app.stacks.jump = Some(128);
        draw(&mut app, vec![]);
        let out = draw(&mut app, vec![]);
        assert!(!app.stacks.at_bottom);
        let y = caption(&out, "Line 128").y;
        caption(&out, "Jump to latest");
        // Layout can snap to a neighbouring pixel after fractional zoom.
        let assert_anchor = |out: &egui::FullOutput| {
            let drift = (caption(out, "Line 128").y - y).abs();
            assert!(
                drift * out.pixels_per_point <= 1.,
                "anchor moved by {drift} pt"
            );
        };
        app.show_history.insert(0, 120);
        assert_anchor(&draw(&mut app, vec![]));
        // A disclosure above the viewport changes height.
        app.desk.session_mut().history[113].body = "More detail\n".repeat(4);
        assert_anchor(&draw(&mut app, vec![]));
        // Neither initd's notes nor your own prompt is a reply to read.
        let mut own = Entry::output("You  ·  Claude", "One more thing");
        own.input = true;
        let note = Entry::output("initd", "Saved");
        app.desk.session_mut().history.extend([note, own]);
        let out = draw(&mut app, vec![]);
        assert_anchor(&out);
        caption(&out, "Jump to latest");
        app.desk.active = 1;
        caption(&draw(&mut app, vec![]), "Other session");
        app.desk.sessions[0]
            .history
            .extend((0..100).map(|_| Entry::output("Claude", "New answer")));
        app.desk.active = 0;
        let out = draw(&mut app, vec![]);
        assert_anchor(&out);
        let pos = caption(&out, "New reply");
        for pressed in [true, false] {
            draw(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        draw(&mut app, vec![]);
        assert!(app.stacks.at_bottom);
        app.desk
            .session_mut()
            .history
            .push(Entry::output("initd", "Latest line"));
        caption(&draw(&mut app, vec![]), "Latest line");
        assert!(app.stacks.at_bottom);
        Ok(())
    }
}
