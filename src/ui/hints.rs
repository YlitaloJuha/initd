//! Paint keycaps on top of existing controls without changing layout or hit targets.
use super::*;
use egui::{Align2, FontId, Id, Pos2, Rect, Response, Sense, StrokeKind, vec2};

const MOD: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl"
};
const INK: Color32 = Color32::from_rgb(201, 222, 255);
const FILL: Color32 = Color32::from_rgb(27, 55, 102);
const RIM: Color32 = Color32::from_rgb(82, 133, 216);

#[derive(Default, Clone, Copy)]
struct Hints {
    pinned: bool,
    visible: bool,
    workspace: bool,
}

fn id() -> Id {
    Id::new("shortcut hints")
}
fn state(ctx: &Context) -> Hints {
    ctx.data(|d| d.get_temp(id()).unwrap_or_default())
}

pub(super) fn begin(ctx: &Context, enabled: bool, workspace: bool) {
    let (focused, held, alt) = ctx.input(|i| (i.focused, i.modifiers.command, i.modifiers.alt));
    // Only ever true while initd's window is in front.
    let watched = ctx.data(|d| d.get_temp::<bool>(watched_id()).unwrap_or(false));
    let available = enabled && (focused || watched) && !egui::Popup::is_any_open(ctx);
    let pinned = available
        && state(ctx).pinned
        && !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    let visible = available && !alt && (held || watched || pinned);
    ctx.data_mut(|d| {
        d.insert_temp(
            id(),
            Hints {
                pinned,
                visible,
                workspace: visible && workspace,
            },
        )
    });
}

fn watched_id() -> Id {
    Id::new("ctrl held, from the key state")
}

/// Records whether Ctrl is held according to the key state, not the window's
/// key messages, and redraws so the hints follow straight away.
#[cfg(any(windows, test))]
pub(super) fn note_watched(ctx: &Context, held: bool) {
    ctx.data_mut(|d| d.insert_temp(watched_id(), held));
    ctx.request_repaint();
}

/// Decides from regular samples of the key state whether Ctrl is being held
/// on its own. Windows reports AltGr as Ctrl and Alt together, and its fake
/// Ctrl arrives a moment before the Alt, so Ctrl counts only once two samples
/// in a row saw it without Alt.
#[cfg(any(windows, test))]
#[derive(Default)]
struct CtrlWatch {
    streak: u8,
}

#[cfg(any(windows, test))]
impl CtrlWatch {
    fn sample(&mut self, front: bool, ctrl: bool, alt: bool) -> bool {
        self.streak = if front && ctrl && !alt {
            self.streak.saturating_add(1)
        } else {
            0
        };
        self.streak >= 2
    }
}

/// On Windows a lone Ctrl press can fail to reach the window's key messages
/// even though Windows has the key down (seen in a Parallels VM, where Ctrl
/// with a click worked and Ctrl alone did not). A small thread reads the key
/// state while initd is in front and wakes the interface when it changes.
#[cfg(windows)]
pub(super) fn watch_ctrl(ctx: &Context, window: isize) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    static STARTED: AtomicBool = AtomicBool::new(false);
    if window == 0 || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("ctrl watch".into())
        .spawn(move || {
            let mut watch = CtrlWatch::default();
            let mut shown = false;
            loop {
                let front = unsafe { GetForegroundWindow() }.0 as isize == window;
                let down = |key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe {
                    GetAsyncKeyState(i32::from(key.0)) < 0
                };
                let held = watch.sample(front, front && down(VK_CONTROL), front && down(VK_MENU));
                if held != shown {
                    shown = held;
                    note_watched(&ctx, held);
                }
                std::thread::sleep(std::time::Duration::from_millis(if front {
                    30
                } else {
                    250
                }));
            }
        });
    if spawned.is_err() {
        STARTED.store(false, Ordering::Relaxed);
    }
}

fn keycap(p: &egui::Painter, center: Pos2, key: &str, active: bool) {
    let font = FontId::new(if key == "⌘" { 13. } else { 11.5 }, bold());
    let (bg, rim, ink) = if active {
        (FILL, RIM, INK)
    } else {
        (colors().surface, Color32::from_gray(69), colors().muted)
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
                self.rect.center_bottom() - vec2(9., 2.)
            } else {
                self.rect.center_top() - vec2(0., 2.)
            };
            badge(&self.ctx, pos, key);
        }
        self
    }
}

pub(super) fn status(ui: &mut Ui) {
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
        INK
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
    if current.visible && ui.available_width() > 610. {
        ui.add_space(6.);
        if current.workspace {
            legend(ui, "B", "Sidebar");
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            legend(ui, "T", "New tab");
            legend(ui, "`", "Terminal");
        }
    }
}

fn legend(ui: &mut Ui, key: &str, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(17., 16.), Sense::hover());
    keycap(ui.painter(), rect.center(), key, true);
    ui.label(label(text).size(11.5));
    ui.add_space(4.);
}

#[cfg(test)]
mod tests {
    use super::CtrlWatch;

    #[test]
    fn a_lone_ctrl_counts_on_the_second_sample_and_altgr_never_does() {
        let mut watch = CtrlWatch::default();
        assert!(!watch.sample(true, true, false));
        assert!(watch.sample(true, true, false));
        assert!(watch.sample(true, true, false));
        assert!(!watch.sample(true, false, false), "released");

        // AltGr: Windows reports a fake Ctrl just before the Alt.
        let mut watch = CtrlWatch::default();
        assert!(!watch.sample(true, true, false));
        for _ in 0..5 {
            assert!(!watch.sample(true, true, true));
        }
        assert!(!watch.sample(true, true, false), "the count starts again");

        let mut watch = CtrlWatch::default();
        for _ in 0..3 {
            assert!(!watch.sample(false, true, false), "another app is in front");
        }
    }
}
