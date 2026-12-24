//! Paint keycaps on top of existing controls without changing layout or hit targets.
use super::*;
use egui::{Align2, FontId, Id, Pos2, Rect, Response, Sense, StrokeKind, vec2};

const MOD: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl"
};
// Control on both systems, while the other badges leave out the key held.
pub(super) const NEXT_TAB: &str = if cfg!(target_os = "macos") {
    "⌃Tab"
} else {
    "Tab"
};
const BACK: &str = if cfg!(target_os = "macos") {
    "⌥←"
} else {
    "Alt+←"
};
#[derive(Default, Clone, Copy)]
struct Hints {
    pinned: bool,
    visible: bool,
    workspace: bool,
    writing: bool,
}

fn id() -> Id {
    Id::new("shortcut hints")
}
fn state(ctx: &Context) -> Hints {
    ctx.data(|d| d.get_temp(id()).unwrap_or_default())
}

pub(super) fn begin(ctx: &Context, enabled: bool, workspace: bool, writing: bool) {
    let (focused, held, alt) = ctx.input(|i| (i.focused, i.modifiers.command, i.modifiers.alt));
    let available = enabled && focused && !egui::Popup::is_any_open(ctx);
    let pinned = available
        && state(ctx).pinned
        && !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    let visible = available && !alt && (held || pinned);
    ctx.data_mut(|d| {
        d.insert_temp(
            id(),
            Hints {
                pinned,
                visible,
                workspace: visible && workspace,
                writing,
            },
        )
    });
}

/// One press of exactly these keys, taken so that nothing else reacts to it.
/// `consume_key` also accepts a held key, extra Shift and AltGr on Windows.
pub(super) fn pressed(ctx: &Context, mods: egui::Modifiers, key: Key) -> bool {
    ctx.input_mut(|i| {
        let mut first = false;
        i.events.retain(|event| match event {
            egui::Event::Key {
                key: k,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if *k == key && modifiers.matches_exact(mods) => {
                first |= !repeat;
                false
            }
            _ => true,
        });
        first
    })
}

fn keycap(p: &egui::Painter, center: Pos2, key: &str, active: bool) {
    let font = FontId::new(
        match key {
            "⌘" => 13.,
            _ if key.starts_with("Shift+") || key.starts_with("Alt+") => 9.5,
            _ => 11.5,
        },
        bold(),
    );
    let (bg, rim, ink) = if active {
        (colors().accent, colors().fg, colors().on_accent)
    } else {
        (colors().surface, colors().border, colors().muted)
    };
    let text = p.layout_no_wrap(key.to_owned(), font, ink);
    let rect = Rect::from_center_size(center, vec2((text.size().x + 9.).max(17.), 16.));
    p.rect_filled(rect.expand(1.), 5., colors().canvas);
    p.rect(rect, 4., bg, Stroke::new(1_f32, rim), StrokeKind::Inside);
    p.galley(rect.center() - text.size() * 0.5, text, ink);
}

pub(super) fn badge(ctx: &Context, center: Pos2, key: &str) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id()));
    keycap(&p, center, key, true);
}

pub(super) fn workspace(ctx: &Context) -> bool {
    state(ctx).workspace
}

pub(super) fn visible(ctx: &Context) -> bool {
    state(ctx).visible
}

pub(super) trait KeyHint {
    fn hint(self, key: &str) -> Self;
    #[cfg(any(windows, target_os = "macos"))]
    fn panel_hint(self, key: &str, selected: bool) -> Self;
}

impl KeyHint for Response {
    fn hint(self, key: &str) -> Self {
        if self.enabled() && workspace(&self.ctx) {
            let r = self.rect;
            let pos = match key {
                "O" if r.width() > 80. => r.right_center() - vec2(15., 0.),
                "L" => r.left_bottom() + vec2(1., -2.),
                _ => r.right_bottom() - vec2(2., 2.),
            };
            badge(&self.ctx, pos, key);
        }
        self
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn panel_hint(self, key: &str, selected: bool) -> Self {
        if selected && self.enabled() && visible(&self.ctx) {
            let pos = if key == "Shift+B" {
                self.rect.center_bottom() + vec2(-3., 12.)
            } else {
                self.rect.center_top() - vec2(0., 2.)
            };
            badge(&self.ctx, pos, key);
        }
        self
    }
}

pub(super) fn status(ui: &mut Ui, closed: bool, back: bool) {
    let current = state(ui.ctx());
    let (r, response) = ui.allocate_exact_size(vec2(137., 20.), Sense::click());
    let response =
        art::named(response, "Show keyboard shortcuts").on_hover_text(if current.pinned {
            "Hide shortcut hints (Esc)".to_owned()
        } else {
            format!("Hold {MOD} to see shortcuts, or click to keep them visible")
        });
    let p = ui.painter();
    let ink = if response.hovered() || current.visible {
        colors().fg
    } else {
        colors().muted
    };
    let font = FontId::proportional(11.5);
    let start = r.left_center();
    p.text(
        start,
        Align2::LEFT_CENTER,
        if current.pinned { "Hide" } else { "Hold" },
        font.clone(),
        ink,
    );
    keycap(
        p,
        start + vec2(43., 0.),
        MOD,
        current.visible || response.hovered(),
    );
    p.text(
        start + vec2(63., 0.),
        Align2::LEFT_CENTER,
        if current.pinned {
            "shortcuts"
        } else {
            "for shortcuts"
        },
        font,
        ink,
    );
    if response.clicked() {
        ui.data_mut(|d| {
            d.insert_temp(
                id(),
                Hints {
                    pinned: !current.pinned,
                    ..current
                },
            )
        });
        ui.ctx().request_repaint();
    }
    let room = ui.available_width();
    if current.visible && room > 610. {
        ui.add_space(6.);
        if current.workspace {
            legend(ui, "B", if current.writing { "Bold" } else { "Sidebar" });
        }
        legend(ui, "F", "Find");
        let back = back && current.workspace && room > 810.;
        if room > if back { 960. } else { 880. } {
            legend(ui, "Shift+F", "Find in files");
        }
        if closed && room > 720. {
            legend(ui, "Shift+T", "Reopen");
        }
        if back {
            legend(ui, BACK, "Back");
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            legend(ui, "T", "New tab");
            legend(ui, "`", "Terminal");
        }
    }
}

fn legend(ui: &mut Ui, key: &str, text: &str) {
    let width = [17., 25., 42.][key.chars().count().min(3) - 1];
    let (rect, _) = ui.allocate_exact_size(vec2(width, 16.), Sense::hover());
    keycap(ui.painter(), rect.center(), key, true);
    ui.label(label(text).size(11.5));
    ui.add_space(4.);
}
