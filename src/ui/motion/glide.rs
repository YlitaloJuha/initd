//! The pointer of an agent on its way over a page, and the ring of its click.
//! A place is a part of the page's width and height, so it holds when the
//! panel changes its size.
use super::*;
use egui::Pos2;

/// How long the way to a control takes.
const WAY: f64 = 0.2;
/// How long the ring of a click shows.
const RING: f64 = 0.35;
/// The bar with the agent's name is above the page, so a pointer comes from there.
const START: Pos2 = egui::pos2(0.5, 0.);

pub(in crate::ui) struct Glide {
    from: Pos2,
    to: Pos2,
    since: f64,
    pressed: Option<f64>,
}
impl Glide {
    pub(in crate::ui) fn new() -> Self {
        Self {
            from: START,
            to: START,
            since: f64::NEG_INFINITY,
            pressed: None,
        }
    }
    fn way(&self, ctx: &Context) -> f64 {
        if on(ctx) {
            (ctx.input(|i| i.time) - self.since) / WAY
        } else {
            1.
        }
    }
    fn place(&self, ctx: &Context) -> Pos2 {
        // A part this small is no longer a pixel, and the end is exact.
        let way = self.way(ctx);
        if way >= 1. {
            self.to
        } else {
            self.from.lerp(self.to, ease_out(way as f32))
        }
    }
    /// Sets out from wherever it is now.
    pub(in crate::ui) fn go(&mut self, ctx: &Context, to: Pos2) {
        self.from = self.place(ctx);
        self.to = to;
        self.pressed = None;
        self.since = ctx.input(|i| i.time);
        ctx.request_repaint();
    }
    pub(in crate::ui) fn arrived(&self, ctx: &Context) -> bool {
        self.way(ctx) >= 1.
    }
    pub(in crate::ui) fn press(&mut self, ctx: &Context) {
        self.pressed = Some(ctx.input(|i| i.time));
        ctx.request_repaint();
    }
    /// Where it is, and how far the ring of a click has come. It asks for
    /// frames only while one of them moves.
    pub(in crate::ui) fn show(&mut self, ctx: &Context) -> (Pos2, Option<f32>) {
        let now = ctx.input(|i| i.time);
        self.pressed = self.pressed.filter(|at| now - at < RING);
        let ring = self.pressed.map(|at| {
            if on(ctx) {
                ctx.request_repaint();
                ease_out(((now - at) / RING) as f32)
            } else {
                // It stands still, and goes in one step.
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(RING - (now - at)));
                0.5
            }
        });
        if !self.arrived(ctx) {
            ctx.request_repaint();
        }
        (self.place(ctx), ring)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Runs one frame at this time. Whether it asked for another one at once.
    fn frame(ctx: &Context, time: f64, act: impl FnMut(&Context)) -> Duration {
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let out = ctx.run(input, act);
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }
    fn rested() -> Context {
        let ctx = Context::default();
        // The first frames of a context always ask for more.
        for n in 0..4 {
            frame(&ctx, f64::from(n) * 0.01, |_| {});
        }
        ctx
    }

    #[test]
    fn it_goes_the_whole_way_and_then_asks_for_nothing() {
        let ctx = rested();
        let mut glide = Glide::new();
        let to = egui::pos2(0.25, 0.75);
        frame(&ctx, 1., |ctx| {
            assert!(glide.arrived(ctx));
            glide.go(ctx, to);
        });
        let mut before = START;
        for time in [1.05, 1.1, 1.15] {
            let wait = frame(&ctx, time, |ctx| {
                let (at, ring) = glide.show(ctx);
                assert!(!glide.arrived(ctx) && ring.is_none());
                assert!(at.x < before.x && at.y > before.y && at.x > to.x);
                before = at;
            });
            assert_eq!(wait, Duration::ZERO);
        }
        // Another control on the way starts from where it is.
        frame(&ctx, 1.15, |ctx| {
            glide.go(ctx, START);
            assert_eq!(glide.show(ctx).0, before);
            glide.go(ctx, to);
        });
        frame(&ctx, 1.36, |ctx| assert_eq!(glide.show(ctx), (to, None)));
        for time in [1.4, 2.] {
            let wait = frame(&ctx, time, |ctx| assert_eq!(glide.show(ctx), (to, None)));
            assert!(wait > Duration::from_secs(60), "{wait:?}");
        }
        frame(&ctx, 3., |ctx| glide.press(ctx));
        let mut before = 0.;
        for time in [3.1, 3.2, 3.3] {
            let wait = frame(&ctx, time, |ctx| {
                let ring = glide.show(ctx).1.unwrap();
                assert!(ring > before && ring < 1.);
                before = ring;
            });
            assert_eq!(wait, Duration::ZERO);
        }
        frame(&ctx, 3.4, |ctx| assert_eq!(glide.show(ctx).1, None));
        let wait = frame(&ctx, 3.5, |ctx| assert_eq!(glide.show(ctx).1, None));
        assert!(wait > Duration::from_secs(60));
    }

    #[test]
    fn under_reduce_motion_it_is_there_at_once() {
        let ctx = rested();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut glide = Glide::new();
        let to = egui::pos2(0.9, 0.1);
        frame(&ctx, 1., |ctx| {
            glide.go(ctx, to);
            assert!(glide.arrived(ctx));
            assert_eq!(glide.show(ctx), (to, None));
        });
        frame(&ctx, 2., |ctx| glide.press(ctx));
        frame(&ctx, 2.01, |ctx| assert_eq!(glide.show(ctx).1, Some(0.5)));
        // The ring does not grow. It goes with one more frame.
        for time in [2.02, 2.2] {
            let wait = frame(&ctx, time, |ctx| assert_eq!(glide.show(ctx).1, Some(0.5)));
            assert!(wait > Duration::from_millis(100), "{wait:?}");
        }
        frame(&ctx, 2.4, |ctx| assert_eq!(glide.show(ctx).1, None));
    }
}
