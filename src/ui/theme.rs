use super::*;
// Desktop palette and language tiles.
pub const CANVAS: Color32 = Color32::from_rgb(0, 0, 0);
pub const BAR: Color32 = Color32::from_rgb(17, 17, 17);
pub const SURFACE: Color32 = Color32::from_rgb(23, 23, 23);
pub const EDGE: Color32 = Color32::from_rgb(32, 32, 32);
pub const BORDER: Color32 = Color32::from_rgb(48, 48, 48);
pub const HOVER: Color32 = Color32::from_rgb(19, 19, 19);
// Your own messages in the conversation: the accent, dimmed for long text.
pub const BUBBLE: Color32 = Color32::from_rgb(28, 48, 98);
pub const FG: Color32 = Color32::from_rgb(245, 245, 245);
pub const MUTED: Color32 = Color32::from_rgb(163, 163, 163);
pub const FAINT: Color32 = Color32::from_rgb(129, 129, 129);
pub const BLUE: Color32 = Color32::from_rgb(76, 181, 217);
pub const ACCENT: Color32 = Color32::from_rgb(52, 107, 241);
pub const GOOD: Color32 = Color32::from_rgb(143, 201, 143);
pub const WARN: Color32 = Color32::from_rgb(226, 192, 141);
pub const RED: Color32 = Color32::from_rgb(232, 120, 128);
pub const SELECT: Color32 = Color32::from_rgb(36, 36, 36);
pub const CODE_BG: Color32 = Color32::from_rgb(16, 16, 16);
pub const TEXT_SELECT: Color32 = Color32::from_rgb(52, 58, 71);
pub const ICON_BLUE: Color32 = Color32::from_rgb(81, 154, 186);
pub const ICON_YELLOW: Color32 = Color32::from_rgb(203, 203, 65);
pub const ICON_AMBER: Color32 = Color32::from_rgb(221, 161, 94);
pub const ICON_PURPLE: Color32 = Color32::from_rgb(160, 116, 196);
pub const ICON_RED: Color32 = Color32::from_rgb(224, 108, 117);
pub const ICON_GREEN: Color32 = Color32::from_rgb(141, 193, 73);
pub const ICON_PINK: Color32 = Color32::from_rgb(245, 83, 133);
pub const ICON_SLATE: Color32 = Color32::from_rgb(141, 163, 176);
pub const ICON_NEUTRAL: Color32 = Color32::from_rgb(140, 140, 140);
pub fn language_tile(ext: &str) -> Option<(&'static str, Color32, &'static str)> {
    match ext {
        "py" | "pyi" | "pyw" | "pyx" => Some(("Py", ICON_BLUE, "Python")),
        "ts" | "mts" | "cts" => Some(("TS", ICON_BLUE, "TypeScript")),
        "js" | "mjs" | "cjs" => Some(("JS", ICON_YELLOW, "JavaScript")),
        "md" | "markdown" | "mdx" | "mdc" => Some(("MD", ICON_BLUE, "Markdown")),
        "c" => Some(("C", ICON_BLUE, "C")),
        "cpp" | "cc" | "cxx" | "c++" => Some(("C+", ICON_BLUE, "C++")),
        "h" | "hpp" | "hh" | "hxx" => Some(("H", ICON_PURPLE, "C header")),
        "m" | "mm" => Some(("M", ICON_YELLOW, "Objective-C")),
        "cs" => Some(("C#", ICON_PURPLE, "C#")),
        "go" => Some(("Go", ICON_BLUE, "Go")),
        "rs" => Some(("Rs", ICON_AMBER, "Rust")),
        "rb" | "erb" | "rake" | "gemspec" => Some(("Rb", ICON_RED, "Ruby")),
        "kt" | "kts" => Some(("Kt", ICON_PURPLE, "Kotlin")),
        "php" => Some(("P", ICON_PURPLE, "PHP")),
        "lua" => Some(("Lu", ICON_BLUE, "Lua")),
        "r" => Some(("R", ICON_BLUE, "R")),
        "dart" => Some(("Dt", ICON_BLUE, "Dart")),
        "scala" | "sc" => Some(("Sc", ICON_RED, "Scala")),
        "ex" | "exs" => Some(("Ex", ICON_PURPLE, "Elixir")),
        "hs" => Some(("Hs", ICON_PURPLE, "Haskell")),
        "zig" => Some(("Zg", ICON_AMBER, "Zig")),
        "vue" => Some(("V", ICON_GREEN, "Vue")),
        "svelte" => Some(("S", ICON_RED, "Svelte")),
        "tf" | "tfvars" => Some(("TF", ICON_PURPLE, "Terraform")),
        "graphql" | "gql" => Some(("GQ", ICON_PINK, "GraphQL")),
        "st" | "tcpou" => Some(("ST", ICON_RED, "Structured Text")),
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
    // Load only local system fonts. Keep the existing fallback stack for
    // missing faces, symbols and environments without desktop fonts.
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
    ctx.set_fonts(defs);
}

pub fn configure(ctx: &Context) {
    fonts(ctx);
    let mut style = egui::Style::default();
    let mut v = egui::Visuals::dark();
    v.panel_fill = CANVAS;
    v.window_fill = BAR;
    v.window_stroke = Stroke::new(1_f32, EDGE);
    v.extreme_bg_color = CANVAS;
    v.faint_bg_color = BAR;
    v.selection.bg_fill = TEXT_SELECT;
    v.weak_text_color = Some(MUTED);
    v.code_bg_color = CODE_BG;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.bg_fill = CANVAS;
    v.selection.stroke = Stroke::new(1_f32, FG);
    v.hyperlink_color = BLUE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, EDGE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, FG);
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_fill = BORDER;
    v.widgets.inactive.fg_stroke = Stroke::new(1_f32, FG);
    v.widgets.hovered.weak_bg_fill = EDGE;
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, EDGE);
    v.widgets.active.weak_bg_fill = SELECT;
    v.widgets.active.bg_stroke = Stroke::new(1_f32, ACCENT);
    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(6., 6.);
    style.spacing.interact_size.y = 24.;
    style.spacing.button_padding = egui::vec2(8., 4.);
    style.spacing.window_margin = egui::Margin::same(16);
    style.animation_time = 0.07;
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(12.));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.5));
    ctx.set_style(style);
}
pub fn label(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(12.)
}
pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).family(bold()).size(16.).color(FG)
}
pub fn card() -> Frame {
    Frame::new()
        .inner_margin(12)
        .corner_radius(9)
        .fill(BAR)
        .stroke(Stroke::new(1_f32, EDGE))
}
pub fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).color(Color32::WHITE))
        .fill(ACCENT)
        .corner_radius(6)
}
pub fn row(ui: &mut Ui, name: impl Into<String>, selected: bool) -> egui::Response {
    let b = Button::new(RichText::new(name).color(if selected { BLUE } else { FG }))
        .frame(selected)
        .fill(if selected {
            SELECT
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
