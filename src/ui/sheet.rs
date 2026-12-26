//! A page over the settings window. While it slides in, the settings behind it get dim and then
//! give way to a blurred picture of them. It is made once, so that it costs nothing while the page
//! is there.
use super::*;
use egui::{ColorImage, Id, Rect, Sense, TextureHandle, UiBuilder, Vec2, emath::lerp, vec2};
use motion::page::{COME, Move, Slide, Still};

/// How much of the settings stays in view around the page.
const MARGIN: f32 = 22.;
/// Points of the window in one pixel of the picture.
const CELL: f32 = 3.;
/// The picture comes a few frames after it was asked for, and with a slow renderer maybe too late
/// to come in with the page. One slow frame, as the first picture has, is no reason to give up.
const PATIENCE: (f32, u32) = (0.1, 2);

#[derive(Default)]
enum Behind {
    #[default]
    Closed,
    /// For which picture, and for how many frames.
    Waiting(u64, u32),
    /// Without a picture, the settings are only dimmed, but more.
    Plain(Move),
    /// With the size and the colour of the window when it was taken.
    Picture(TextureHandle, Vec2, Color32, Move),
}

#[derive(Default)]
pub(super) struct Sheet {
    slide: Slide,
    behind: Behind,
    /// What the settings looked like when the page opened, with the size and the colour of them.
    /// They are shown until the picture hides them, as nothing in them can be used any more.
    list: Still,
    look: (Vec2, Color32),
    asked: u64,
    /// Where the keyboard was, for the way back.
    back: Option<Id>,
    focus: bool,
}

impl Sheet {
    /// Ask for a picture of the window as it is now. `back` is what the keyboard was on.
    pub fn open(&mut self, ctx: &Context, back: Option<Id>) {
        self.back = back;
        self.focus = back.is_some();
        motion::dialog::turned(ctx);
        self.slide.open(ctx);
        self.list.clear();
        if matches!(self.behind, Behind::Closed) {
            // Otherwise the last page is still on its way out, and so is the picture.
            self.asked += 1;
            self.behind = Behind::Waiting(self.asked, 0);
            let which = egui::UserData::new(self.asked);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(which));
        }
        ctx.request_repaint();
    }

    /// Give the picture back when the page went away by itself.
    pub fn clear(&mut self) {
        self.slide.clear();
        self.behind = Behind::Closed;
        self.list.clear();
        self.back = None;
    }

    /// Another page takes its place, or with `back` the one from before.
    pub fn turn(&mut self, ctx: &Context, back: bool) {
        motion::dialog::turned(ctx);
        self.slide.turn(ctx, back);
        self.focus = self.back.is_some();
    }

    /// The settings can be used at once. What the page looked like slides away over them.
    pub fn close(&mut self, ctx: &Context) {
        motion::dialog::turned(ctx);
        self.slide.close(ctx);
        self.list.clear();
        if let Some(back) = self.back.take() {
            ctx.memory_mut(|memory| memory.request_focus(back));
        }
        ctx.request_repaint();
    }

    /// Whether a page was opened and not closed again.
    pub fn is_open(&self) -> bool {
        self.slide.is_open()
    }

    /// Remember what the settings look like. They were painted since `from`, and a page of them
    /// opens in the next frame.
    pub fn keep(&mut self, ui: &Ui, from: usize, bounds: Rect) {
        if !matches!(self.behind, Behind::Closed) {
            self.list.take(ui, from);
            self.look = (bounds.size(), colors().canvas);
            ui.ctx().request_repaint();
        }
    }

    /// Whether the page is shown now. `bounds` is the settings window.
    pub fn ready(&mut self, ctx: &Context, bounds: Rect) -> bool {
        // It waits for the settings to be painted once.
        let waits = self.list.is_empty() && self.slide.waits();
        if matches!(self.behind, Behind::Closed) || waits {
            return false;
        }
        self.step(ctx);
        let since = self.slide.since(ctx);
        let rest = Move::new(ctx, (COME - since).max(0.));
        match &mut self.behind {
            Behind::Closed => {}
            Behind::Waiting(asked, frames) => {
                *frames += 1;
                let picture = ctx.input(|i| {
                    i.events.iter().find_map(|event| match event {
                        egui::Event::Screenshot {
                            user_data, image, ..
                        } => {
                            let which = user_data.data.as_ref()?.downcast_ref::<u64>()?;
                            (which == asked).then(|| image.clone())
                        }
                        _ => None,
                    })
                });
                if let Some(picture) = picture {
                    let screen = ctx.content_rect().size();
                    self.behind = match blurred(&picture, screen, bounds) {
                        Some(picture) => Behind::Picture(
                            ctx.load_texture("settings", picture, egui::TextureOptions::LINEAR),
                            self.look.0,
                            self.look.1,
                            rest,
                        ),
                        None => Behind::Plain(rest),
                    };
                } else if since > PATIENCE.0 && *frames > PATIENCE.1 {
                    self.behind = Behind::Plain(rest);
                } else {
                    ctx.request_repaint();
                }
            }
            // It would show another size or other colours than the window has now.
            Behind::Picture(_, size, canvas, _)
                if (*size - bounds.size()).length() > 1. || *canvas != colors().canvas =>
            {
                self.behind = Behind::Plain(Move::resting(1.));
            }
            Behind::Plain(_) | Behind::Picture(..) => {}
        }
        if !self.stands(ctx) {
            self.list.clear();
        }
        true
    }

    fn step(&mut self, ctx: &Context) {
        if !self.slide.step(ctx) {
            self.clear();
        }
    }

    /// Whether the page is still on its way, or the picture is.
    fn stands(&self, ctx: &Context) -> bool {
        self.slide.moving(ctx) || matches!(self.behind, Behind::Waiting(..))
    }

    /// Stand in for the settings, which then have to be neither drawn nor used.
    pub fn instead(&self, ui: &Ui, bounds: Rect) -> bool {
        let ctx = ui.ctx();
        let hidden = self.veil(ctx)[0] >= 1.;
        let same = self.look == (bounds.size(), colors().canvas);
        if !hidden && self.stands(ctx) && same && !self.list.is_empty() {
            // Afterwards they are drawn as something that is off.
            let off = lerp(1. ..=ui.visuals().disabled_alpha(), self.veil(ctx)[1]);
            self.list.paint(ui, off);
            return true;
        }
        hidden
    }

    /// How much of the picture is there, and how much of the stronger dimming without one.
    fn veil(&self, ctx: &Context) -> [f32; 2] {
        let shown = self.slide.shown(ctx);
        match &self.behind {
            Behind::Closed | Behind::Waiting(..) => [0.; 2],
            Behind::Plain(more) => [0., more.at(ctx) * shown],
            Behind::Picture(.., more) => [more.at(ctx) * shown, 0.],
        }
    }

    /// Hide the settings behind the page as far as it has come.
    fn hide(&self, ui: &Ui, bounds: Rect) {
        let [picture, more] = self.veil(ui.ctx());
        if let Behind::Picture(texture, ..) = &self.behind
            && picture > 0.
        {
            let all = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
            let ink = Color32::WHITE.gamma_multiply(picture);
            let shape = egui::epaint::RectShape::filled(bounds, 8., ink);
            ui.painter().add(shape.with_texture(texture.id(), all));
        }
        let [soft, strong] = if colors().light {
            [45., 150.]
        } else {
            [110., 205.]
        };
        let dim = self.slide.shown(ui.ctx()) * lerp(soft..=strong, more);
        ui.painter()
            .rect_filled(bounds, 8., Color32::from_black_alpha(dim as u8));
    }

    /// Draw what is left of a page over the settings after it was closed.
    pub fn leave(&mut self, ui: &mut Ui, bounds: Rect) {
        if matches!(self.behind, Behind::Closed) {
            return;
        }
        // One that opened again just now goes on with its next frame.
        if !self.slide.waits() {
            self.step(ui.ctx());
        }
        if self.slide.shown(ui.ctx()) > 0. {
            self.hide(ui, bounds);
            self.slide.leave(ui, [bounds, bounds.shrink(MARGIN)]);
        }
    }

    /// Draw the page, and say whether the user is done with it. `body` gets the room below the
    /// title and what is over the whole page.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        bounds: Rect,
        name: &str,
        body: impl FnOnce(&mut Ui),
    ) -> bool {
        let c = colors();
        self.hide(ui, bounds);
        let id = Id::new("settings sheet");
        // Neither of them is a stop for the keyboard.
        let beside = ui.interact(bounds, id.with("beside"), Sense::CLICK);
        // A menu or a question on the page has Escape first.
        let menu = egui::Popup::is_any_open(ui.ctx());
        let focus = std::mem::take(&mut self.focus);
        let inner = |area: Rect| {
            let side = ((area.width() - 860.) / 2.).max(20.);
            area.shrink2(vec2(side, 14.))
        };
        let around = |ui: &mut Ui, area: Rect| {
            ui.interact(area, id.with("page"), Sense::CLICK);
            ui.painter()
                .add(ui.style().visuals.window_shadow.as_shape(area, 10.));
            ui.painter().rect(
                area,
                10.,
                c.canvas,
                Stroke::new(1_f32, c.border),
                egui::StrokeKind::Inside,
            );
            let slot = Rect::from_min_size(
                inner(area).right_top() - vec2(30., 0.),
                egui::Vec2::splat(30.),
            );
            let close = ui
                .scope_builder(UiBuilder::new().max_rect(slot), |ui| {
                    Icon::Close.button(ui, 30., false, "Back to settings")
                })
                .inner;
            if focus {
                close.request_focus();
            }
            close.clicked()
        };
        let content = |ui: &mut Ui, area: Rect| {
            let inner = inner(area);
            let head = Rect::from_min_size(inner.min, vec2(inner.width() - 38., 30.));
            let font = egui::FontId::new(18., bold());
            chrome::line(ui.painter(), head, name, font, c.fg);
            let rest = inner.with_min_y(head.bottom() + 2.);
            ui.scope_builder(UiBuilder::new().max_rect(rest), body);
        };
        let builder = UiBuilder::new().max_rect(bounds).id(id);
        let areas = [bounds, bounds.shrink(MARGIN)];
        // The window behind it does not grow with what is on its way.
        let mut over = ui.new_child(builder);
        let closed = self.slide.page(&mut over, areas, around, content);
        let escape = |i: &mut egui::InputState| i.consume_key(egui::Modifiers::NONE, Key::Escape);
        beside.clicked() || closed || !menu && ui.input_mut(escape)
    }
}

/// A small and blurred copy of a part of the window. A few samples of each cell are enough.
fn blurred(window: &ColorImage, screen: Vec2, part: Rect) -> Option<ColorImage> {
    let [wide, high] = window.size;
    let scale = wide as f32 / screen.x;
    let same = (high as f32 - screen.y * scale).abs() < 2. * scale.max(1.);
    let size = [part.width(), part.height()].map(|side| (side / CELL).round() as usize);
    if !same || scale < 0.1 || size.contains(&0) || window.pixels.len() < wide * high {
        return None;
    }
    // The pixels to look at on one line, four for each cell.
    let at = |from: f32, cells: usize, end: usize| -> Vec<usize> {
        let points = (0..cells * 4).map(|n| from + (n as f32 + 0.5) * CELL / 4.);
        let pixels = points.map(|point| ((point * scale) as usize).min(end - 1));
        pixels.collect()
    };
    let (across, down) = (
        at(part.left(), size[0], wide),
        at(part.top(), size[1], high),
    );
    let mut cells = vec![[0_f32; 3]; size[0] * size[1]];
    for (line, rows) in cells.chunks_exact_mut(size[0]).zip(down.as_chunks::<4>().0) {
        for row in rows {
            let row = &window.pixels[row * wide..][..wide];
            for (cell, places) in line.iter_mut().zip(across.as_chunks::<4>().0) {
                for place in places {
                    let [r, g, b, _] = row[*place].to_array();
                    for (sum, value) in cell.iter_mut().zip([r, g, b]) {
                        *sum += f32::from(value) / 16.;
                    }
                }
            }
        }
    }
    // Three rounds of a plain average look like a soft lens.
    for _ in 0..3 {
        cells = average(&cells, size[0]);
        cells = average(&cells, size[1]);
    }
    let pixels = cells.iter().map(|cell| {
        let [r, g, b] = cell.map(|value| value.round() as u8);
        Color32::from_rgb(r, g, b)
    });
    Some(ColorImage::new(size, pixels.collect()))
}

/// Each cell becomes the average of the five around it on its line. Lines and columns change
/// places, so that a second round goes over the columns and puts them back.
fn average(cells: &[[f32; 3]], wide: usize) -> Vec<[f32; 3]> {
    let high = cells.len() / wide;
    let mut out = vec![[0.; 3]; cells.len()];
    for (y, line) in cells.chunks_exact(wide).enumerate() {
        // Two before the first one, which counts again beyond the end.
        let near = |x: usize| line[x.saturating_sub(2).min(wide - 1)];
        let mut sum = [0.; 3];
        for x in 0..5 {
            sum = std::array::from_fn(|i| sum[i] + near(x)[i]);
        }
        for x in 0..wide {
            out[x * high + y] = sum.map(|sum| sum / 5.);
            let (next, last) = (near(x + 5), near(x));
            sum = std::array::from_fn(|i| sum[i] + next[i] - last[i]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_small_soft_and_only_of_the_settings() {
        // White on the left of the window and black on the right, in twice the points.
        let [wide, high] = [1200, 800];
        let ink = |x: usize| [Color32::WHITE, Color32::BLACK][usize::from(x >= 600)];
        let pixels = (0..wide * high).map(|i| ink(i % wide)).collect();
        let window = ColorImage::new([wide, high], pixels);
        let screen = vec2(600., 400.);
        let part = Rect::from_min_max(egui::pos2(150., 100.), egui::pos2(450., 310.));
        let picture = blurred(&window, screen, part).unwrap();
        assert_eq!(picture.size, [100, 70]);
        let row: Vec<_> = (0..100).map(|x| picture[(x, 35)].r()).collect();
        assert!(row[0] == 255 && row[99] == 0 && row.is_sorted_by(|a, b| a >= b));
        assert!((100..156).contains(&row[50]), "{}", row[50]);
        // A picture of another size is of another moment.
        assert!(blurred(&window, vec2(600., 500.), part).is_none());
    }
}
