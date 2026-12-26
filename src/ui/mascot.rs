//! Flick's chat sprites. Each sheet has five rows of ten 80 ms frames.
use super::*;
use egui::{ColorImage, Id, Rect, TextureHandle, TextureOptions, pos2, vec2};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Pose {
    Wave,
    Idle,
    Code,
    Sleep,
}

impl Pose {
    fn sheet(self, ctx: &Context) -> TextureHandle {
        let id = Id::new(("Flick texture", self));
        let detail = colors().detail;
        if let Some((cached, texture)) = ctx.data(|d| d.get_temp::<(Color32, TextureHandle)>(id))
            && cached == detail
        {
            return texture;
        }
        let bytes: &[u8] = match self {
            Self::Wave => include_bytes!("../../assets/flick/wave.png"),
            Self::Idle => include_bytes!("../../assets/flick/idle.png"),
            Self::Code => include_bytes!("../../assets/flick/code.png"),
            Self::Sleep => include_bytes!("../../assets/flick/sleep.png"),
        };
        let png = image::load_from_memory(bytes)
            .expect("Flick sprite sheet")
            .into_rgba8();
        let size = [png.width() as usize, png.height() as usize];
        // Recolor only the two tail inks in the original sprite sheets.
        let image = ColorImage::new(
            size,
            png.pixels()
                .map(|p| {
                    use image::Pixel;
                    let [r, g, b, alpha] = p.0;
                    let color = match [r, g, b] {
                        [17, 102, 255] => detail,
                        [56, 134, 255] => theme::mix(detail, Color32::WHITE, 0.22),
                        _ => Color32::from_gray(p.to_luma().0[0]),
                    };
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
                })
                .collect(),
        );
        let texture = ctx.load_texture("Flick", image, TextureOptions::NEAREST);
        ctx.data_mut(|d| d.insert_temp(id, (detail, texture.clone())));
        texture
    }

    pub(super) fn paint(self, ui: &Ui, slot: Rect, seconds: f64) {
        if !ui.is_rect_visible(slot) {
            return;
        }
        let frame = if motion::on(ui.ctx()) && ui.input(|i| i.focused) {
            let ticks = seconds / 0.08;
            // egui wakes one frame early, which would draw the old pose again.
            let early = ui.input(|i| i.predicted_dt) as f64;
            let wait = (1. - ticks.fract()) * 0.08 + early;
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(wait));
            ticks as usize % 50
        } else {
            0
        };
        self.picture(ui, slot, frame);
    }

    /// The first picture, beside something that moves.
    pub(super) fn still(self, ui: &Ui, slot: Rect) {
        if ui.is_rect_visible(slot) {
            self.picture(ui, slot, 0);
        }
    }

    fn picture(self, ui: &Ui, slot: Rect, frame: usize) {
        let origin = pos2((frame % 10) as f32 / 10., (frame / 10) as f32 / 5.);
        let uv = Rect::from_min_size(origin, vec2(0.1, 0.2));
        // A whole number of physical pixels per texel at fractional display scales.
        let ppp = ui.ctx().pixels_per_point();
        let scale = (slot.width() * ppp / 48.).floor().max(1.);
        let size = vec2(48., if self == Self::Sleep { 24. } else { 48. }) * (scale / ppp);
        let min = slot.center() - size * 0.5;
        let snap = |v: f32| (v * ppp).round() / ppp;
        let rect = Rect::from_min_size(pos2(snap(min.x), snap(min.y)), size);
        ui.painter()
            .image(self.sheet(ui.ctx()).id(), rect, uv, Color32::WHITE);
    }
}

pub(super) fn welcome(ui: &mut Ui, session: &str) {
    welcome_sized(ui, session, 96.);
}

pub(super) fn welcome_sized(ui: &mut Ui, session: &str, side: f32) {
    let now = ui.input(|i| i.time);
    let id = Id::new(("Flick greeting", session));
    let start = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    let elapsed = now - start;
    let pose = if elapsed < 4. && motion::on(ui.ctx()) {
        Pose::Wave
    } else {
        Pose::Idle
    };
    let (slot, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Image, true, "Flick, the initd fox")
    });
    pose.paint(ui, slot, elapsed);
}

impl App {
    // Only use empty space. The mascot must never change the scroll range
    // or cover a reply, a pending request, or the jump-to-latest button.
    pub(super) fn resting_flick(&self, ui: &Ui, column: Rect, spare: f32) {
        let session = self.desk.session();
        if (self.sidebar && self.tab == Tab::Agents)
            || spare < 120.
            || column.width() < 150.
            || !self.notice.is_empty()
            || !self.jobs.is_empty()
            || !self.background_jobs.is_empty()
            || self.learning.running()
            || !session.queue.is_empty()
            || !session.draft.text.is_empty()
            || !session.draft.images.is_empty()
            || !session
                .history
                .last()
                .is_some_and(|e| !e.input && !e.failed && e.author != "initd")
        {
            return;
        }
        let center = column.center_bottom() - vec2(0., 64.);
        Pose::Sleep.paint(
            ui,
            Rect::from_center_size(center, vec2(144., 72.)),
            ui.input(|i| i.time),
        );
        ui.painter().text(
            center + vec2(0., 38.),
            egui::Align2::CENTER_TOP,
            "No agents running",
            egui::FontId::proportional(12.),
            colors().muted,
        );
    }
}
