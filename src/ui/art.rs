//! The 16 point toolbar artwork, drawn in the current
//! ink. Native strokes keep these readable with fractional Windows scaling.
use super::*;
use egui::{Align2, FontId, Painter, Pos2, Rect, Response, Sense, Shape, StrokeKind, vec2};

// Native 16 × 16 Flick artwork for the compact controls.
const TAIL: &[u8; 256] = b".W.......W......\
    .WW.....WW......\
    .WSW...WSW...B..\
    .WSWWWWWSW..BBB.\
    .WWWWWWWWW.BBBBB\
    WWNWWWWNWW.BWWBB\
    .WNWWWWNWWS.BWWB\
    ..WWNNWWWS..WWBB\
    ...SWWWSS..CBBBB\
    ...WWWWSW..WWCCW\
    ..SWWWSWW..WWWWW\
    ..SWWSWWWS.WWWWS\
    ..WSWSWWWWSWWWSS\
    .SWSWSWWWWSSSSS.\
    .WWSWWSSSSSSS...\
    ................";

#[cfg(any(windows, target_os = "macos"))]
const SHELL: &[u8; 256] = b"W..............W\
    WW............WW\
    WWW..........WWW\
    WBCW........WCBW\
    WBBWWWWWWWWWWBBW\
    WWWWWWWWWWWWWWWW\
    .WWNNNNNNNNNNWW.\
    .WNNBBNNNNNNNNW.\
    .WNNNBBNNNNNNNW.\
    .SNNNNBBNNNNNNS.\
    .SNNNBBNNNNNNNS.\
    ..SNBBNNNCCCCS..\
    ...SSNNNNNNSS...\
    .....WWWWWW.....\
    .......SS.......\
    ................";

const PEEK: &[u8; 256] = b"...W........W...\
    ...WW......WW...\
    ...WCW....WCW...\
    ...WSWWWWWWSW...\
    ...WWWWWWWWWW...\
    ..WWNWWWWWWNWW..\
    ..WWNWWWWWWNWW..\
    ...WWWWSNWWWW...\
    .BBWWBBBBBBWWBB.\
    BNSWSNNNNNNSWSNB\
    BNNNWWNNNNNNNNNB\
    BNNNNWWNNNNNNNNB\
    BNNNNNWWNNNNNNNB\
    BNNNNWWNNNNNNNNB\
    BNNNWWNNNCCCCNNB\
    .BBBBBBBBBBBBBB.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Flick {
    Tail,
    Working,
    Waiting,
    Failed,
    #[cfg(any(windows, target_os = "macos"))]
    Shell,
}
impl Flick {
    pub fn busy(ui: &mut Ui) {
        let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
        Self::Working.draw(ui.painter(), r.center(), 16.);
    }

    pub fn draw(self, p: &Painter, center: Pos2, size: f32) {
        let pixels = match self {
            Self::Working => PEEK,
            #[cfg(any(windows, target_os = "macos"))]
            Self::Shell => SHELL,
            _ => TAIL,
        };
        let accent = match self {
            Self::Waiting => colors().warn,
            Self::Failed => colors().red,
            _ => Color32::from_rgb(67, 134, 255),
        };
        let blink = self == Self::Working && p.ctx().style().animation_time > 0.;
        let dim = if blink {
            p.ctx().request_repaint_after(Duration::from_millis(600));
            p.ctx().input(|i| (i.time / 0.6) as u64 % 2 == 1)
        } else {
            false
        };
        let zoom = p.ctx().pixels_per_point();
        let unit = size / 16.;
        let snap = |value: f32| (value * zoom).round() / zoom;
        let pos = |x: usize, y: usize| {
            egui::pos2(
                snap(center.x + (x as f32 - 8.) * unit),
                snap(center.y + (y as f32 - 8.) * unit),
            )
        };
        // Keep Flick's white ears and tail visible on a light frame.
        if colors().light && size <= 22. {
            p.rect_filled(
                Rect::from_center_size(center, egui::Vec2::splat(size + 2.)),
                4.,
                Color32::from_rgb(25, 34, 51),
            );
        }
        // One rectangle per run of ink prevents seams on HiDPI screens.
        for (y, row) in pixels.as_chunks::<16>().0.iter().enumerate() {
            let mut x = 0;
            while x < 16 {
                let ink = row[x];
                let start = x;
                x += 1;
                while x < 16 && row[x] == ink {
                    x += 1;
                }
                let color = match ink {
                    b'W' => Color32::from_rgb(239, 244, 255),
                    b'S' => Color32::from_rgb(157, 175, 204),
                    b'B' => accent,
                    b'C' if dim && y == 14 => Color32::from_rgb(11, 15, 22),
                    b'C' => Color32::from_rgb(132, 208, 255),
                    b'N' => Color32::from_rgb(11, 15, 22),
                    _ => continue,
                };
                p.rect_filled(Rect::from_min_max(pos(start, y), pos(x, y + 1)), 0, color);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    Tail,
    #[cfg(any(windows, target_os = "macos"))]
    Split,
    #[cfg(any(windows, target_os = "macos"))]
    SplitDown,
    #[cfg(any(windows, target_os = "macos"))]
    Terminal,
    #[cfg(any(windows, target_os = "macos"))]
    Pen,
    #[cfg(any(windows, target_os = "macos"))]
    Back,
    Folder,
    Home,
    File,
    NewFile,
    Branch,
    Chat,
    Sessions,
    Search,
    Paperclip,
    Copy,
    Reply,
    Shield,
    Unlocked,
    Pencil,
    Star,
    Add,
    More,
    Down,
    Right,
    Close,
    Refresh,
    Clock,
    Globe,
    Settings,
    Chart,
    Send,
    Media,
    Rules,
    Speed,
    Paintbrush,
    Check,
    Info,
    Lock,
    Package,
    Sparkle,
    Claude,
    Codex,
    Highlighter,
    Eraser,
    Undo,
    TrendUp,
    TrendDown,
    Gauge,
}

/// The providers' own marks: Claude's spark and, for Codex, the OpenAI
/// blossom. Each is a white mask so any ink can tint it, as with the line
/// icons. The masks are rendered from the official SVGs; see
/// `assets/providers/README.md`.
fn provider_mark(p: &Painter, center: Pos2, size: f32, ink: Color32, provider: Provider) {
    let (name, png, scale): (_, &[u8], f32) = match provider {
        Provider::Claude => (
            "Claude mark",
            include_bytes!("../../assets/providers/claude.png"),
            1.,
        ),
        // The blossom fills its whole box; the spark has a margin.
        Provider::Codex => (
            "OpenAI mark",
            include_bytes!("../../assets/providers/openai.png"),
            0.86,
        ),
    };
    let id = egui::Id::new(name);
    let ctx = p.ctx();
    let texture = ctx
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let mask = image::load_from_memory(png)
                .expect("bundled provider mark")
                .into_rgba8();
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [mask.width() as usize, mask.height() as usize],
                mask.as_raw(),
            );
            // Mipmaps keep the 128 pixel mask smooth at 14 points.
            let options =
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            let texture = ctx.load_texture(name, pixels, options);
            ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        });
    let side = size * scale;
    p.image(
        texture.id(),
        Rect::from_center_size(center, vec2(side, side)),
        Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
        ink,
    );
}

impl Icon {
    /// The provider mark and its tint, so a route reads the same in every chooser.
    pub fn route(route: Route) -> (Self, Color32) {
        match route {
            Route::Single(Provider::Claude) => (Self::Claude, colors().claude),
            Route::Single(Provider::Codex) => (Self::Codex, colors().fg),
        }
    }

    pub fn draw(self, p: &Painter, center: Pos2, size: f32, color: Color32) {
        let s = size / 16.;
        let point = |x: f32, y: f32| center + vec2((x - 8.) * s, (y - 8.) * s);
        let pen = Stroke::new((1.28 * s).max(1.), color);
        let path = |points: &[(f32, f32)]| {
            p.add(Shape::line(
                points.iter().map(|&(x, y)| point(x, y)).collect(),
                pen,
            ));
        };
        let circle = |x, y, r: f32| {
            p.circle_stroke(point(x, y), r * s, pen);
        };
        let dot = |x, y, r: f32| {
            p.circle_filled(point(x, y), r * s, color);
        };
        let rect = |x, y, w: f32, h: f32| {
            p.rect_stroke(
                Rect::from_min_size(point(x, y), vec2(w * s, h * s)),
                2.,
                pen,
                StrokeKind::Middle,
            );
        };
        match self {
            #[cfg(any(windows, target_os = "macos"))]
            Self::Split => {
                rect(1.5, 2., 13., 12.);
                path(&[(9., 2.), (9., 14.)]);
            }
            #[cfg(any(windows, target_os = "macos"))]
            Self::SplitDown => {
                rect(1.5, 2., 13., 12.);
                path(&[(1.5, 8.), (14.5, 8.)]);
            }
            #[cfg(any(windows, target_os = "macos"))]
            Self::Terminal => Flick::Shell.draw(p, center, size),
            Self::Tail => Flick::Tail.draw(p, center, size),
            #[cfg(any(windows, target_os = "macos"))]
            Self::Pen => {
                path(&[
                    (2., 14.),
                    (3., 10.),
                    (11.5, 1.5),
                    (14.5, 4.5),
                    (6., 13.),
                    (2., 14.),
                ]);
                path(&[(9., 4.), (12., 7.)]);
            }
            #[cfg(any(windows, target_os = "macos"))]
            Self::Back => path(&[(10., 3.), (5., 8.), (10., 13.)]),
            Self::Folder => path(&[
                (1.5, 12.5),
                (1.5, 3.5),
                (2.5, 2.5),
                (5.8, 2.5),
                (7.3, 4.),
                (13.5, 4.),
                (14.5, 5.),
                (14.5, 12.5),
                (13.5, 13.5),
                (2.5, 13.5),
                (1.5, 12.5),
            ]),
            Self::File | Self::NewFile => {
                path(&[
                    (3.5, 1.5),
                    (9.5, 1.5),
                    (12.5, 4.5),
                    (12.5, 14.5),
                    (3.5, 14.5),
                    (3.5, 1.5),
                ]);
                path(&[(9.5, 1.5), (9.5, 4.5), (12.5, 4.5)]);
                if matches!(self, Self::NewFile) {
                    path(&[(5.5, 9.), (10.5, 9.)]);
                    path(&[(8., 6.5), (8., 11.5)]);
                }
            }
            Self::Copy => {
                path(&[(3.5, 10.5), (2., 10.5), (2., 2.), (10., 2.), (10., 3.5)]);
                rect(5.5, 5.5, 8.5, 8.5);
            }
            Self::Reply => {
                path(&[(6., 3.), (2., 7.), (6., 11.)]);
                path(&[
                    (2., 7.),
                    (10., 7.),
                    (12., 7.5),
                    (13.5, 9.),
                    (14., 11.),
                    (14., 13.),
                ]);
            }
            Self::Branch => {
                circle(4.5, 3.5, 1.5);
                circle(4.5, 12.5, 1.5);
                circle(11.5, 3.5, 1.5);
                path(&[(4.5, 5.), (4.5, 11.)]);
                path(&[
                    (11.5, 5.),
                    (11.5, 6.5),
                    (11., 8.),
                    (9.8, 9.2),
                    (6.5, 9.5),
                    (4.5, 11.),
                ]);
            }
            Self::Chat => path(&[
                (2., 2.8),
                (14., 2.8),
                (14., 11.),
                (8., 11.),
                (5., 13.5),
                (5., 11.),
                (2., 11.),
                (2., 2.8),
            ]),
            Self::Home => {
                path(&[(1.5, 7.), (8., 1.5), (14.5, 7.)]);
                path(&[
                    (3., 6.),
                    (3., 14.),
                    (6.25, 14.),
                    (6.25, 9.5),
                    (9.75, 9.5),
                    (9.75, 14.),
                    (13., 14.),
                    (13., 6.),
                ]);
            }
            Self::Sessions => {
                // A history arrow distinguishes saved sessions from the chat toggle.
                let arc: Vec<_> = (0..=24)
                    .map(|i| {
                        let a = 3.48 + 5.55 * i as f32 / 24.;
                        point(8.2 + 6. * a.cos(), 8. + 6. * a.sin())
                    })
                    .collect();
                p.add(Shape::line(arc, pen));
                path(&[(1.8, 2.4), (2., 6.5), (6., 6.1)]);
                path(&[(8., 4.7), (8., 8.), (10.4, 9.5)]);
            }
            Self::Search => {
                circle(7., 7., 4.7);
                path(&[(10.5, 10.5), (14., 14.)]);
            }
            Self::Shield | Self::Unlocked => {
                path(&[
                    (8., 1.),
                    (14., 3.7),
                    (13.6, 9.),
                    (12., 12.),
                    (8., 14.8),
                    (4., 12.),
                    (2.4, 9.),
                    (2., 3.7),
                    (8., 1.),
                ]);
                if self == Self::Shield {
                    path(&[(5.3, 7.7), (7.2, 9.5), (10.7, 5.9)]);
                } else {
                    path(&[(1., 1.), (15., 15.)]);
                }
            }
            Self::Pencil => {
                path(&[
                    (2., 14.),
                    (3., 10.),
                    (11.5, 1.5),
                    (14.5, 4.5),
                    (6., 13.),
                    (2., 14.),
                ]);
                path(&[(9., 14.), (15., 14.)]);
            }
            Self::Star => path(&[
                (8., 1.),
                (10., 5.6),
                (15., 6.),
                (11.3, 9.4),
                (12.3, 14.4),
                (8., 11.8),
                (3.7, 14.4),
                (4.7, 9.4),
                (1., 6.),
                (6., 5.6),
                (8., 1.),
            ]),
            Self::Paperclip => {
                path(&[
                    (13., 7.),
                    (6.2, 13.8),
                    (4.6, 14.5),
                    (3., 14.3),
                    (1.7, 13.2),
                    (1.3, 11.6),
                    (1.9, 10.),
                    (9.5, 2.4),
                    (11., 1.6),
                    (12.6, 1.9),
                    (13.5, 3.2),
                    (13.2, 4.7),
                    (6.1, 11.8),
                    (5., 12.1),
                    (4.1, 11.2),
                    (4.5, 10.),
                    (10.4, 4.1),
                ]);
            }
            Self::Add => {
                path(&[(8., 3.), (8., 13.)]);
                path(&[(3., 8.), (13., 8.)]);
            }
            Self::More => {
                for x in [3.5, 8., 12.5] {
                    dot(x, 8., 1.);
                }
            }
            Self::Down => path(&[(3.5, 6.), (8., 10.5), (12.5, 6.)]),
            Self::Right => path(&[(6., 3.5), (10.5, 8.), (6., 12.5)]),
            Self::Close => {
                path(&[(4., 4.), (12., 12.)]);
                path(&[(12., 4.), (4., 12.)]);
            }
            Self::Refresh => {
                p.add(Shape::line(
                    (0..=23)
                        .map(|i| {
                            let a = (i as f32) * 0.24;
                            point(8. + 5.5 * a.cos(), 8. + 5.5 * a.sin())
                        })
                        .collect(),
                    pen,
                ));
                path(&[(12.8, 1.8), (12.8, 5.2), (9.4, 5.2)]);
            }
            Self::Clock => {
                circle(8., 8., 6.5);
                path(&[(8., 4.5), (8., 8.), (10.5, 10.)]);
            }
            Self::Globe => {
                circle(8., 8., 6.5);
                path(&[(1.5, 8.), (14.5, 8.)]);
                p.add(Shape::ellipse_stroke(center, vec2(2.6, 6.5) * s, pen));
            }
            Self::Settings => {
                circle(8., 8., 2.);
                p.add(Shape::closed_line(
                    (0..8)
                        .flat_map(|i| {
                            [(-0.32, 5.), (-0.2, 6.5), (0.2, 6.5), (0.32, 5.)].map(|(offset, r)| {
                                let a = (i as f32 + offset) * std::f32::consts::FRAC_PI_4;
                                point(8. + a.cos() * r, 8. + a.sin() * r)
                            })
                        })
                        .collect(),
                    pen,
                ));
            }
            Self::Chart => {
                for (x, y) in [(3., 9.), (8., 3.), (13., 6.)] {
                    p.line_segment([point(x, y), point(x, 13.)], Stroke::new(s * 2.2, color));
                }
            }
            Self::Send => {
                path(&[(8., 13.5), (8., 3.)]);
                path(&[(4., 7.), (8., 3.), (12., 7.)]);
            }
            Self::Media => {
                rect(1.5, 2.5, 13., 11.);
                dot(5., 6., 1.1);
                path(&[(2., 12.), (6., 9.), (8., 10.5), (11., 7.), (14., 10.)]);
            }
            Self::Rules => {
                circle(4., 4., 2.);
                path(&[(8., 4.), (14., 4.)]);
                for y in [8.5, 12.5] {
                    path(&[(2., y), (14., y)]);
                }
            }
            Self::Paintbrush => {
                path(&[
                    (5.7, 8.6),
                    (7., 6.4),
                    (12.6, 1.6),
                    (13.7, 1.4),
                    (14.6, 2.3),
                    (14.4, 3.4),
                    (9.6, 9.),
                    (7.4, 10.3),
                ]);
                path(&[
                    (1.3, 14.3),
                    (2.5, 12.7),
                    (3., 10.1),
                    (4.1, 8.9),
                    (5.7, 8.6),
                    (7.4, 10.3),
                    (7.1, 12.1),
                    (6., 13.5),
                    (4., 14.2),
                    (1.3, 14.3),
                ]);
            }
            Self::Speed => path(&[
                (9., 1.5),
                (3., 9.),
                (7., 9.),
                (6., 14.5),
                (13., 6.),
                (8., 6.),
                (9., 1.5),
            ]),
            Self::Check => path(&[(3., 8.5), (6.5, 12.), (13., 4.5)]),
            Self::Info => {
                circle(8., 8., 6.5);
                dot(8., 5., 0.9);
                path(&[(7., 7.5), (8., 7.5), (8., 11.5)]);
            }
            Self::Lock => {
                path(&[
                    (5., 6.5),
                    (5., 4.),
                    (6., 2.5),
                    (8., 2.),
                    (10., 2.5),
                    (11., 4.),
                    (11., 6.5),
                ]);
                rect(3., 6.5, 10., 8.);
                path(&[(8., 9.5), (8., 11.5)]);
            }
            Self::Package => {
                path(&[
                    (1.8, 4.6),
                    (8., 1.2),
                    (14.2, 4.6),
                    (14.2, 11.4),
                    (8., 14.8),
                    (1.8, 11.4),
                    (1.8, 4.6),
                    (8., 8.),
                    (14.2, 4.6),
                ]);
                path(&[(8., 8.), (8., 14.8)]);
                path(&[(5., 3.), (11., 6.3)]);
            }
            Self::Sparkle => {
                for (dx, dy) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
                    p.add(Shape::convex_polygon(
                        vec![
                            center,
                            point(8. + 7. * dx, 8.),
                            point(8. + dx * 1.6, 8. + dy * 1.6),
                            point(8., 8. + 7. * dy),
                        ],
                        color,
                        Stroke::NONE,
                    ));
                }
            }
            Self::Claude => provider_mark(p, center, size, color, Provider::Claude),
            Self::Codex => provider_mark(p, center, size, color, Provider::Codex),
            Self::Highlighter => {
                path(&[
                    (3.5, 10.5),
                    (10., 4.),
                    (13., 7.),
                    (6.5, 13.5),
                    (3.5, 13.5),
                    (3.5, 10.5),
                ]);
                path(&[(10., 4.), (11.5, 2.5), (14.5, 5.5), (13., 7.)]);
                // The broad stripe tells it apart from the marker's pencil.
                p.line_segment(
                    [point(8.5, 14.6), point(15., 14.6)],
                    Stroke::new(2.4 * s, color),
                );
            }
            Self::Eraser => {
                path(&[
                    (2.5, 10.5),
                    (9., 4.),
                    (14., 9.),
                    (9.5, 13.5),
                    (5.5, 13.5),
                    (2.5, 10.5),
                ]);
                path(&[(5.8, 7.2), (11.3, 12.7)]);
                path(&[(9.5, 13.5), (14.5, 13.5)]);
            }
            Self::Undo => {
                path(&[(5., 2.5), (2., 5.5), (5., 8.5)]);
                path(&[
                    (2.2, 5.5),
                    (10., 5.5),
                    (12., 6.1),
                    (13.3, 7.6),
                    (13.6, 9.5),
                    (13.1, 11.3),
                    (11.7, 12.7),
                    (10., 13.3),
                    (5., 13.3),
                ]);
            }
            // Pace marks: a zigzag rising or falling, and a dial when even.
            Self::TrendUp => {
                path(&[(1.5, 12.), (6., 7.5), (9., 10.5), (14.5, 5.)]);
                path(&[(10.5, 5.), (14.5, 5.), (14.5, 9.)]);
            }
            Self::TrendDown => {
                path(&[(1.5, 4.), (6., 8.5), (9., 5.5), (14.5, 11.)]);
                path(&[(10.5, 11.), (14.5, 11.), (14.5, 7.)]);
            }
            Self::Gauge => {
                path(&[
                    (2.5, 12.),
                    (2.1, 9.6),
                    (2.9, 7.),
                    (4.6, 4.9),
                    (7., 3.7),
                    (9., 3.7),
                    (11.4, 4.9),
                    (13.1, 7.),
                    (13.9, 9.6),
                    (13.5, 12.),
                ]);
                path(&[(8., 10.5), (11., 6.5)]);
            }
        }
    }
    pub fn button(self, ui: &mut Ui, size: f32, active: bool, hint: &str) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let hot = resp.hovered() || resp.has_focus();
        if active || hot {
            ui.painter().rect_filled(
                r,
                6.,
                if active {
                    colors().surface
                } else {
                    colors().hover
                },
            );
        }
        self.draw(
            ui.painter(),
            r.center(),
            if size >= 28. { 16. } else { 14. },
            if hot || active {
                colors().fg
            } else {
                colors().muted
            },
        );
        named(resp, hint)
    }
}
pub(super) fn named(resp: Response, hint: &str) -> Response {
    named_action(resp, hint, true)
}

pub(super) fn field_name(resp: &Response, name: &str) {
    resp.ctx
        .accesskit_node_builder(resp.id, |node| node.set_label(name));
}

pub(super) fn named_action(resp: Response, hint: &str, enabled: bool) -> Response {
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled() && enabled, hint)
    });
    if !enabled {
        return resp.on_hover_text(hint);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint)
}

pub(super) fn file_icon(p: &Painter, center: Pos2, path: &Path) {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let symbol = |icon: Icon, ink| icon.draw(p, center, 15., ink);
    match name.as_str() {
        "claude.md" | "agents.md" | "skill.md" => return symbol(Icon::Sparkle, colors().accent),
        "readme" | "readme.md" | "readme.txt" => return symbol(Icon::Info, colors().icon_blue),
        "cargo.toml" | "package.swift" => return symbol(Icon::Package, colors().icon_amber),
        "package.json" => return symbol(Icon::Package, colors().icon_yellow),
        "go.mod" | "pyproject.toml" | "setup.py" => {
            return symbol(Icon::Package, colors().icon_blue);
        }
        "package-lock.json" | "pnpm-lock.yaml" | "go.sum" => {
            return symbol(Icon::Lock, colors().icon_neutral);
        }
        _ if name.starts_with(".git") => return symbol(Icon::Branch, colors().icon_slate),
        _ => {}
    }
    let ext = name.rsplit_once('.').map_or("", |(_, x)| x);
    let (text, color) = match ext {
        "lock" => return symbol(Icon::Lock, colors().icon_neutral),
        "toml" | "ini" | "cfg" => return symbol(Icon::Settings, colors().icon_slate),
        "tsx" => ("TS", colors().icon_blue),
        "jsx" => ("JS", colors().icon_yellow),
        "swift" => ("S", colors().icon_amber),
        "css" => ("#", colors().icon_blue),
        "scss" | "sass" | "less" => ("#", colors().icon_pink),
        "yaml" | "yml" => ("Y", colors().icon_purple),
        "json" | "jsonc" | "json5" | "jsonl" => ("{ }", colors().icon_yellow),
        "png" | "jpeg" | "jpg" | "webp" | "svg" => return symbol(Icon::Media, colors().icon_green),
        _ => match language_tile(ext) {
            Some((tag, ink, _)) => (tag, ink),
            None => return symbol(Icon::File, colors().icon_neutral),
        },
    };
    p.rect_filled(Rect::from_center_size(center, vec2(14., 14.)), 3, color);
    p.text(
        center,
        Align2::CENTER_CENTER,
        text,
        FontId::new(if text.len() == 1 { 10.5 } else { 8.5 }, bold()),
        colors().canvas,
    );
}
