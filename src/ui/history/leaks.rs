//! What looks like a key or password in commits, with a way to say that it is none.
use super::*;
use crate::{
    secrets::{Fine, Id},
    workspace::leaks::{Report, Text},
};

/// What the person says about one of them.
pub(super) enum Mark {
    Fine(Id),
    /// Show the changes of this file.
    Show(String),
}

const LISTED: usize = 100;
const ROW: f32 = 24.;

/// The room that all of it takes.
pub(super) fn height(report: &Report) -> f32 {
    let rows = report.leaks.len().min(LISTED) + usize::from(report.leaks.len() > LISTED);
    let unread = report.unread.len().min(LISTED);
    (rows + unread + usize::from(unread > 0)) as f32 * ROW
}

fn width(ui: &Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(text.into(), font, colors().fg);
    text.size().x
}

/// With `commits` each row says in which one it is. Without, a row leads to its file.
pub(super) fn show(
    ui: &mut Ui,
    id: (&str, &Path),
    report: &Report,
    commits: bool,
    most: f32,
) -> Option<Mark> {
    let mut mark = None;
    let side = egui::Layout::right_to_left(egui::Align::Center);
    let line = |ui: &mut Ui, text: &str| {
        ui.add(egui::Label::new(label(text)).truncate())
            .on_hover_text(text);
    };
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(most)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            for leak in report.leaks.iter().take(LISTED) {
                let row = vec2(ui.available_width(), ROW - 2.);
                ui.allocate_ui_with_layout(row, side, |ui| {
                    // The next row takes the place of this one.
                    if ui.small_button("Not a secret").clicked() && !repeated(ui) {
                        mark = Some(Mark::Fine(leak.id));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let id = match commits {
                            true => format!("{}   ", &leak.commit[..7]),
                            false => String::new(),
                        };
                        let place = leak.place();
                        let text = format!("{id}{place}   {}", leak.kind);
                        let (mut shown, mut rest) = (text.clone(), &*place);
                        // The end of a long path says more than its start.
                        while matches!(leak.text, Text::File(_))
                            && let Some((_, end)) = rest.split_once('/')
                            && width(ui, &shown) > ui.available_width()
                        {
                            rest = end;
                            shown = format!("{id}…/{end}   {}", leak.kind);
                        }
                        let shown = egui::Label::new(shown).truncate();
                        match &leak.text {
                            Text::File(file) if !commits => {
                                if ui
                                    .add(shown.sense(Sense::click()))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(&text)
                                    .clicked()
                                {
                                    mark = Some(Mark::Show(file.clone()));
                                }
                            }
                            _ => {
                                ui.add(shown).on_hover_text(&text);
                            }
                        }
                    });
                });
            }
            let n = report.leaks.len();
            if report.more {
                line(ui, &format!("More than {n} in all"));
            } else if n > LISTED {
                line(ui, &format!("and {} more", n - LISTED));
            }
            if !report.unread.is_empty() {
                ui.colored_label(colors().warn, "Not checked for keys and passwords");
                for text in report.unread.iter().take(LISTED) {
                    line(ui, text);
                }
            }
        });
    mark
}

impl App {
    /// Remember that this is no secret, and no longer hold anything for it.
    pub(super) fn not_secret(&mut self, id: Id) {
        if let Err(e) = Fine::add(&self.store.dir, id) {
            self.notice = format!("Could not remember that. {e:#}");
            return;
        }
        self.drafts.values_mut().for_each(|draft| draft.forget(id));
        self.pushes.values_mut().for_each(|push| push.forget(id));
    }
}
