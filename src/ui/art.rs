//! Lucide controls, provider marks and native pixel artwork for Flick.
//! The icon font lives in its own family, so private-use glyphs in user
//! documents never resolve to toolbar symbols.
use super::*;
use egui::{Align2, FontId, Painter, Pos2, Rect, Response, Sense, vec2};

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

// The light toolbar sprite carries its own outline so the frame shows
// through the ears and around the silhouette at 16 points.
const TAIL_LIGHT: &[u8; 256] = b".O.......O......\
    .OO.....OO......\
    .OTO...OTO...O..\
    .OTSOOOSTO..OBO.\
    .OWWWWWWWO.OBBBO\
    OWWNWWWNWWOOBBBO\
    .OWWWWWWWO.OTWBO\
    ..OSWNWSO..OWWWO\
    ...OOWOO...OSWWO\
    ...OWWSO..OTBBSO\
    ..OSWWWSO.OBBBO.\
    ..OWSWWSOOBBBO..\
    .OWSOWWWSOBBO...\
    .OWSOWSWSSOO....\
    .OOOWOSSOO......\
    ....OOOO........";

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
}
impl Flick {
    /// It keeps still. The dots are what moves while something runs.
    pub fn draw(self, p: &Painter, center: Pos2, size: f32) {
        let light = colors().light;
        let pixels = match self {
            Self::Tail if light => TAIL_LIGHT,
            Self::Working => PEEK,
            _ => TAIL,
        };
        let accent = match self {
            Self::Waiting => colors().warn,
            Self::Failed => colors().red,
            Self::Tail => colors().detail,
            Self::Working => Color32::from_gray(162),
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
        if light && size <= 22. && matches!(self, Self::Working | Self::Waiting | Self::Failed) {
            p.rect_filled(
                Rect::from_center_size(center, egui::Vec2::splat(size + 2.)),
                4.,
                Color32::from_gray(32),
            );
        }
        // Snap solid quads directly to device pixels. Antialiased rectangles
        // can lose isolated one-pixel details at 1x.
        let mut sprite = egui::Mesh::default();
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
                    b'O' => Color32::from_gray(55),
                    b'T' => Color32::from_gray(78),
                    b'W' => Color32::from_gray(245),
                    b'S' => Color32::from_gray(174),
                    b'B' => accent,
                    b'C' => Color32::from_gray(220),
                    b'N' => Color32::from_gray(15),
                    _ => continue,
                };
                sprite.add_colored_rect(Rect::from_min_max(pos(start, y), pos(x, y + 1)), color);
            }
        }
        p.add(sprite);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    Tail,
    Claude,
    Codex,
    #[cfg(any(windows, target_os = "macos"))]
    Split,
    #[cfg(any(windows, target_os = "macos"))]
    SplitDown,
    #[cfg(any(windows, target_os = "macos"))]
    Terminal,
    #[cfg(any(windows, target_os = "macos"))]
    Notes,
    #[cfg(any(windows, target_os = "macos"))]
    Enter,
    #[cfg(any(windows, target_os = "macos"))]
    Pen,
    #[cfg(target_os = "macos")]
    Key,
    Back,
    Folder,
    FolderPlus,
    Home,
    File,
    FileText,
    NewFile,
    Branch,
    Chat,
    Sessions,
    Search,
    Paperclip,
    CodeIndex,
    Adjustments,
    Copy,
    #[cfg(any(windows, target_os = "macos"))]
    Link,
    Reply,
    ShieldX,
    ShieldCheck,
    ShieldOff,
    Unlocked,
    Pencil,
    Star,
    Add,
    More,
    Down,
    Up,
    Right,
    Close,
    Refresh,
    Clock,
    Automation,
    Globe,
    Settings,
    Chart,
    Send,
    Media,
    Speed,
    Paintbrush,
    Bell,
    Check,
    Info,
    Details,
    Lock,
    Package,
    Plug,
    Sparkle,
    TextQuote,
    Sun,
    Moon,
    Monitor,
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

pub(super) fn icon_family() -> egui::FontFamily {
    egui::FontFamily::Name("Lucide".into())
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
        if !p.is_visible()
            || !p
                .clip_rect()
                .intersects(Rect::from_center_size(center, vec2(size, size)))
        {
            return;
        }
        let glyph = match self {
            Self::Tail => return Flick::Tail.draw(p, center, size),
            Self::Claude => return provider_mark(p, center, size, color, Provider::Claude),
            Self::Codex => return provider_mark(p, center, size, color, Provider::Codex),
            #[cfg(any(windows, target_os = "macos"))]
            Self::Split => '\u{e431}', // panel-right
            #[cfg(any(windows, target_os = "macos"))]
            Self::SplitDown => '\u{e42c}', // panel-bottom
            #[cfg(any(windows, target_os = "macos"))]
            Self::Terminal => '\u{e20a}', // square-terminal
            #[cfg(any(windows, target_os = "macos"))]
            Self::Notes => '\u{e599}', // notepad-text
            #[cfg(any(windows, target_os = "macos"))]
            Self::Enter => '\u{e0a1}', // corner-down-left
            #[cfg(any(windows, target_os = "macos"))]
            Self::Pen => '\u{e12f}', // pen
            #[cfg(target_os = "macos")]
            Self::Key => {
                // On the same 24-unit grid as Lucide.
                let at = |x, y| center + vec2(x, y) * (size / 24.);
                let stroke = Stroke::new(size / 12., color);
                p.circle_stroke(at(-4.5, 4.5), 5. * (size / 24.), stroke);
                p.line_segment([at(-1., 1.), at(9., -9.)], stroke);
                p.line_segment([at(3.5, -3.5), at(7., 0.)], stroke);
                p.line_segment([at(7., -7.), at(9.5, -4.5)], stroke);
                return;
            }
            Self::Back => '\u{e06e}',        // chevron-left
            Self::Folder => '\u{e0d7}',      // folder
            Self::FolderPlus => '\u{e0d9}',  // folder-plus
            Self::Home => '\u{e0f5}',        // house
            Self::File => '\u{e0c0}',        // file
            Self::FileText => '\u{e0cc}',    // file-text
            Self::NewFile => '\u{e0c9}',     // file-plus
            Self::Branch => '\u{e0e2}',      // git-branch
            Self::Chat => '\u{e117}',        // message-square
            Self::Sessions => '\u{e1f5}',    // history
            Self::Search => '\u{e151}',      // search
            Self::Paperclip => '\u{e12d}',   // paperclip
            Self::CodeIndex => '\u{e0ad}',   // database
            Self::Adjustments => '\u{e29a}', // sliders-horizontal
            Self::Copy => '\u{e09e}',        // copy
            #[cfg(any(windows, target_os = "macos"))]
            Self::Link => '\u{e102}', // link
            Self::Reply => '\u{e22a}',       // reply
            Self::ShieldX => '\u{e200}',     // shield-x
            Self::ShieldCheck => '\u{e1ff}', // shield-check
            Self::ShieldOff => '\u{e15a}',   // shield-off
            Self::Unlocked => '\u{e10c}',    // lock-open
            Self::Pencil => '\u{e1f9}',      // pencil
            Self::Star => '\u{e176}',        // star
            Self::Add => '\u{e13d}',         // plus
            Self::More => '\u{e0b6}',        // ellipsis
            Self::Down => '\u{e06d}',        // chevron-down
            Self::Right => '\u{e06f}',       // chevron-right
            Self::Close => '\u{e1b2}',       // x
            Self::Refresh => '\u{e145}',     // refresh-cw
            Self::Bell => {
                let at = |x: f32, y: f32| center + vec2(x, y) * (size / 24.);
                let stroke = Stroke::new(size / 12., color);
                let mut line: Vec<_> = (0..=24)
                    .map(|i| {
                        let angle = std::f32::consts::PI * (1. + i as f32 / 24.);
                        at(6. * angle.cos(), -4. + 6. * angle.sin())
                    })
                    .collect();
                // The right side, the rim and the left side.
                line.extend([at(6.4, -0.5), at(7.4, 2.), at(9., 4.)]);
                line.extend([at(-9., 4.), at(-7.4, 2.), at(-6.4, -0.5)]);
                p.add(egui::Shape::closed_line(line, stroke));
                let clapper = [at(-1.8, 9.), at(-0.8, 9.9), at(0.8, 9.9), at(1.8, 9.)];
                p.add(egui::Shape::line(clapper.to_vec(), stroke));
                return;
            }
            Self::Automation => {
                // A recurring run, drawn on the same 24-unit grid as Lucide.
                let at = |x, y| center + vec2(x, y) * (size / 24.);
                let stroke = Stroke::new(size / 12., color);
                let mut arc: Vec<_> = (0..=32)
                    .map(|i| {
                        let angle = (-40. + 310. * i as f32 / 32.).to_radians();
                        at(9.5 * angle.cos(), 9.5 * angle.sin())
                    })
                    .collect();
                arc.extend([at(-3., -6.5)]);
                p.add(egui::Shape::line(arc, stroke));
                p.line_segment([at(-3., -11.5), at(0., -9.5)], stroke);
                p.add(egui::Shape::convex_polygon(
                    vec![at(-2.5, -4.), at(4., 0.), at(-2.5, 4.)],
                    color,
                    Stroke::NONE,
                ));
                return;
            }
            Self::Up => {
                // Lucide's chevron-down the other way up.
                let at = |x, y| center + vec2(x, y) * (size / 24.);
                let line = vec![at(-6., 3.), at(0., -3.), at(6., 3.)];
                p.add(egui::Shape::line(line, Stroke::new(size / 12., color)));
                return;
            }
            Self::Details => {
                // A small square with a few lines in it.
                let at = |x, y| center + vec2(x, y) * (size / 24.);
                let stroke = Stroke::new(size / 12., color);
                let square = Rect::from_min_max(at(-9., -9.), at(9., 9.));
                p.rect_stroke(square, size / 8., stroke, egui::StrokeKind::Middle);
                for (y, end) in [(-3.5, 4.), (0.5, 4.), (4.5, 0.)] {
                    p.line_segment([at(-4., y), at(end, y)], stroke);
                }
                return;
            }
            Self::Plug => {
                let at = |x, y| center + vec2(x, y) * (size / 24.);
                let stroke = Stroke::new(size / 12., color);
                for x in [-3., 3.] {
                    p.line_segment([at(x, -10.), at(x, -4.)], stroke);
                }
                p.line_segment([at(0., 5.), at(0., 10.)], stroke);
                let mut body = vec![at(-6., -4.), at(6., -4.), at(6., 1.)];
                body.extend([
                    at(4.8, 3.8),
                    at(2., 5.),
                    at(-2., 5.),
                    at(-4.8, 3.8),
                    at(-6., 1.),
                ]);
                p.add(egui::Shape::closed_line(body, stroke));
                return;
            }
            Self::Clock => '\u{e087}',       // clock
            Self::Globe => '\u{e0e8}',       // globe
            Self::Settings => '\u{e154}',    // settings
            Self::Chart => '\u{e068}',       // chart-no-axes-column
            Self::Send => '\u{e04a}',        // arrow-up
            Self::Media => '\u{e0f6}',       // image
            Self::Speed => '\u{e1b4}',       // zap
            Self::Paintbrush => '\u{e1d3}',  // brush
            Self::Check => '\u{e06c}',       // check
            Self::Info => '\u{e0f9}',        // info
            Self::Lock => '\u{e10b}',        // lock
            Self::Package => '\u{e129}',     // package
            Self::Sparkle => '\u{e412}',     // sparkles
            Self::TextQuote => '\u{e49e}',   // text-quote
            Self::Sun => '\u{e178}',         // sun
            Self::Moon => '\u{e11e}',        // moon
            Self::Monitor => '\u{e11d}',     // monitor
            Self::Highlighter => '\u{e0f4}', // highlighter
            Self::Eraser => '\u{e28f}',      // eraser
            Self::Undo => '\u{e2a1}',        // undo-2
            Self::TrendUp => '\u{e191}',     // trending-up
            Self::TrendDown => '\u{e190}',   // trending-down
            Self::Gauge => '\u{e1bf}',       // gauge
        };
        p.text(
            center,
            Align2::CENTER_CENTER,
            glyph,
            FontId::new(size, icon_family()),
            color,
        );
    }
    pub fn button(self, ui: &mut Ui, size: f32, active: bool, hint: &str) -> Response {
        self.button_or(ui, size, active, hint, |_, _| false)
    }

    /// The same, unless `other` draws something in the place of the icon.
    pub fn button_or(
        self,
        ui: &mut Ui,
        size: f32,
        active: bool,
        hint: &str,
        other: impl FnOnce(&Painter, Pos2) -> bool,
    ) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        let hot = resp.hovered() || resp.has_focus();
        choice_background(ui, r, &resp, active, Color32::TRANSPARENT);
        if other(ui.painter(), r.center()) {
            return named(resp, hint);
        }
        self.draw(
            ui.painter(),
            r.center(),
            if size >= 28. { 16. } else { 14. },
            if active {
                colors().accent
            } else if hot {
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
        return resp.tip(hint);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .tip(hint)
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
        "readme" | "readme.md" | "readme.txt" => return symbol(Icon::Info, colors().icon_primary),
        "cargo.toml" | "package.swift" => return symbol(Icon::Package, colors().icon_amber),
        "package.json" => return symbol(Icon::Package, colors().icon_yellow),
        "go.mod" | "pyproject.toml" | "setup.py" => {
            return symbol(Icon::Package, colors().icon_primary);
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
        "tsx" => ("TS", colors().icon_primary),
        "jsx" => ("JS", colors().icon_yellow),
        "swift" => ("S", colors().icon_amber),
        "css" => ("#", colors().icon_primary),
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
