//! The lively look of a slider: it heats up. The fill goes from a quiet slate over gold to a red
//! glow, and once the level is high, light runs through it and sparks rise from it. All of it
//! follows the handle, so it changes while that is dragged. Under Reduce motion it stands still.
use super::*;

pub(super) const RAIL: f32 = 16.;
pub(super) const HANDLE: f32 = 10.;

const SPARKS: usize = 18;
/// How far a spark gets above the rail.
const RISE: f32 = 13.;
/// About thirty pictures a second are enough for something that drifts.
const FRAME: f64 = 1. / 30.;
const COLORS: [Color32; 5] = [
    Color32::from_rgb(128, 134, 146),
    Color32::from_rgb(214, 170, 92),
    Color32::from_rgb(246, 172, 48),
    Color32::from_rgb(250, 118, 40),
    Color32::from_rgb(240, 62, 56),
];
/// The light in the fill, and a spark that has just left it.
const HOT: Color32 = Color32::from_rgb(255, 232, 170);

fn tone(part: f32) -> Color32 {
    let at = part.clamp(0., 1.) * (COLORS.len() - 1) as f32;
    let from = (at as usize).min(COLORS.len() - 2);
    mix(COLORS[from], COLORS[from + 1], at - from as f32)
}

/// How much of the show there is: none in the lower half, all of it at the end.
fn strength(part: f32) -> f32 {
    ((part - 0.5) * 2.).clamp(0., 1.)
}

/// The same color for the name of the level, readable on a panel.
pub(in crate::ui) fn ink(part: f32) -> Color32 {
    let c = colors();
    let bright = mix(tone(part), c.fg, if c.light { 0.45 } else { 0.25 });
    // Without a color of its own until there is something to say.
    mix(c.fg, bright, (part * 2.).clamp(0., 1.))
}

/// Seconds, for as long as something moves. It asks for the next picture.
fn clock(p: &egui::Painter) -> f64 {
    let ctx = p.ctx();
    if !on(ctx) || !ctx.input(|i| i.focused) || !p.is_visible() {
        return 0.;
    }
    ctx.request_repaint_after(Duration::from_secs_f64(FRAME));
    ctx.input(|i| i.time)
}

/// From 0 up to 1 and back, once in every turn.
fn swing(turn: f64) -> f32 {
    let at = turn.rem_euclid(1.) as f32;
    let up = 1. - (2. * at - 1.).abs();
    up * up * (3. - 2. * up)
}

pub(super) fn fill(p: &egui::Painter, rail: Rect, part: f32) {
    let show = strength(part);
    let radius = rail.height() / 2.;
    let (from, to) = (tone(part * 0.3), tone(part));
    if show > 0. {
        let halo = rail.expand(3.);
        p.rect_filled(halo, radius + 3., to.gamma_multiply(0.16 * show));
    }
    // A round start, then the colors in between. The handle covers the other end.
    let start = pos2((rail.left() + radius).min(rail.right()), rail.center().y);
    p.circle_filled(start, radius, from);
    let body = rail.with_min_x(start.x);
    if body.width() <= 0. {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let time = if show > 0. { clock(p) } else { 0. };
    let steps = if show > 0. { 48 } else { 8 };
    for n in 0..=steps {
        let at = n as f32 / steps as f32;
        let x = egui::lerp(body.x_range(), at);
        // Two waves of different length never look the same twice.
        let long = swing(f64::from(at) * 1.6 - time * 0.55);
        let short = swing(f64::from(at) * 3.7 - time * 0.9);
        let light = show * at.sqrt() * (0.4 * long * long + 0.2 * long * short);
        let color = mix(tone(part * egui::lerp(0.3..=1., at)), HOT, light);
        mesh.colored_vertex(pos2(x, body.top()), color);
        mesh.colored_vertex(pos2(x, body.bottom()), color);
        if n > 0 {
            let i = 2 * n;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    p.add(mesh);
    if show > 0. {
        sparks(p, rail, part, show, time);
    }
}

/// They leave the hot end of the fill, sway and burn out on their way up.
fn sparks(p: &egui::Painter, rail: Rect, part: f32, show: f32, time: f64) {
    for n in 0..SPARKS {
        // One after another joins in as the level goes up.
        let there = (show * SPARKS as f32 - n as f32).clamp(0., 1.);
        if there <= 0. {
            break;
        }
        // Spread evenly, but without a pattern to see.
        let own = |step: f64| (n as f64 * step).fract();
        let (a, b, c) = (own(0.618_034), own(0.754_878), own(0.569_84));
        let life = (a + time * (0.45 + 0.35 * b)).fract() as f32;
        let start = 0.25 + 0.75 * (c as f32).sqrt();
        let sway = 5. * (swing(b + time * 0.4) - 0.5) * life;
        let center = pos2(
            rail.left() + start * rail.width() + sway,
            rail.top() + 3. - (RISE + 3.) * life,
        );
        // They glow up while still in front of the fill.
        let light = there * (life * 8.).min(1.) * (1. - life);
        let color = mix(HOT, tone(part), life).gamma_multiply(light);
        p.circle_filled(center, 0.7 + 1.1 * (1. - life), color);
    }
}

pub(super) fn handle(p: &egui::Painter, center: egui::Pos2, radius: f32, part: f32, light: bool) {
    let (show, tone) = (strength(part), tone(part));
    if show > 0. {
        let time = clock(p);
        // It flickers a little, as a fire does.
        let pulse = 0.65 * swing(time * 0.7) + 0.35 * swing(time * 1.9);
        let halo = radius + 3. + 2. * pulse;
        p.circle_filled(center, halo, tone.gamma_multiply(0.3 * show));
    }
    p.circle_filled(center, radius + 1.5, Color32::from_black_alpha(50));
    p.add(CircleShape {
        center,
        radius,
        fill: Color32::WHITE,
        stroke: if light {
            Stroke::new(1.5_f32, tone)
        } else {
            Stroke::NONE
        },
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first circles and the wait after a frame at `time`.
    fn run(ctx: &Context, time: f64, part: f32) -> (usize, Vec<egui::Pos2>, Duration) {
        let input = egui::RawInput {
            time: Some(time),
            focused: true,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            fill(
                &p,
                Rect::from_min_size(pos2(20., 30.), vec2(150., RAIL)),
                part,
            );
        });
        let small = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.radius < 2. => Some(c.center),
            _ => None,
        });
        let small: Vec<_> = small.collect();
        let wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        (small.len(), small, wait)
    }

    #[test]
    fn only_a_high_level_has_sparks_and_asks_for_frames() {
        let ctx = Context::default();
        for n in 0..3 {
            run(&ctx, f64::from(n) * 0.01, 0.);
        }
        let mut before = 0;
        for (part, some) in [
            (0., false),
            (0.25, false),
            (0.5, false),
            (0.75, true),
            (1., true),
        ] {
            let (sparks, _, wait) = run(&ctx, 1., part);
            assert_eq!(sparks > before, some, "{part}");
            assert_eq!(wait < Duration::from_millis(100), some, "{part}");
            before = sparks;
        }
        let (_, one, _) = run(&ctx, 2., 1.);
        let (_, two, _) = run(&ctx, 3., 1.);
        assert_ne!(one, two);
        // They stay close to the rail.
        let rail = Rect::from_min_size(pos2(20., 30.), vec2(150., RAIL));
        let near = rail.expand2(vec2(3., 0.)).with_min_y(rail.top() - RISE);
        assert!(one.iter().chain(&two).all(|at| near.contains(*at)));

        ctx.style_mut(|style| style.animation_time = 0.);
        run(&ctx, 4., 1.);
        let (still, one, wait) = run(&ctx, 5., 1.);
        assert!(still > 0 && wait > Duration::from_secs(1));
        assert_eq!(one, run(&ctx, 6., 1.).1);
    }

    #[test]
    fn the_color_changes_with_every_level() {
        let tones: Vec<_> = (0..=20).map(|n| tone(n as f32 / 20.)).collect();
        assert!(tones.windows(2).all(|two| two[0] != two[1]));
        assert_eq!((tones[0], tones[20]), (COLORS[0], COLORS[4]));
    }
}
