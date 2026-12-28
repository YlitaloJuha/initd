//! The sign that something runs: a small grid of square dots that light up one
//! after another. The pattern says what runs, and means the same everywhere.
//!
//! It is drawn beside a text that says the same, which is what a screen reader
//! hears. Something with a known progress shows that instead.

use super::*;
use crate::engine::Doing;
use egui::{Painter, Pos2, Rect, Vec2, pos2};

/// Beside small text, such as in a tab.
pub(in crate::ui) const SMALL: f32 = 11.;
/// Beside ordinary text.
pub(in crate::ui) const SIZE: f32 = 15.;

/// Dots along each side.
const SIDE: u8 = 4;
/// Seconds between two pictures, so about eight a second.
const STEP: f64 = 0.12;
/// Every pattern starts over after a part of this many pictures.
const LOOP: u8 = 120;
/// Seconds before the sign shows. What is ready sooner never flashes it.
const DELAY: f64 = 0.3;
/// How long a button shows it after a click, however fast the work is.
const PRESSED: f64 = 0.6;
/// How much of its color a dot has that is not lit.
const DIM: f32 = 0.22;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::ui) enum Sign {
    /// An agent thinks or writes: a wave.
    Think,
    /// A command runs, or something is being changed: a circle.
    Work,
    /// Something is read, searched or checked: a diagonal.
    Load,
}

impl Sign {
    /// What a turn is doing. None while it waits for a person, stops or is stuck.
    pub(in crate::ui) fn of(job: &Job) -> Option<Self> {
        Some(match job.doing()? {
            Doing::Thinking => Self::Think,
            Doing::Reading => Self::Load,
            Doing::Running => Self::Work,
        })
    }

    /// How bright a dot is, from 0 to 1.
    fn light(self, step: u8, x: u8, y: u8) -> f32 {
        // The pictures since the light passed the dot at `place`.
        let since = |place: u8, length: u8| f32::from((step + length - place) % length);
        let last = SIDE - 1;
        let light = match self {
            Self::Think => {
                let turn = (f32::from(step % 12) + 1.5 * f32::from(x)) / 12.;
                let crest = 1.5 - 1.5 * (turn * std::f32::consts::TAU).cos();
                1. - 0.8 * (f32::from(y) - crest).abs()
            }
            Self::Work => match (x, y) {
                (_, 0) => 1. - since(x, 12) / 7.,
                (x, _) if x == last => 1. - since(last + y, 12) / 7.,
                (_, y) if y == last => 1. - since(3 * last - x, 12) / 7.,
                (0, _) => 1. - since(4 * last - y, 12) / 7.,
                _ => 0.,
            },
            Self::Load => 1. - since(x + y, 8) / 3.,
        };
        light.max(0.)
    }

    /// The picture that stands still, with the light in the middle of its way.
    fn still(self) -> u8 {
        match self {
            Self::Think => 1,
            Self::Work => 7,
            Self::Load => 4,
        }
    }
}

/// The side of a dot and the gap beside it, in whole device pixels.
fn measures(size: f32, zoom: f32) -> (f32, f32) {
    let side = (size * zoom).floor();
    let gap = (side / 14.).round().max(1.);
    let dots = f32::from(SIDE);
    // A dot of one pixel is lost between the others, so a small grid grows a pixel instead.
    (((side - gap * (dots - 1.)) / dots).floor().max(2.), gap)
}

/// The number of the picture to draw, for all that moves in steps while something runs. It asks for
/// the next one. None while it has to stand still.
pub(in crate::ui) fn step(ctx: &Context) -> Option<u64> {
    if !on(ctx) || !ctx.input(|i| i.focused) {
        return None;
    }
    // egui wakes one frame early, which would draw the old picture again,
    // and so would a wake that rounding puts just before the next one.
    let (time, early) = ctx.input(|i| (i.time, f64::from(i.predicted_dt)));
    let steps = time / STEP;
    let wait = (1. - steps.fract()) * STEP + 0.001 + early;
    ctx.request_repaint_after(Duration::from_secs_f64(wait));
    Some(steps as u64)
}

/// For something that has gone on for a while, such as the turn of an agent.
/// It asks for frames only while it can be seen in the window in front.
pub(in crate::ui) fn paint(p: &Painter, center: Pos2, size: f32, sign: Sign) {
    let slot = Rect::from_center_size(center, Vec2::splat(size));
    if !p.is_visible() || !p.clip_rect().intersects(slot) {
        return;
    }
    let step = step(p.ctx()).map_or(sign.still(), |n| (n % u64::from(LOOP)) as u8);
    let zoom = p.pixels_per_point();
    let (dot, gap) = measures(size, zoom);
    let side = f32::from(SIDE) * (dot + gap) - gap;
    let start = |middle: f32| (middle * zoom - side * 0.5).round();
    let (left, top) = (start(center.x), start(center.y));
    let ink = colors().accent;
    let mut grid = egui::Mesh::default();
    grid.reserve_vertices(4 * usize::from(SIDE * SIDE));
    grid.reserve_triangles(2 * usize::from(SIDE * SIDE));
    for y in 0..SIDE {
        for x in 0..SIDE {
            let at = |n: u8, start: f32| start + f32::from(n) * (dot + gap);
            let min = pos2(at(x, left), at(y, top));
            let cell = Rect::from_min_size(min, Vec2::splat(dot)) / zoom;
            let light = egui::lerp(DIM..=1., sign.light(step, x, y));
            grid.add_colored_rect(cell, ink.gamma_multiply(light));
        }
    }
    p.add(grid);
}

/// Like [`paint`], for something that may be ready at once. `id` names what is
/// waited for, and the time starts over once it was gone for a frame.
pub(in crate::ui) fn late(p: &Painter, id: Id, center: Pos2, size: f32, sign: Sign) {
    waited(p, id, center, size, sign);
}

/// The same. Returns whether it shows already.
fn waited(p: &Painter, id: Id, center: Pos2, size: f32, sign: Sign) -> bool {
    let ctx = p.ctx();
    let (now, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
    let id = id.with("running since");
    let start = ctx.data_mut(|d| {
        let (start, seen) = d.get_temp_mut_or_insert_with(id, || (now, pass));
        if *seen + 1 < pass {
            *start = now;
        }
        *seen = pass;
        *start
    });
    let left = DELAY - (now - start);
    let slot = Rect::from_center_size(center, Vec2::splat(size));
    // The rest of a rounded sum is not worth a frame.
    if left <= 0.001 {
        paint(p, center, size, sign);
        return true;
    }
    if p.is_visible() && p.clip_rect().intersects(slot) {
        let early = f64::from(ctx.input(|i| i.predicted_dt));
        ctx.request_repaint_after(Duration::from_secs_f64(left + early));
    }
    false
}

/// An icon button whose icon becomes the sign while its work runs. After a click it does so for
/// a moment at least, or one could not tell that anything happened.
pub(in crate::ui) fn button(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    active: bool,
    busy: bool,
    hint: &str,
) -> egui::Response {
    let id = ui.next_auto_id().with("pressed");
    let now = ui.input(|i| i.time);
    let pressed = ui.data(|d| d.get_temp::<f64>(id));
    // Under Reduce motion a click has nothing to add.
    let left = pressed.map_or(0., |at| PRESSED - (now - at));
    let left = if on(ui.ctx()) { left } else { 0. };
    let response = icon.button_or(ui, size, active, hint, |p, center| {
        if busy && waited(p, id, center, SIZE, Sign::Load) {
            return true;
        }
        if left > 0. {
            paint(p, center, SIZE, Sign::Load);
            let wait = Duration::from_secs_f64(left + 0.001);
            p.ctx().request_repaint_after(wait);
        }
        left > 0.
    });
    if response.clicked() {
        ui.data_mut(|d| d.insert_temp(id, now));
        ui.ctx().request_repaint();
    }
    response
}

/// The same for a button that opens something, so that a click alone shows no work.
pub(in crate::ui) fn busy(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    active: bool,
    busy: bool,
    hint: &str,
) -> egui::Response {
    let id = ui.next_auto_id().with("busy");
    icon.button_or(ui, size, active, hint, |p, center| {
        busy && waited(p, id, center, SIZE, Sign::Load)
    })
}

/// The sign in a place of its own, before the text that says what runs. The
/// place is kept from the start and also without a sign, so nothing moves when
/// the dots come or go.
pub(in crate::ui) fn show(ui: &mut Ui, sign: impl Into<Option<Sign>>) {
    let (id, slot) = ui.allocate_space(Vec2::splat(SIZE));
    if let Some(sign) = sign.into() {
        late(ui.painter(), id, slot.center(), SIZE, sign);
    }
}

/// The sign and the text on a line of their own.
pub(in crate::ui) fn line(ui: &mut Ui, sign: Sign, text: impl Into<egui::WidgetText>) {
    ui.horizontal(|ui| {
        show(ui, sign);
        ui.label(text);
    });
}

/// The sign where there is no room for the text. It is shown on hover and read
/// to a screen reader.
pub(in crate::ui) fn named(ui: &mut Ui, sign: Sign, text: &str) {
    let (slot, response) = ui.allocate_exact_size(Vec2::splat(SIZE), egui::Sense::hover());
    late(ui.painter(), response.id, slot.center(), SIZE, sign);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    response.tip(text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{RawInput, Shape, vec2};

    const ALL: [Sign; 3] = [Sign::Think, Sign::Work, Sign::Load];
    const FAR: Duration = Duration::from_secs(3600);

    fn input(time: f64, zoom: f32) -> RawInput {
        let mut input = RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(200., 100.))),
            ..Default::default()
        };
        let window = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        window.native_pixels_per_point = Some(zoom);
        input
    }

    // The colors of the 16 dots, and the wait for the next frame.
    fn run(
        ctx: &Context,
        input: RawInput,
        draw: impl Fn(&Painter),
    ) -> (Option<egui::Mesh>, Duration) {
        let mut out = ctx.run(input, |ctx| {
            draw(&ctx.layer_painter(egui::LayerId::background()))
        });
        let wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        let mesh = out.shapes.drain(..).find_map(|s| match s.shape {
            Shape::Mesh(mesh) => Some(std::sync::Arc::unwrap_or_clone(mesh)),
            _ => None,
        });
        (mesh, wait)
    }

    fn at(ctx: &Context, time: f64, sign: Sign) -> (Option<egui::Mesh>, Duration) {
        run(ctx, input(time, 1.), |p| {
            paint(p, pos2(50., 50.), SIZE, sign)
        })
    }

    // Past the first frames, which egui repeats by itself.
    fn ready() -> Context {
        let ctx = Context::default();
        for n in 0..3 {
            run(&ctx, input(f64::from(n) * 0.001, 1.), |_| ());
        }
        ctx
    }

    #[test]
    fn each_sign_has_a_pattern_of_its_own_that_repeats() {
        let picture = |sign: Sign, step| {
            let place = |n| sign.light(step, n % SIDE, n / SIDE);
            (0..SIDE * SIDE).map(place).collect::<Vec<_>>()
        };
        for sign in ALL {
            assert_eq!(picture(sign, 0), picture(sign, LOOP), "{sign:?}");
            let steps = || (0..LOOP).chain([sign.still()]).map(|n| picture(sign, n));
            assert!(steps().flatten().all(|light| (0. ..=1.).contains(&light)));
            // Every dot has its turn. The circle leaves its middle alone.
            for n in 0..usize::from(SIDE * SIDE) {
                let middle = sign == Sign::Work && [5, 6, 9, 10].contains(&n);
                let brightest = steps().map(|p| p[n]).fold(0., f32::max);
                assert_eq!(brightest > 0.75, !middle, "{sign:?} {n}");
            }
            for other in ALL.into_iter().filter(|other| *other != sign) {
                assert!((0..LOOP).all(|n| picture(sign, n) != picture(other, n)));
                assert_ne!(picture(sign, sign.still()), picture(other, other.still()));
            }
        }
        // It also reads as running while it stands still.
        for sign in ALL {
            let still = picture(sign, sign.still());
            assert!(
                still.iter().any(|l| *l > 0.8) && still.contains(&0.),
                "{sign:?}"
            );
        }
    }

    #[test]
    fn it_moves_at_most_twelve_times_a_second_and_never_draws_a_picture_twice() {
        for sign in ALL {
            let ctx = ready();
            let (mut time, mut last, mut frames) = (1., None, 0);
            while time < 11. {
                let (mesh, wait) = at(&ctx, time, sign);
                let colors: Vec<_> = mesh.unwrap().vertices.iter().map(|v| v.color).collect();
                if sign != Sign::Load {
                    assert_ne!(last.as_ref(), Some(&colors), "{sign:?} at {time}");
                }
                last = Some(colors);
                frames += 1;
                time += wait.as_secs_f64();
            }
            assert!((80..=120).contains(&frames), "{sign:?} drew {frames}");
        }
    }

    #[test]
    fn it_stands_still_under_reduce_motion_and_in_a_window_behind() {
        for sign in ALL {
            let still = |ctx: &Context, focused| {
                let mut seen = vec![];
                for time in [1., 1.5, 7.3] {
                    let input = RawInput {
                        focused,
                        ..input(time, 1.)
                    };
                    let draw = |p: &Painter| paint(p, pos2(50., 50.), SIZE, sign);
                    let (mesh, wait) = run(ctx, input, draw);
                    assert!(wait > FAR, "{sign:?} asks for a frame in {wait:?}");
                    seen.push(mesh.expect("the dots are still there"));
                }
                assert!(seen.windows(2).all(|pair| pair[0] == pair[1]));
                seen.remove(0)
            };
            let ctx = ready();
            let behind = still(&ctx, false);
            ctx.style_mut(|s| s.animation_time = 0.);
            assert_eq!(still(&ctx, true), behind);
        }
    }

    #[test]
    fn out_of_view_it_costs_nothing() {
        let ctx = ready();
        for draw in [paint, |p: &Painter, at, size, sign| {
            late(p, Id::new("hidden"), at, size, sign)
        }] {
            for time in [1., 2.] {
                let (mesh, wait) = run(&ctx, input(time, 1.), |p| {
                    let list = Rect::from_min_size(Pos2::ZERO, vec2(100., 40.));
                    draw(&p.with_clip_rect(list), pos2(50., 50.), SIZE, Sign::Load);
                });
                assert!(mesh.is_none() && wait > FAR);
            }
        }
    }

    #[test]
    fn what_is_ready_soon_never_shows_it() {
        let ctx = ready();
        let id = Id::new("list");
        let wait = |time, waits| {
            run(&ctx, input(time, 1.), |p| {
                if waits {
                    late(p, id, pos2(50., 50.), SIZE, Sign::Load);
                }
            })
        };
        let (mesh, next) = wait(5., true);
        assert!(mesh.is_none());
        // It wakes for the first picture and for nothing before.
        assert!((0.29..0.31).contains(&next.as_secs_f64()), "{next:?}");
        assert!(wait(5.29, true).0.is_none());
        assert!(wait(5.31, true).0.is_some());
        assert!(wait(5.4, false).0.is_none());
        assert!(wait(5.5, true).0.is_none(), "the next wait starts over");
        assert!(wait(5.81, true).0.is_some());
        // It counts from the start under Reduce motion too.
        ctx.style_mut(|s| s.animation_time = 0.);
        wait(6., false);
        assert!(wait(6.1, true).0.is_none());
        assert!(wait(6.41, true).0.is_some());
    }

    #[test]
    fn dots_are_square_and_sharp_at_every_display_scale() {
        for zoom in [0.88, 0.99, 1., 1.1, 1.25, 1.375, 1.5, 1.75, 2., 2.2, 3.] {
            for size in [SMALL, SIZE] {
                let ctx = Context::default();
                run(&ctx, input(0., zoom), |_| ());
                let draw = |p: &Painter| paint(p, pos2(50.3, 41.7), size, Sign::Work);
                let mesh = run(&ctx, input(1., zoom), draw).0.unwrap();
                let whole = |v: f32| (v * zoom - (v * zoom).round()).abs() < 0.01;
                assert!(
                    mesh.vertices
                        .iter()
                        .all(|v| whole(v.pos.x) && whole(v.pos.y))
                );
                assert_eq!(mesh.vertices.len(), 64);
                let (dot, gap) = measures(size, zoom);
                assert!(dot >= 2. && gap >= 1. && dot > gap, "{size} at {zoom}");
                let bounds = mesh.calc_bounds().size() * zoom;
                assert!((bounds.x - bounds.y).abs() < 0.01);
                // Two pixels for each dot can be a little more than the room.
                let room = (size * zoom).floor().max(11.) + 0.01;
                assert!(bounds.x <= room && bounds.x >= size * zoom * 0.7);
            }
        }
    }

    #[test]
    fn it_can_be_read_in_dark_and_light() {
        let luminance = |c: Color32| {
            let part = |v: u8| {
                let v = f32::from(v) / 255.;
                if v <= 0.04 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let contrast = |a, b| {
            let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
            a.max(b) / a.min(b)
        };
        let ctx = Context::default();
        let mut prefs = crate::store::Appearance::default();
        for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
            prefs.scheme = scheme;
            theme::apply(&ctx, &prefs, &[]);
            let c = colors();
            for under in [c.canvas, c.bar, c.surface, c.hover, c.select] {
                let ink = |light: f32| under.blend(c.accent.gamma_multiply(light));
                let (lit, dim) = (ink(1.), ink(DIM));
                assert!(contrast(lit, under) > 4.5, "a lit dot on {under:?}");
                assert!(contrast(dim, under) > 1.2, "a dim dot on {under:?}");
                assert!(contrast(lit, dim) > 3., "lit beside dim on {under:?}");
            }
        }
    }

    #[test]
    fn a_button_shows_the_sign_after_a_click_and_while_it_works() {
        let ctx = ready();
        crate::ui::configure(&ctx);
        let at = std::cell::Cell::new(Pos2::ZERO);
        let frame = |time: f64, busy: bool, events: Vec<egui::Event>| {
            let mut input = input(time, 1.);
            input.events = events;
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = button(ui, Icon::Refresh, 26., false, busy, "Refresh");
                    at.set(r.rect.center());
                });
            });
            out.shapes.iter().any(|s| matches!(s.shape, Shape::Mesh(_)))
        };
        assert!(!frame(1., false, vec![]));
        let press = |pressed| egui::Event::PointerButton {
            pos: at.get(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            1.1,
            false,
            vec![egui::Event::PointerMoved(at.get()), press(true)],
        );
        frame(1.2, false, vec![press(false)]);
        // Longer than the work itself, which was done at once.
        assert!(frame(1.25, false, vec![]) && frame(1.7, false, vec![]));
        assert!(!frame(1.9, false, vec![]));
        // Work that nobody asked for shows only when it takes long.
        assert!(!frame(3., true, vec![]) && !frame(3.2, true, vec![]));
        assert!(frame(3.4, true, vec![]) && !frame(3.5, false, vec![]));
    }

    #[test]
    fn the_sign_does_not_stop_while_the_work_goes_on() {
        let ctx = ready();
        crate::ui::configure(&ctx);
        let at = std::cell::Cell::new(Pos2::ZERO);
        let frame = |time: f64, busy: bool, events: Vec<egui::Event>| {
            let mut input = input(time, 1.);
            input.events = events;
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = button(ui, Icon::Refresh, 26., false, busy, "Refresh");
                    at.set(r.rect.center());
                });
            });
            out.shapes.iter().any(|s| matches!(s.shape, Shape::Mesh(_)))
        };
        frame(1., false, vec![]);
        let press = |pressed| egui::Event::PointerButton {
            pos: at.get(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            1.1,
            false,
            vec![egui::Event::PointerMoved(at.get()), press(true)],
        );
        frame(1.2, false, vec![press(false)]);
        for n in 1..=14 {
            assert!(frame(1.2 + f64::from(n) * 0.1, true, vec![]), "gap at {n}");
        }
    }
}
