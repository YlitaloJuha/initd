use super::*;
// Shared by the original editor and this renderer. Imported at build time.
include!(concat!(env!("OUT_DIR"), "/swatches.rs"));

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
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
}
