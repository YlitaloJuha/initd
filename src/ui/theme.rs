use super::*;
use crate::store::{Appearance, Scheme, ThemePair};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Colors {
    pub light: bool,
    pub canvas: Color32,
    pub bar: Color32,
    pub surface: Color32,
    pub edge: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub bubble: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// Solid actions use contrasting ink. Selection fills are much quieter.
    pub accent: Color32,
    pub on_accent: Color32,
    pub control: Color32,
    pub detail: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub red: Color32,
    pub select: Color32,
    pub code_bg: Color32,
    pub text_select: Color32,
    pub icon_primary: Color32,
    pub icon_yellow: Color32,
    pub icon_amber: Color32,
    pub icon_purple: Color32,
    pub icon_red: Color32,
    pub icon_green: Color32,
    pub icon_pink: Color32,
    pub icon_slate: Color32,
    pub icon_neutral: Color32,
    /// Claude's own brand orange. OpenAI's mark is monochrome and uses `fg`.
    pub claude: Color32,
    /// Usage series: a warm clay for Claude and a neutral grey for Codex,
    /// matched in weight so neither provider dominates a chart.
    pub usage_claude: Color32,
    pub usage_codex: Color32,
}
const DARK: Colors = Colors {
    light: false,
    control: Color32::WHITE,
    detail: Color32::from_rgb(67, 134, 255),
    canvas: Color32::from_gray(10),
    bar: Color32::from_gray(18),
    surface: Color32::from_gray(29),
    edge: Color32::from_gray(40),
    border: Color32::from_gray(59),
    hover: Color32::from_gray(33),
    bubble: Color32::from_gray(35),
    fg: Color32::from_gray(245),
    muted: Color32::from_gray(167),
    faint: Color32::from_gray(143),
    accent: Color32::from_gray(255),
    on_accent: Color32::from_gray(20),
    good: Color32::from_rgb(143, 201, 143),
    warn: Color32::from_rgb(226, 192, 141),
    red: Color32::from_rgb(232, 120, 128),
    select: Color32::from_gray(48),
    code_bg: Color32::from_gray(20),
    text_select: Color32::from_gray(77),
    icon_primary: Color32::from_gray(178),
    icon_yellow: Color32::from_rgb(203, 203, 65),
    icon_amber: Color32::from_rgb(221, 161, 94),
    icon_purple: Color32::from_rgb(160, 116, 196),
    icon_red: Color32::from_rgb(224, 108, 117),
    icon_green: Color32::from_rgb(141, 193, 73),
    icon_pink: Color32::from_rgb(245, 83, 133),
    icon_slate: Color32::from_gray(166),
    icon_neutral: Color32::from_gray(166),
    claude: Color32::from_rgb(217, 119, 87),
    usage_claude: Color32::from_rgb(226, 138, 106),
    usage_codex: Color32::from_gray(193),
};
const LIGHT: Colors = Colors {
    light: true,
    control: Color32::from_gray(25),
    detail: Color32::from_rgb(17, 102, 255),
    canvas: Color32::from_gray(250),
    bar: Color32::from_gray(255),
    surface: Color32::from_gray(239),
    edge: Color32::from_gray(230),
    border: Color32::from_gray(211),
    hover: Color32::from_gray(241),
    bubble: Color32::from_gray(236),
    fg: Color32::from_gray(24),
    muted: Color32::from_gray(96),
    faint: Color32::from_gray(107),
    accent: Color32::from_gray(25),
    on_accent: Color32::from_gray(255),
    good: Color32::from_rgb(35, 116, 71),
    warn: Color32::from_rgb(137, 84, 9),
    red: Color32::from_rgb(177, 33, 50),
    select: Color32::from_gray(255),
    code_bg: Color32::from_gray(242),
    text_select: Color32::from_gray(209),
    icon_primary: Color32::from_gray(86),
    icon_yellow: Color32::from_rgb(117, 98, 8),
    icon_amber: Color32::from_rgb(172, 75, 7),
    icon_purple: Color32::from_rgb(120, 68, 175),
    icon_red: Color32::from_rgb(176, 33, 44),
    icon_green: Color32::from_rgb(55, 112, 38),
    icon_pink: Color32::from_rgb(179, 41, 103),
    icon_slate: Color32::from_gray(92),
    icon_neutral: Color32::from_gray(97),
    claude: Color32::from_rgb(217, 119, 87),
    usage_claude: Color32::from_rgb(201, 98, 64),
    usage_codex: Color32::from_gray(86),
};

// A render pass uses one palette across egui widgets and custom painters.
// Each render installs its own colors, including in parallel offscreen tests.
thread_local! { static CURRENT:Cell<Colors>=const {Cell::new(DARK)}; }

#[inline]
pub(super) fn colors() -> Colors {
    CURRENT.get()
}

pub fn language_tile(ext: &str) -> Option<(&'static str, Color32, &'static str)> {
    match ext {
        "py" | "pyi" | "pyw" | "pyx" => Some(("Py", colors().icon_primary, "Python")),
        "ts" | "mts" | "cts" => Some(("TS", colors().icon_primary, "TypeScript")),
        "js" | "mjs" | "cjs" => Some(("JS", colors().icon_yellow, "JavaScript")),
        "md" | "markdown" | "mdx" | "mdc" => Some(("MD", colors().icon_primary, "Markdown")),
        "c" => Some(("C", colors().icon_primary, "C")),
        "cpp" | "cc" | "cxx" | "c++" => Some(("C+", colors().icon_primary, "C++")),
        "h" | "hpp" | "hh" | "hxx" => Some(("H", colors().icon_purple, "C header")),
        "m" | "mm" => Some(("M", colors().icon_yellow, "Objective-C")),
        "cs" => Some(("C#", colors().icon_purple, "C#")),
        "go" => Some(("Go", colors().icon_primary, "Go")),
        "rs" => Some(("Rs", colors().icon_amber, "Rust")),
        "rb" | "erb" | "rake" | "gemspec" => Some(("Rb", colors().icon_red, "Ruby")),
        "kt" | "kts" => Some(("Kt", colors().icon_purple, "Kotlin")),
        "php" => Some(("P", colors().icon_purple, "PHP")),
        "lua" => Some(("Lu", colors().icon_primary, "Lua")),
        "r" => Some(("R", colors().icon_primary, "R")),
        "dart" => Some(("Dt", colors().icon_primary, "Dart")),
        "scala" | "sc" => Some(("Sc", colors().icon_red, "Scala")),
        "ex" | "exs" => Some(("Ex", colors().icon_purple, "Elixir")),
        "hs" => Some(("Hs", colors().icon_purple, "Haskell")),
        "zig" => Some(("Zg", colors().icon_amber, "Zig")),
        "vue" => Some(("V", colors().icon_green, "Vue")),
        "svelte" => Some(("S", colors().icon_red, "Svelte")),
        "tf" | "tfvars" => Some(("TF", colors().icon_purple, "Terraform")),
        "graphql" | "gql" => Some(("GQ", colors().icon_pink, "GraphQL")),
        "st" | "tcpou" => Some(("ST", colors().icon_red, "Structured Text")),
        _ => None,
    }
}

pub fn bold() -> egui::FontFamily {
    egui::FontFamily::Name("title".into())
}

const EMOJI: &str = "NotoEmoji-Regular";

type SystemFont = (&'static str, egui::FontFamily, egui::FontData);

/// The system's own fonts, read once and kept until initd closes. egui copies
/// a font that it is given to own, which would hold each in memory twice.
fn system_fonts() -> &'static [SystemFont] {
    use egui::FontFamily::{Monospace, Proportional};
    static FONTS: std::sync::OnceLock<Vec<SystemFont>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        let (path, faces) = if cfg!(windows) {
            let system = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
            let faces = [
                ("segoeui.ttf", 0, Proportional),
                ("seguisb.ttf", 0, bold()),
                ("consola.ttf", 0, Monospace),
            ];
            (PathBuf::from(system).join("Fonts"), faces)
        } else {
            let faces = [
                ("SFNS.ttf", 0, Proportional),
                ("HelveticaNeue.ttc", 1, bold()),
                ("Menlo.ttc", 0, Monospace),
            ];
            ("/System/Library/Fonts".into(), faces)
        };
        faces
            .into_iter()
            .filter_map(|(name, index, family)| {
                let bytes = std::fs::read(path.join(name)).ok()?;
                let mut font = egui::FontData::from_static(bytes.leak());
                font.index = index;
                Some((name, family, font))
            })
            .collect()
    })
}

fn fonts(ctx: &Context) {
    use egui::{
        FontData, FontDefinitions,
        FontFamily::{Monospace, Proportional},
        FontTweak,
    };
    let mut defs = FontDefinitions::default();
    // egui's fallbacks with a newer Noto Emoji, less the characters that a font before
    // them always has. egui draws each character by itself, so in this Noto Emoji what
    // only changes an emoji, as a skin tone does, has no width and no picture.
    let both = [Monospace, Proportional];
    for (name, data, scale, families) in [
        (
            "Hack",
            include_bytes!("../../assets/fonts/Hack-Regular.ttf").as_slice(),
            1.,
            &both[..1],
        ),
        (
            "Ubuntu-Light",
            include_bytes!("../../assets/fonts/Ubuntu-Light.ttf").as_slice(),
            1.,
            &both,
        ),
        (
            EMOJI,
            include_bytes!("../../assets/fonts/NotoEmoji-Regular.ttf").as_slice(),
            0.81,
            &both,
        ),
        (
            "emoji-icon-font",
            include_bytes!("../../assets/fonts/emoji-icon-font.ttf").as_slice(),
            0.9,
            &both,
        ),
    ] {
        let tweak = FontTweak {
            scale,
            ..Default::default()
        };
        let font = FontData::from_static(data).tweak(tweak);
        defs.font_data.insert(name.into(), font.into());
        for family in families {
            let names = defs.families.entry(family.clone()).or_default();
            names.push(name.into());
        }
    }
    defs.families
        .insert(bold(), defs.families[&Proportional].clone());
    // Keep local fallbacks for letters and symbols missing from the primary fonts.
    for (name, family, font) in system_fonts() {
        defs.font_data.insert((*name).into(), font.clone().into());
        let names = defs.families.entry(family.clone()).or_default();
        names.insert(0, (*name).into());
    }
    // Segoe UI places a keycap beside its digit instead of around it.
    if cfg!(windows) {
        for family in [Proportional, bold()] {
            let names = defs.families.get_mut(&family).unwrap();
            names.retain(|name| name != EMOJI);
            names.insert(0, EMOJI.into());
        }
    }
    // Keep platform fallback glyphs for names, paths and non-Latin scripts.
    // Inter is bundled so Windows and macOS measure each control consistently.
    let mono = "JetBrains Mono";
    for (name, data, family) in [
        (
            "Inter",
            include_bytes!("../../assets/fonts/Inter-Regular.ttf").as_slice(),
            Proportional,
        ),
        (
            "Inter Medium",
            include_bytes!("../../assets/fonts/Inter-Medium.ttf").as_slice(),
            bold(),
        ),
        (
            "Lucide",
            include_bytes!("../../assets/fonts/Lucide.ttf").as_slice(),
            art::icon_family(),
        ),
        (
            mono,
            include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf").as_slice(),
            Monospace,
        ),
    ] {
        defs.font_data
            .insert(name.into(), FontData::from_static(data).into());
        defs.families
            .entry(family)
            .or_default()
            .insert(0, name.into());
    }
    // Ensure the same fallback for paths, arrows and shortcuts in headings.
    for family in [Proportional, bold()] {
        defs.families.get_mut(&family).unwrap().push(mono.into());
    }
    ctx.set_fonts(defs);
}

pub fn configure(ctx: &Context) {
    fonts(ctx);
    // initd's own shortcuts change the scale, so the choice is saved.
    // Set the starting scale before the first viewport has a previous size.
    // Later changes go through set_zoom_factor to rescale the current viewport.
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
        o.zoom_factor = BASE_ZOOM;
    });
    apply(ctx, &Appearance::default(), &[]);
}

/// 100% in Settings is the former 110% size, independent of display DPI.
pub(super) const BASE_ZOOM: f32 = 1.1;
/// Relative steps shared by Settings and the keyboard shortcuts.
pub(super) const SCALES: [u8; 6] = [80, 90, 100, 110, 125, 150];

/// The next step up or down from `scale`, or 100% for `None`.
pub(super) fn scale_step(scale: u8, up: Option<bool>) -> u8 {
    match up {
        None => Some(100),
        Some(true) => SCALES.into_iter().find(|&s| s > scale),
        Some(false) => SCALES.into_iter().rev().find(|&s| s < scale),
    }
    .unwrap_or(scale)
}

fn apply_scale(ctx: &Context, scale: u8) {
    let zoom = BASE_ZOOM * f32::from(scale.clamp(SCALES[0], SCALES[SCALES.len() - 1])) / 100.;
    let current = ctx.zoom_factor();
    if (current - zoom).abs() < 0.001 && ctx.cumulative_frame_nr() != 0 {
        return;
    }
    ctx.set_zoom_factor(zoom);
    // The window backend converts this command using the current scale.
    // Only compensate for the change that takes effect next frame.
    let mut min = egui::vec2(790., 570.) * (zoom / current);
    if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
        min = min.min(screen * 0.9);
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(min));
}

pub(super) fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// Preserve existing theme indices and custom swatches. Keep control highlights
// independent of the selected frame and illustration colors.
type Preset = (&'static str, [u8; 3], [u8; 3], [u8; 3]);
pub(super) const PRESETS: [Preset; 8] = [
    ("Neutral", [202; 3], [68; 3], [52; 3]),
    ("Mint", [47, 191, 149], [63, 217, 174], [24, 125, 108]),
    ("Iris", [148, 154, 255], [125, 140, 251], [74, 79, 220]),
    ("Rose", [240, 86, 149], [220, 46, 130], [181, 43, 105]),
    ("Ocean", [58, 163, 216], [41, 158, 231], [21, 109, 188]),
    ("Amber", [234, 149, 66], [255, 144, 72], [173, 76, 15]),
    ("Ember", [252, 100, 67], [253, 107, 78], [187, 61, 34]),
    ("Graphite", [135; 3], [154; 3], [79; 3]),
];

// Keep persisted custom theme indices (8 and above) stable.
pub(super) const JETBRAINS_GREY: usize = 0xffff;

pub(super) fn theme_at(index: usize, custom: &[ThemePair]) -> ThemePair {
    if index == JETBRAINS_GREY {
        return ThemePair {
            name: "JetBrains Grey".into(),
            light: [144; 3],
            dark: [111; 3],
            accent: [69; 3],
        };
    }
    if let Some(theme) = index.checked_sub(PRESETS.len()).and_then(|i| custom.get(i)) {
        return theme.clone();
    }
    let (name, light, dark, accent) = *PRESETS.get(index).unwrap_or(&PRESETS[0]);
    ThemePair {
        name: name.to_owned(),
        light,
        dark,
        accent,
    }
}

pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| (x as f32 * (1. - t) + y as f32 * t).round() as u8;
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}
/// A provider's series colour in usage charts, bars and dots.
pub(super) fn provider_ink(p: Provider) -> Color32 {
    match p {
        Provider::Claude => colors().usage_claude,
        Provider::Codex => colors().usage_codex,
    }
}
/// Text ink blended into the dialog fill, for the grey steps of stacked bars.
pub(super) fn ink(share: f32) -> Color32 {
    mix(colors().bar, colors().fg, share)
}

pub(super) fn apply(ctx: &Context, prefs: &Appearance, custom: &[ThemePair]) {
    apply_scale(ctx, prefs.scale);
    let light = match prefs.scheme {
        Scheme::Light => true,
        Scheme::Dark => false,
        Scheme::System => ctx.system_theme() == Some(egui::Theme::Light),
    };
    let mut c = if light { LIGHT } else { DARK };
    if prefs.theme == JETBRAINS_GREY {
        let gray = Color32::from_gray;
        c = if light {
            Colors {
                canvas: gray(255),
                bar: gray(248),
                surface: gray(238),
                edge: gray(223),
                border: gray(198),
                hover: gray(231),
                bubble: gray(234),
                fg: gray(30),
                code_bg: gray(243),
                text_select: gray(204),
                ..c
            }
        } else {
            Colors {
                canvas: gray(31),
                bar: gray(44),
                surface: gray(37),
                edge: gray(56),
                border: gray(75),
                hover: gray(55),
                bubble: gray(54),
                fg: gray(232),
                muted: gray(181),
                faint: gray(155),
                select: gray(68),
                code_bg: gray(39),
                text_select: gray(87),
                ..c
            }
        }
    }
    // Keep the workspace neutral. Settings controls share the Git and Flick accent.
    // Avoid allocating a theme name on every frame.
    if prefs.theme != 0 && prefs.theme != JETBRAINS_GREY {
        let tone = if let Some(&(_, _, dark, accent)) = PRESETS.get(prefs.theme) {
            Some(if light { accent } else { dark })
        } else {
            custom
                .get(prefs.theme - PRESETS.len())
                .map(|pair| if light { pair.accent } else { pair.dark })
        };
        if let Some(tone) = tone {
            c.detail = rgb(tone);
            c.control = c.detail;
            // Keep custom colors distinguishable from the track and thumb.
            for i in 1..=10 {
                if (c.control.intensity() - c.bar.intensity()).abs() >= 0.35 {
                    break;
                }
                c.control = mix(c.detail, c.accent, i as f32 / 10.);
            }
        }
    }
    CURRENT.set(c);
    let state = (c, prefs.reduce_motion, prefs.code_size);
    let changed = ctx.data_mut(|d| {
        let id = egui::Id::new("initd palette");
        if d.get_temp(id) == Some(state) {
            false
        } else {
            d.insert_temp(id, state);
            true
        }
    });
    if !changed {
        return;
    }
    let mut style = egui::Style::default();
    let mut v = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = c.canvas;
    v.window_fill = c.bar;
    v.window_stroke = Stroke::new(1_f32, c.edge);
    v.window_corner_radius = egui::CornerRadius::same(10);
    v.menu_corner_radius = egui::CornerRadius::same(8);
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 9],
        blur: 26,
        spread: 0,
        color: Color32::from_black_alpha(if light { 40 } else { 124 }),
    };
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 14],
        blur: 42,
        spread: 0,
        color: Color32::from_black_alpha(if light { 42 } else { 158 }),
    };
    v.extreme_bg_color = c.canvas;
    v.faint_bg_color = c.bar;
    v.selection.bg_fill = c.text_select;
    v.selection.stroke = Stroke::new(1_f32, c.fg);
    v.weak_text_color = Some(c.muted);
    v.code_bg_color = c.code_bg;
    v.hyperlink_color = c.accent;
    v.warn_fg_color = c.warn;
    v.error_fg_color = c.red;
    v.text_cursor.stroke = Stroke::new(1.5_f32, c.accent);
    // egui uses different fills for buttons and for e.g. slider handles.
    // Set every state, including open menus, so no toolkit colors bleed in.
    for (widget, weak, solid, edge) in [
        (&mut v.widgets.noninteractive, c.bar, c.canvas, c.edge),
        (&mut v.widgets.inactive, c.bar, c.border, c.edge),
        (&mut v.widgets.hovered, c.hover, c.hover, c.border),
        (&mut v.widgets.active, c.select, c.select, c.faint),
        (&mut v.widgets.open, c.select, c.select, c.border),
    ] {
        widget.corner_radius = egui::CornerRadius::same(5);
        widget.expansion = 0.;
        widget.weak_bg_fill = weak;
        widget.bg_fill = solid;
        widget.bg_stroke = Stroke::new(1_f32, edge);
        widget.fg_stroke = Stroke::new(1_f32, c.fg);
    }
    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(6., 6.);
    style.spacing.interact_size.y = 24.;
    style.spacing.button_padding = egui::vec2(8., 4.);
    style.spacing.menu_margin = egui::Margin::same(4);
    style.spacing.window_margin = egui::Margin::same(16);
    style.animation_time = if prefs.reduce_motion { 0. } else { 0.07 };
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(12.));
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::monospace(prefs.code_size as f32),
    );
    let style = std::sync::Arc::new(style);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

// A single background behind the entire window keeps the gradient
// continuous through the tab strip, toolbar, side rails and rounded corners.
pub(super) fn frame_glow(ctx: &Context, desk: &Desk) {
    let window = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::background());
    let base = mix(colors().canvas, colors().edge, 0.29);
    painter.rect_filled(window, 0., base);
    let prefs = desk.appearance;
    if prefs.glow == 0 {
        return;
    }
    let origin = window.left_top();
    let radius = window.width().max(790.) * 0.55;
    let pair = theme_at(prefs.theme, &desk.themes);
    let tint = rgb(if colors().light {
        pair.light
    } else {
        pair.dark
    });
    let strength = if colors().light { 0.26 } else { 0.32 } * prefs.glow as f32 / 100.;
    let mut mesh = egui::Mesh::default();
    let steps = 24;
    for i in 0..=steps {
        let dir = egui::Vec2::angled(std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32);
        for (r, opacity) in [(0., 1.), (0.45, 0.35), (1., 0.)] {
            mesh.colored_vertex(
                origin + dir * (radius * r),
                mix(base, tint, strength * opacity),
            );
        }
        if i > 0 {
            let j = (i - 1) * 3;
            mesh.add_triangle(j, j + 1, j + 4);
            mesh.add_triangle(j + 1, j + 2, j + 4);
            mesh.add_triangle(j + 2, j + 4, j + 5);
        }
    }
    painter.add(mesh);
}

pub(super) fn chat_frame() -> Frame {
    Frame::new()
        .fill(colors().canvas)
        .corner_radius(10)
        .stroke(Stroke::new(1_f32, colors().edge))
}
/// Side panels share the chat card's corners. The inset keeps square tabs,
/// rows and a native browser view inside the curve, and the gutter keeps
/// two neighbouring cards from running their edges together.
pub(super) fn side_frame(fill: Color32, gutter: egui::Margin) -> Frame {
    chat_frame().fill(fill).inner_margin(6).outer_margin(gutter)
}
pub fn label(text: impl Into<String>) -> RichText {
    RichText::new(text).color(colors().muted).size(12.)
}
pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .family(bold())
        .size(16.)
        .color(colors().fg)
}
pub fn card() -> Frame {
    Frame::new()
        .inner_margin(12)
        .corner_radius(8)
        .fill(colors().bar)
        .stroke(Stroke::new(1_f32, colors().edge))
}
/// Match hand-painted options to the palette used by standard buttons.
/// Return the fill so icons with cutouts can use the same background.
pub(super) fn choice_background(
    ui: &Ui,
    rect: egui::Rect,
    response: &egui::Response,
    selected: bool,
    base: Color32,
) -> Color32 {
    let c = colors();
    let hot = response.hovered() || response.has_focus();
    let fill = if selected || response.is_pointer_button_down_on() {
        c.select
    } else if hot {
        c.hover
    } else {
        base
    };
    let stroke = if response.has_focus() {
        Stroke::new(1.5_f32, c.accent)
    } else if selected && c.light {
        Stroke::new(1_f32, c.border)
    } else if base != Color32::TRANSPARENT && !hot {
        Stroke::new(1_f32, c.edge)
    } else {
        Stroke::NONE
    };
    if fill != Color32::TRANSPARENT || stroke != Stroke::NONE {
        ui.painter()
            .rect(rect, 4., fill, stroke, egui::StrokeKind::Inside);
    }
    fill
}
pub(super) fn choice_button<'a>(selected: bool, text: impl egui::IntoAtoms<'a>) -> Button<'a> {
    let c = colors();
    let button = Button::new(text).selected(selected);
    if selected {
        // The extra edge distinguishes a white selection on a white page.
        button
            .fill(c.select)
            .stroke(Stroke::new(1_f32, if c.light { c.faint } else { c.border }))
    } else {
        button
    }
}

/// Standalone alternatives get the same frame and focus treatment as actions.
/// Dropdown entries still use their menu's selection style.
pub(super) fn choice<'a, T: PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    value: T,
    text: impl egui::IntoAtoms<'a>,
) -> egui::Response {
    let selected = *current == value;
    let mut response = ui.add(choice_button(selected, text));
    if response.clicked() && !selected {
        *current = value;
        response.mark_changed();
    }
    response
}

pub(super) fn toggle<'a>(
    ui: &mut Ui,
    value: &mut bool,
    text: impl egui::IntoAtoms<'a>,
) -> egui::Response {
    let mut response = ui.add(choice_button(*value, text));
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response
}

/// Keep check marks for explicit consent and multi-selection. A smaller
/// corner radius keeps the square distinct from a single-choice radio.
pub(super) fn checkbox<'a>(
    ui: &mut Ui,
    checked: &'a mut bool,
    text: impl egui::IntoAtoms<'a>,
) -> egui::Response {
    ui.scope(|ui| {
        let c = colors();
        let widgets = &mut ui.visuals_mut().widgets;
        for w in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            w.corner_radius = egui::CornerRadius::same(4);
            w.bg_fill = if *checked { c.select } else { c.bar };
            w.fg_stroke.width = 1.6;
            // An empty box needs an edge that stands out from what is behind it.
            let edge = if *checked { c.accent } else { c.muted };
            w.bg_stroke = Stroke::new(1_f32, edge);
        }
        ui.checkbox(checked, text)
    })
    .inner
}

/// Keep the native button's sizing, focus behavior and accessibility node.
/// An explicit Button::fill would disable hover and press feedback.
pub(super) struct ActionButton {
    button: Button<'static>,
    fill: Color32,
}

impl ActionButton {
    pub(super) fn min_size(mut self, size: egui::Vec2) -> Self {
        self.button = self.button.min_size(size);
        self
    }
}

impl egui::Widget for ActionButton {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let c = colors();
        let original = ui.visuals().widgets.clone();
        let v = &mut ui.visuals_mut().widgets;
        for (state, amount) in [
            (&mut v.inactive, 0.),
            (&mut v.hovered, 0.10),
            (&mut v.active, 0.18),
        ] {
            state.weak_bg_fill = mix(self.fill, c.bar, amount);
            state.bg_stroke = Stroke::NONE;
        }
        let response = ui.add(self.button);
        ui.visuals_mut().widgets = original;
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect.expand(2.),
                7.,
                Stroke::new(1_f32, c.accent),
                egui::StrokeKind::Middle,
            );
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

pub(super) fn primary(text: &str) -> ActionButton {
    ActionButton {
        button: Button::new(RichText::new(text).family(bold()).color(colors().on_accent)),
        fill: colors().accent,
    }
}
pub(super) fn danger(text: &str) -> ActionButton {
    ActionButton {
        button: Button::new(RichText::new(text).family(bold()).color(Color32::WHITE)),
        fill: Color32::from_rgb(170, 34, 49),
    }
}
/// Whether this is the second click of a double-click, or the third.
pub(super) fn repeated(ui: &Ui) -> bool {
    let button = egui::PointerButton::Primary;
    ui.input(|i| i.pointer.button_double_clicked(button) || i.pointer.button_triple_clicked(button))
}
/// Whether this click belongs to a double-click that began on what stood at `place` before
/// `what`. A click on `what` itself counts, however fast others follow it, but not in the
/// first `pause`: two slow clicks are no double-click to egui.
pub(super) fn repeated_on_another(
    ui: &Ui,
    place: egui::Id,
    what: impl std::hash::Hash,
    pause: f64,
) -> bool {
    let (what, now) = (egui::Id::new(what), ui.input(|i| i.time));
    let since = ui.data_mut(|d| {
        // Before the first one there was nothing to click.
        let last = d.get_temp_mut_or(place, (what, now - pause));
        if last.0 != what {
            *last = (what, now);
        }
        last.1
    });
    now < since + pause || repeated(ui) && now < since + 1.
}
pub(super) fn section(ui: &mut Ui, heading: &str) {
    ui.add_space(5.);
    ui.label(
        RichText::new(heading)
            .family(bold())
            .size(13.)
            .color(colors().fg),
    );
}
pub(super) fn inset() -> Frame {
    card()
        .fill(mix(colors().canvas, colors().accent, 0.045))
        .inner_margin(10)
}
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
pub fn shortcut(key: &str) -> String {
    if cfg!(target_os = "macos") {
        match key.split_once('+') {
            Some(("Shift", key)) => format!("⇧⌘{key}"),
            Some(("Alt", key)) => format!("⌥⌘{key}"),
            _ => format!("⌘{key}"),
        }
    } else {
        format!("Ctrl+{key}")
    }
}
