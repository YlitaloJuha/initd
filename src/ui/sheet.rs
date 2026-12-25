//! A page over the settings window. Behind it stands a still picture of the settings, blurred
//! once when the page opens, so that it costs nothing while the page is there.
use super::*;
use egui::{ColorImage, Id, Rect, Sense, TextureHandle, UiBuilder, Vec2, vec2};

/// How much of the settings stays in view around the page.
const MARGIN: f32 = 22.;
/// Points of the window in one pixel of the picture.
const CELL: f32 = 3.;
/// The picture comes a few frames after it was asked for, and with a slow renderer maybe never.
const PATIENCE: f64 = 0.25;

#[derive(Default)]
enum Behind {
    #[default]
    Closed,
    /// Since when, and for which picture.
    Waiting(f64, u64),
    /// Without a picture, the settings are only dimmed.
    Plain,
    /// With the size and the colour of the window when it was taken.
    Picture(TextureHandle, Vec2, Color32),
}

#[derive(Default)]
pub(super) struct Sheet {
    behind: Behind,
    asked: u64,
    /// Where the keyboard was, for the way back.
    back: Option<Id>,
    focus: bool,
}

impl Sheet {
    /// Ask for a picture of the window as it is now. `back` is what the keyboard was on.
    pub fn open(&mut self, ctx: &Context, back: Option<Id>) {
        self.asked += 1;
        self.behind = Behind::Waiting(ctx.input(|i| i.time), self.asked);
        self.back = back;
        self.focus = back.is_some();
        let which = egui::UserData::new(self.asked);
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(which));
        ctx.request_repaint();
    }

    /// Give the picture back when the page went away by itself.
    pub fn clear(&mut self) {
        self.behind = Behind::Closed;
        self.back = None;
    }

    /// Another page takes its place.
    pub fn turn(&mut self) {
        self.focus = self.back.is_some();
    }

    pub fn close(&mut self, ctx: &Context) {
        self.behind = Behind::Closed;
        if let Some(back) = self.back.take() {
            ctx.memory_mut(|memory| memory.request_focus(back));
        }
    }

    /// Whether the page is shown now. `bounds` is the settings window.
    pub fn ready(&mut self, ctx: &Context, bounds: Rect) -> bool {
        match &self.behind {
            Behind::Closed => return false,
            Behind::Waiting(since, asked) => {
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
                            bounds.size(),
                            colors().canvas,
                        ),
                        None => Behind::Plain,
                    };
                } else if ctx.input(|i| i.time) - since > PATIENCE {
                    self.behind = Behind::Plain;
                } else {
                    ctx.request_repaint();
                    return false;
                }
            }
            // It would show another size or other colours than the window has now.
            Behind::Picture(_, size, canvas)
                if (*size - bounds.size()).length() > 1. || *canvas != colors().canvas =>
            {
                self.behind = Behind::Plain;
            }
            Behind::Plain | Behind::Picture(..) => {}
        }
        true
    }

    /// Draw the picture, if there is one. Otherwise the settings have to be drawn.
    pub fn picture(&self, ui: &Ui, bounds: Rect) -> bool {
        let Behind::Picture(texture, ..) = &self.behind else {
            return false;
        };
        let all = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
        let shape = egui::epaint::RectShape::filled(bounds, 8., Color32::WHITE);
        ui.painter().add(shape.with_texture(texture.id(), all));
        true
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
        let dim = match (&self.behind, c.light) {
            (Behind::Picture(..), false) => 110,
            (Behind::Picture(..), true) => 45,
            (_, false) => 205,
            (_, true) => 150,
        };
        ui.painter()
            .rect_filled(bounds, 8., Color32::from_black_alpha(dim));
        let id = Id::new("settings sheet");
        // Neither of them is a stop for the keyboard.
        let beside = ui.interact(bounds, id.with("beside"), Sense::CLICK);
        let area = bounds.shrink(MARGIN);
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
        let side = ((area.width() - 860.) / 2.).max(20.);
        let inner = area.shrink2(vec2(side, 14.));
        let mut done = beside.clicked();
        // A menu or a question on the page has Escape first.
        let menu = egui::Popup::is_any_open(ui.ctx());
        let builder = UiBuilder::new().max_rect(inner).id(id);
        ui.scope_builder(builder, |ui| {
            ui.set_clip_rect(area.intersect(ui.clip_rect()));
            let head = Rect::from_min_size(inner.min, vec2(inner.width(), 30.));
            chrome::line(
                ui.painter(),
                head.with_max_x(head.right() - 38.),
                name,
                egui::FontId::new(18., bold()),
                c.fg,
            );
            let slot = Rect::from_min_max(egui::pos2(head.right() - 30., head.top()), head.max);
            let close = ui
                .scope_builder(UiBuilder::new().max_rect(slot), |ui| {
                    Icon::Close.button(ui, 30., false, "Back to settings")
                })
                .inner;
            if std::mem::take(&mut self.focus) {
                close.request_focus();
            }
            done |= close.clicked();
            let rest = inner.with_min_y(head.bottom() + 2.);
            ui.scope_builder(UiBuilder::new().max_rect(rest), body);
        });
        let escape = |i: &mut egui::InputState| i.consume_key(egui::Modifiers::NONE, Key::Escape);
        done || !menu && ui.input_mut(escape)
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
    let mut cells = Vec::with_capacity(size[0] * size[1]);
    let at = |from: f32, cell: usize, n: usize, end: usize| {
        let point = from + (cell as f32 + (n as f32 + 0.5) / 4.) * CELL;
        ((point * scale) as usize).min(end - 1)
    };
    for y in 0..size[1] {
        for x in 0..size[0] {
            let mut sum = [0_f32; 3];
            for down in 0..4 {
                let row = at(part.top(), y, down, high) * wide;
                for right in 0..4 {
                    let pixel = window.pixels[row + at(part.left(), x, right, wide)];
                    for (sum, value) in sum.iter_mut().zip([pixel.r(), pixel.g(), pixel.b()]) {
                        *sum += value as f32 / 16.;
                    }
                }
            }
            cells.push(sum);
        }
    }
    // Three rounds of a plain average look like a soft lens.
    for _ in 0..3 {
        cells = average(&cells, size, 1, size[0]);
        cells = average(&cells, size, size[0], size[1]);
    }
    let pixels = cells.iter().map(|cell| {
        let [r, g, b] = cell.map(|value| value.round() as u8);
        Color32::from_rgb(r, g, b)
    });
    Some(ColorImage::new(size, pixels.collect()))
}

/// Each cell becomes the average of the five around it on its line, `step` apart.
fn average(cells: &[[f32; 3]], size: [usize; 2], step: usize, length: usize) -> Vec<[f32; 3]> {
    (0..cells.len())
        .map(|i| {
            let place = if step == 1 { i % size[0] } else { i / size[0] };
            let start = i - place * step;
            let mut sum = [0.; 3];
            for near in 0..5 {
                let other = (place + near).saturating_sub(2).min(length - 1);
                let cell = cells[start + other * step];
                for (sum, value) in sum.iter_mut().zip(cell) {
                    *sum += value / 5.;
                }
            }
            sum
        })
        .collect()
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
