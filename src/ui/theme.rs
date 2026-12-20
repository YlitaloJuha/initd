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
    pub blue: Color32,
    pub accent: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub red: Color32,
    pub select: Color32,
    pub code_bg: Color32,
    pub text_select: Color32,
    pub icon_blue: Color32,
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
    canvas: Color32::from_rgb(11, 12, 14),
    bar: Color32::from_rgb(17, 17, 17),
    surface: Color32::from_rgb(23, 23, 23),
    edge: Color32::from_rgb(32, 32, 32),
    border: Color32::from_rgb(48, 48, 48),
    hover: Color32::from_rgb(19, 19, 19),
    bubble: Color32::from_rgb(26, 41, 69),
    fg: Color32::from_rgb(245, 245, 245),
    muted: Color32::from_rgb(163, 163, 163),
    faint: Color32::from_rgb(129, 129, 129),
    blue: Color32::from_rgb(76, 181, 217),
    accent: Color32::from_rgb(52, 107, 241),
    good: Color32::from_rgb(143, 201, 143),
    warn: Color32::from_rgb(226, 192, 141),
    red: Color32::from_rgb(232, 120, 128),
    select: Color32::from_rgb(36, 36, 36),
    code_bg: Color32::from_rgb(16, 16, 16),
    text_select: Color32::from_rgb(52, 58, 71),
    icon_blue: Color32::from_rgb(81, 154, 186),
    icon_yellow: Color32::from_rgb(203, 203, 65),
    icon_amber: Color32::from_rgb(221, 161, 94),
    icon_purple: Color32::from_rgb(160, 116, 196),
    icon_red: Color32::from_rgb(224, 108, 117),
    icon_green: Color32::from_rgb(141, 193, 73),
    icon_pink: Color32::from_rgb(245, 83, 133),
    icon_slate: Color32::from_rgb(141, 163, 176),
    icon_neutral: Color32::from_rgb(140, 140, 140),
    claude: Color32::from_rgb(217, 119, 87),
    usage_claude: Color32::from_rgb(226, 138, 106),
    usage_codex: Color32::from_rgb(190, 193, 200),
};
const LIGHT: Colors = Colors {
    light: true,
    canvas: Color32::from_rgb(252, 252, 253),
    bar: Color32::from_rgb(255, 255, 255),
    surface: Color32::from_rgb(241, 242, 245),
    edge: Color32::from_rgb(228, 230, 235),
    border: Color32::from_rgb(198, 202, 209),
    hover: Color32::from_rgb(235, 237, 241),
    bubble: Color32::from_rgb(232, 239, 251),
    fg: Color32::from_rgb(25, 27, 33),
    muted: Color32::from_rgb(89, 94, 104),
    faint: Color32::from_rgb(104, 109, 119),
    blue: Color32::from_rgb(8, 104, 153),
    accent: Color32::from_rgb(36, 90, 220),
    good: Color32::from_rgb(35, 116, 71),
    warn: Color32::from_rgb(137, 84, 9),
    red: Color32::from_rgb(177, 33, 50),
    select: Color32::from_rgb(227, 231, 237),
    code_bg: Color32::from_rgb(243, 244, 247),
    text_select: Color32::from_rgb(195, 216, 251),
    icon_blue: Color32::from_rgb(20, 97, 148),
    icon_yellow: Color32::from_rgb(117, 98, 8),
    icon_amber: Color32::from_rgb(172, 75, 7),
    icon_purple: Color32::from_rgb(120, 68, 175),
    icon_red: Color32::from_rgb(176, 33, 44),
    icon_green: Color32::from_rgb(55, 112, 38),
    icon_pink: Color32::from_rgb(179, 41, 103),
    icon_slate: Color32::from_rgb(65, 94, 113),
    icon_neutral: Color32::from_rgb(94, 98, 106),
    claude: Color32::from_rgb(217, 119, 87),
    usage_claude: Color32::from_rgb(201, 98, 64),
    usage_codex: Color32::from_rgb(82, 86, 94),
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
        "py" | "pyi" | "pyw" | "pyx" => Some(("Py", colors().icon_blue, "Python")),
        "ts" | "mts" | "cts" => Some(("TS", colors().icon_blue, "TypeScript")),
        "js" | "mjs" | "cjs" => Some(("JS", colors().icon_yellow, "JavaScript")),
        "md" | "markdown" | "mdx" | "mdc" => Some(("MD", colors().icon_blue, "Markdown")),
        "c" => Some(("C", colors().icon_blue, "C")),
        "cpp" | "cc" | "cxx" | "c++" => Some(("C+", colors().icon_blue, "C++")),
        "h" | "hpp" | "hh" | "hxx" => Some(("H", colors().icon_purple, "C header")),
        "m" | "mm" => Some(("M", colors().icon_yellow, "Objective-C")),
        "cs" => Some(("C#", colors().icon_purple, "C#")),
        "go" => Some(("Go", colors().icon_blue, "Go")),
        "rs" => Some(("Rs", colors().icon_amber, "Rust")),
        "rb" | "erb" | "rake" | "gemspec" => Some(("Rb", colors().icon_red, "Ruby")),
        "kt" | "kts" => Some(("Kt", colors().icon_purple, "Kotlin")),
        "php" => Some(("P", colors().icon_purple, "PHP")),
        "lua" => Some(("Lu", colors().icon_blue, "Lua")),
        "r" => Some(("R", colors().icon_blue, "R")),
        "dart" => Some(("Dt", colors().icon_blue, "Dart")),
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

fn fonts(ctx: &Context) {
    use egui::{
        FontData, FontDefinitions,
        FontFamily::{Monospace, Proportional},
    };
    let mut defs = FontDefinitions::default();
    defs.families
        .insert(bold(), defs.families[&Proportional].clone());
    let path = if cfg!(windows) {
        PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
            .join("Fonts")
    } else {
        PathBuf::from("/System/Library/Fonts")
    };
    let faces = if cfg!(windows) {
        [
            ("segoeui.ttf", 0, Proportional),
            ("seguisb.ttf", 0, bold()),
            ("consola.ttf", 0, Monospace),
        ]
    } else {
        [
            ("SFNS.ttf", 0, Proportional),
            ("HelveticaNeue.ttc", 1, bold()),
            ("Menlo.ttc", 0, Monospace),
        ]
    };
    // Keep local fallbacks for symbols missing from the primary fonts.
    for (name, index, family) in faces {
        if let Ok(bytes) = std::fs::read(path.join(name)) {
            let mut font = FontData::from_owned(bytes);
            font.index = index;
            defs.font_data.insert(name.into(), font.into());
            defs.families
                .entry(family)
                .or_default()
                .insert(0, name.into());
        }
    }
    let mono = "JetBrains Mono";
    defs.font_data.insert(
        mono.into(),
        FontData::from_static(include_bytes!(
            "../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))
        .into(),
    );
    defs.families
        .get_mut(&Monospace)
        .unwrap()
        .insert(0, mono.into());
    ctx.set_fonts(defs);
}

pub fn configure(ctx: &Context) {
    fonts(ctx);
    // initd's own shortcuts change the scale, so the choice is saved.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    apply(ctx, &Appearance::default(), &[]);
}

/// Interface scale steps in percent, for Settings and the zoom shortcuts.
/// 150% still fits the narrowest layout on a common laptop screen.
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
    let zoom = f32::from(scale.clamp(SCALES[0], SCALES[SCALES.len() - 1])) / 100.;
    if (ctx.zoom_factor() - zoom).abs() < 0.001 {
        return;
    }
    ctx.set_zoom_factor(zoom);
    // Layouts are designed down to 790 by 570 points. Grow the smallest
    // window to match, but never beyond the screen.
    let mut min = egui::vec2(790., 570.) * zoom;
    if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
        min = min.min(screen * 0.9);
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(min));
}

pub(super) fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

// Each palette pairs two glow colors with a high-contrast button accent.
type Preset = (&'static str, [u8; 3], [u8; 3], [u8; 3]);
pub(super) const PRESETS: [Preset; 8] = [
    ("initd blue", [67, 134, 255], [67, 134, 255], [52, 107, 241]),
    ("Mint", [47, 191, 149], [63, 217, 174], [24, 125, 108]),
    ("Iris", [148, 154, 255], [125, 140, 251], [74, 79, 220]),
    ("Rose", [240, 86, 149], [220, 46, 130], [181, 43, 105]),
    ("Ocean", [58, 163, 216], [41, 158, 231], [21, 109, 188]),
    ("Amber", [234, 149, 66], [255, 144, 72], [173, 76, 15]),
    ("Ember", [252, 100, 67], [253, 107, 78], [187, 61, 34]),
    ("Graphite", [127, 140, 162], [152, 170, 193], [73, 89, 116]),
];

pub(super) fn theme_at(index: usize, custom: &[ThemePair]) -> ThemePair {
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
    let selected = theme_at(prefs.theme, custom);
    let tone = rgb(if light { selected.light } else { selected.dark });
    let mut accent = rgb(selected.accent);
    // Keep white control text legible even with a very bright custom color.
    let brightness = |v: Color32| v.r() as u32 * 3 + v.g() as u32 * 6 + v.b() as u32;
    if !light {
        while brightness(accent) < 760 {
            accent = mix(accent, Color32::WHITE, 0.12);
        }
    }
    // Relative luminance must use linear channels. Weighted sRGB bytes
    // underestimate saturated colors, particularly green.
    loop {
        let c = egui::Rgba::from(accent);
        let luminance = 0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b();
        if 1.05 / (luminance + 0.05) >= 4.5 {
            break;
        }
        accent = mix(accent, Color32::BLACK, 0.06);
    }
    c.accent = accent;
    if prefs.theme != 0 {
        c.bubble = mix(c.canvas, tone, if light { 0.19 } else { 0.29 });
    }
    c.blue = if light {
        mix(accent, Color32::BLACK, 0.12)
    } else {
        mix(tone, Color32::WHITE, 0.42)
    };
    c.text_select = mix(c.surface, tone, 0.27);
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
    v.panel_fill = colors().canvas;
    v.window_fill = colors().bar;
    v.window_stroke = Stroke::new(1_f32, colors().edge);
    v.extreme_bg_color = colors().canvas;
    v.faint_bg_color = colors().bar;
    v.selection.bg_fill = colors().text_select;
    v.weak_text_color = Some(colors().muted);
    v.code_bg_color = colors().code_bg;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.bg_fill = colors().canvas;
    v.selection.stroke = Stroke::new(1_f32, colors().fg);
    v.hyperlink_color = colors().blue;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, colors().edge);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, colors().fg);
    v.widgets.inactive.weak_bg_fill = colors().surface;
    v.widgets.inactive.bg_fill = colors().border;
    v.widgets.inactive.fg_stroke = Stroke::new(1_f32, colors().fg);
    v.widgets.hovered.weak_bg_fill = colors().edge;
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, colors().edge);
    v.widgets.active.weak_bg_fill = colors().select;
    v.widgets.active.bg_stroke = Stroke::new(1_f32, colors().accent);
    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(6., 6.);
    style.spacing.interact_size.y = 24.;
    style.spacing.button_padding = egui::vec2(8., 4.);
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

// A single background behind the entire window keeps the Swift gradient
// continuous through the tab strip, toolbar, side rails and rounded corners.
pub(super) fn frame_glow(ctx: &Context, desk: &Desk) {
    let window = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::background());
    let base = mix(colors().canvas, colors().edge, 0.32);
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
        .corner_radius(18)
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
        .corner_radius(9)
        .fill(colors().bar)
        .stroke(Stroke::new(1_f32, colors().edge))
}
pub fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).color(Color32::WHITE))
        .fill(colors().accent)
        .corner_radius(6)
}
pub fn row(ui: &mut Ui, name: impl Into<String>, selected: bool) -> egui::Response {
    let b =
        Button::new(RichText::new(name).color(if selected { colors().blue } else { colors().fg }))
            .frame(selected)
            .fill(if selected {
                colors().select
            } else {
                Color32::TRANSPARENT
            })
            .truncate();
    ui.add_sized([ui.available_width(), 27.], b)
}
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
pub fn shortcut(key: &str) -> String {
    if cfg!(target_os = "macos") {
        key.strip_prefix("Shift+")
            .map_or_else(|| format!("⌘{key}"), |k| format!("⇧⌘{k}"))
    } else {
        format!("Ctrl+{key}")
    }
}
