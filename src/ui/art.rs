//! The 16 point artwork in Sources/Core/IconArt.swift, drawn in the current
//! ink. Native strokes keep these readable with fractional Windows scaling.
use super::*;
use egui::{Align2, FontId, Painter, Pos2, Rect, Response, Sense, Shape, StrokeKind, vec2};

include!(concat!(env!("OUT_DIR"), "/glim.rs"));

#[derive(Clone, Copy)]
pub(super) enum Glim {
    Quiet,
    Working,
    Waiting,
    Ready,
    Failed,
    Logo,
}
impl Glim {
    pub fn draw(self, ui: &Ui, center: Pos2, size: f32) {
        let p = ui.painter();
        let pixels = match self {
            Self::Quiet => QUIET,
            Self::Working => {
                if ui.style().animation_time > 0. {
                    ui.ctx().request_repaint_after(Duration::from_millis(700));
                }
                if ui.style().animation_time > 0. && ui.input(|i| (i.time / 0.7) as u64 % 2 == 1) {
                    WORKING2
                } else {
                    WORKING1
                }
            }
            Self::Waiting => NEEDSYOU,
            Self::Ready => READY,
            Self::Failed => FAILED,
            Self::Logo => ICON,
        };
        let zoom = ui.ctx().pixels_per_point();
        let unit = size / 16.;
        let snap = |value: f32| (value * zoom).round() / zoom;
        let pos = |x: usize, y: usize| {
            egui::pos2(
                snap(center.x + (x as f32 - 8.) * unit),
                snap(center.y + (y as f32 - 8.) * unit),
            )
        };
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
                    b'#' => Color32::from_rgb(196, 197, 204),
                    b'l' => Color32::from_gray(75),
                    b'L' => Color32::WHITE,
                    b'M' => FAINT,
                    b'A' => ACCENT,
                    b'h' if unit >= 2. => ACCENT.gamma_multiply(0.37),
                    b'x' => RED,
                    _ => continue,
                };
                p.rect_filled(Rect::from_min_max(pos(start, y), pos(x, y + 1)), 0, color);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    Folder,
    File,
    Branch,
    Chat,
    Sessions,
    Agents,
    Search,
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
    Check,
    Info,
    Lock,
    Package,
    Sparkle,
}

impl Icon {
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
            Self::File => {
                path(&[
                    (3.5, 1.5),
                    (9.5, 1.5),
                    (12.5, 4.5),
                    (12.5, 14.5),
                    (3.5, 14.5),
                    (3.5, 1.5),
                ]);
                path(&[(9.5, 1.5), (9.5, 4.5), (12.5, 4.5)]);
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
            Self::Sessions => {
                path(&[
                    (6., 11.),
                    (4., 13.),
                    (4., 11.),
                    (1., 11.),
                    (1., 2.),
                    (10., 2.),
                    (10., 5.),
                ]);
                path(&[
                    (6., 5.5),
                    (15., 5.5),
                    (15., 12.),
                    (13., 12.),
                    (13., 14.),
                    (10., 12.),
                    (6., 12.),
                    (6., 5.5),
                ]);
            }
            Self::Agents => {
                circle(6., 5., 2.7);
                path(&[
                    (1., 13.),
                    (1.7, 11.),
                    (3.5, 10.),
                    (8.5, 10.),
                    (10.3, 11.),
                    (11., 13.),
                ]);
                path(&[(10.5, 2.5), (12., 3.2), (12.8, 5.), (12., 6.8), (10.5, 7.5)]);
                path(&[(12., 10.), (13.8, 11.), (14.5, 13.)]);
            }
            Self::Search => {
                circle(7., 7., 4.7);
                path(&[(10.5, 10.5), (14., 14.)]);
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
        }
    }
    pub fn button(self, ui: &mut Ui, size: f32, active: bool, hint: &str) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let hot = resp.hovered() || resp.has_focus();
        if active || hot {
            ui.painter()
                .rect_filled(r, 6., if active { SURFACE } else { HOVER });
        }
        self.draw(
            ui.painter(),
            r.center(),
            if size >= 28. { 16. } else { 14. },
            if hot || active { FG } else { MUTED },
        );
        named(resp, hint)
    }
}
pub(super) fn named(resp: Response, hint: &str) -> Response {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), hint));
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
        "claude.md" | "agents.md" | "skill.md" => return symbol(Icon::Sparkle, ACCENT),
        "readme" | "readme.md" | "readme.txt" => return symbol(Icon::Info, ICON_BLUE),
        "cargo.toml" | "package.swift" => return symbol(Icon::Package, ICON_AMBER),
        "package.json" => return symbol(Icon::Package, ICON_YELLOW),
        "go.mod" | "pyproject.toml" | "setup.py" => return symbol(Icon::Package, ICON_BLUE),
        "package-lock.json" | "pnpm-lock.yaml" | "go.sum" => {
            return symbol(Icon::Lock, ICON_NEUTRAL);
        }
        _ if name.starts_with(".git") => return symbol(Icon::Branch, ICON_SLATE),
        _ => {}
    }
    let ext = name.rsplit_once('.').map_or("", |(_, x)| x);
    let (text, color) = match ext {
        "lock" => return symbol(Icon::Lock, ICON_NEUTRAL),
        "toml" | "ini" | "cfg" => return symbol(Icon::Settings, ICON_SLATE),
        "tsx" => ("TS", ICON_BLUE),
        "jsx" => ("JS", ICON_YELLOW),
        "swift" => ("S", ICON_AMBER),
        "css" => ("#", ICON_BLUE),
        "scss" | "sass" | "less" => ("#", ICON_PINK),
        "yaml" | "yml" => ("Y", ICON_PURPLE),
        "json" | "jsonc" | "json5" | "jsonl" => ("{ }", ICON_YELLOW),
        "png" | "jpeg" | "jpg" | "webp" | "svg" => return symbol(Icon::Media, ICON_GREEN),
        _ => match language_tile(ext) {
            Some((tag, ink, _)) => (tag, ink),
            None => return symbol(Icon::File, ICON_NEUTRAL),
        },
    };
    p.rect_filled(Rect::from_center_size(center, vec2(14., 14.)), 3, color);
    p.text(
        center,
        Align2::CENTER_CENTER,
        text,
        FontId::new(if text.len() == 1 { 10.5 } else { 8.5 }, bold()),
        CANVAS,
    );
}
