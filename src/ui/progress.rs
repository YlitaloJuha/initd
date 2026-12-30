//! What goes on after its page was closed: a line in the bar at the bottom while it runs, and a
//! notice once it is done.
use super::*;
use crate::ui::motion::bar;
use egui::{Sense, vec2};

/// The last notice about something that finished, which a second one joins while it still shows.
#[derive(Default)]
pub(super) struct Told {
    text: String,
    good: bool,
}

impl App {
    /// What runs, with the page that says more about it.
    fn under_way(&self) -> Vec<(String, Dialog)> {
        let mut all = vec![];
        for p in BOTH {
            let i = p as usize;
            let name = p.name();
            if self.setup.updating[i] {
                all.push((format!("Updating {name}…"), Dialog::Setup));
            } else if self.setup.replaced[i].is_some() {
                all.push((format!("Checking the new {name}…"), Dialog::Setup));
            }
            if self.setup.connections[i].running() {
                all.push((format!("Setting up {name}…"), Dialog::Connect(p)));
            }
            if let Some(text) = self.plugins.under_way(p) {
                all.push((text, Dialog::Plugins));
            }
        }
        all
    }

    /// The progress in the bar at the bottom. Nobody knows how long these take, so it only shows
    /// that they go on.
    pub(super) fn progress(&mut self, ui: &mut Ui) {
        let all = self.under_way();
        let Some((text, page)) = all.first() else {
            return;
        };
        let text = match all.len() {
            1 => text.clone(),
            n => format!("{text} +{}", n - 1),
        };
        let c = colors();
        let font = egui::FontId::proportional(11.5);
        let galley = ui.painter().layout_no_wrap(text.clone(), font, c.muted);
        // The smallest window has room for the bar alone.
        let named = ui.available_width() > 480. + galley.size().x;
        let mut size = vec2(bar::SIZE.x, 20.);
        if named {
            size.x += galley.size().x + 8.;
        }
        let (r, response) = ui.allocate_exact_size(size, Sense::click());
        let middle = r.left_center() + vec2(bar::SIZE.x / 2., 0.);
        bar::paint(ui.painter(), middle);
        if named {
            let ink = if response.hovered() || response.has_focus() {
                c.fg
            } else {
                c.muted
            };
            let at = r.right_center() - vec2(galley.size().x, galley.size().y / 2.);
            ui.painter()
                .galley_with_override_text_color(at, galley, ink);
        }
        let hint: Vec<_> = all.iter().map(|(text, _)| text.as_str()).collect();
        let hint = format!("{}\nClick for details", hint.join("\n"));
        if art::named(response, &text).tip(hint).clicked() {
            self.dialog = page.clone();
        }
        ui.add(
            egui::Separator::default()
                .vertical()
                .spacing(10.)
                .shrink(4.),
        );
    }

    /// Says that something is done which the person may have looked away from.
    pub(super) fn tell(&mut self, text: String, good: bool) {
        let told = &mut self.told;
        let on_show = !told.text.is_empty() && self.notice == told.text;
        // Longer than this it would be cut off, with the new line at its end.
        let fits = told.text.chars().count() + text.chars().count() < 500;
        *told = if on_show && fits {
            Told {
                text: format!("{}\n{text}", told.text),
                good: good && told.good,
            }
        } else if on_show && good && !told.good {
            // Good news does not push away what went wrong.
            return;
        } else {
            Told { text, good }
        };
        self.notice = told.text.clone();
    }

    /// Takes back what it said, because the same work starts again.
    pub(super) fn untell(&mut self) {
        if self.notice == self.told.text {
            self.notice.clear();
        }
    }

    /// Whether the notice on show has only good news.
    pub(super) fn cheerful(&self) -> bool {
        self.told.good && self.notice == self.told.text
    }

    /// The new version answered, or did not. The page of the providers says the same by itself.
    pub(super) fn updated(&mut self, p: Provider) {
        let i = p as usize;
        let Some(before) = self.setup.replaced[i].take() else {
            return;
        };
        if self.dialog == Dialog::Setup {
            return;
        }
        let name = p.name();
        let version = provider_status::version(&self.setup.info[i].version);
        if version.is_empty() {
            let text = format!(
                "The {name} updater finished, but its version could not be checked. See Settings → Providers."
            );
            self.tell(text, false);
        } else if version == provider_status::version(&before) {
            self.tell(
                format!(
                    "The {name} updater finished, but the version is still {version}. See Settings → Providers."
                ),
                false,
            );
        } else {
            self.tell(format!("{name} is updated to {version}."), true);
        }
    }
}
