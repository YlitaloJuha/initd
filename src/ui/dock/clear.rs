//! Removing what sites have saved, from the browser settings.
use super::*;
use crate::shared;

pub(super) fn show(ui: &mut Ui) {
    offer(ui, confirmed, shared::forget, |done| {
        let dir = crate::store::Store::path()?;
        webview::clear_website_data(&dir.join(webview::PROFILE), done)
    });
}

/// `sure` asks the user, and only a yes gets to `clear`. `forget` opens the
/// closed sites again, once the sign-ins that they protect are gone.
fn offer(
    ui: &mut Ui,
    sure: impl FnOnce() -> Option<bool>,
    forget: impl Fn() -> Result<()> + 'static,
    clear: impl FnOnce(Box<dyn Fn()>) -> Result<()>,
) {
    ui.add_space(4.);
    ui.separator();
    ui.add_space(4.);
    let key = egui::Id::new("web data removal status");
    let status = ui.data(|d| d.get_temp::<String>(key));
    let idle = status.as_deref() != Some("Clearing…");
    let button = ui.add_enabled(idle, egui::Button::new("Clear browser data…"));
    if button.clicked()
        && let Some(both) = sure()
    {
        let ctx = ui.ctx().clone();
        ctx.data_mut(|d| d.insert_temp(key, "Clearing…".to_owned()));
        let done = move || {
            let message = match if both { forget() } else { Ok(()) } {
                Ok(()) => "Browser data cleared".to_owned(),
                Err(e) => format!("Browser data cleared. {e:#}"),
            };
            ctx.data_mut(|d| d.insert_temp(key, message));
            ctx.request_repaint();
        };
        if let Err(e) = clear(Box::new(done)) {
            let message = format!("Could not clear website data: {e}");
            ui.data_mut(|d| d.insert_temp(key, message));
        }
    }
    if let Some(message) = status {
        ui.horizontal(|ui| {
            if !idle {
                dots::show(ui, Sign::Work);
            }
            ui.add(egui::Label::new(label(&message)).truncate())
                .on_hover_text(message);
        });
    }
}

/// Whether to clear the data, and with it the sites closed to agents.
fn confirmed() -> Option<bool> {
    use rfd::{MessageButtons, MessageDialogResult as Answer};
    const DATA: &str = "Clear browser data";
    const BOTH: &str = "Clear data and closed sites";
    let mut text = "Close your other browser tabs first, since open pages can save data again. This permanently removes cookies and website data from initd’s browser and signs you out of sites. Your projects and chat history stay on disk.".to_owned();
    let buttons = if shared::remembered() {
        text += "\n\nSome sites are closed to agents because you entered a password there. You can clear that list too. Agents may then ask to use these sites again.";
        MessageButtons::YesNoCancelCustom(DATA.into(), BOTH.into(), "Cancel".into())
    } else {
        MessageButtons::YesNo
    };
    let answer = rfd::MessageDialog::new()
        .set_title("Clear initd browser data?")
        .set_description(text)
        .set_buttons(buttons)
        .show();
    match answer {
        Answer::Yes => Some(false),
        Answer::Custom(chosen) if chosen == DATA => Some(false),
        Answer::Custom(chosen) if chosen == BOTH => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn nothing_is_cleared_without_a_yes() {
        for answer in [None, Some(false), Some(true)] {
            let yes = answer.is_some();
            let ctx = Context::default();
            let (asked, cleared) = (Cell::new(0), Cell::new(0));
            let forgotten = Rc::new(Cell::new(0));
            let draw = |events| {
                let window = egui::vec2(400., 300.);
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, window)),
                    events,
                    ..Default::default()
                };
                let mut place = egui::Pos2::ZERO;
                _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let sure = || {
                            asked.set(asked.get() + 1);
                            answer
                        };
                        let gone = forgotten.clone();
                        let forget = move || {
                            gone.set(gone.get() + 1);
                            Ok(())
                        };
                        offer(ui, sure, forget, |done| {
                            assert_eq!(asked.get(), 1);
                            cleared.set(cleared.get() + 1);
                            assert_eq!(forgotten.get(), 0);
                            done();
                            Ok(())
                        });
                        // The button is the last thing there. It has no text without fonts.
                        place = ui.cursor().left_top() + egui::vec2(4., -12.);
                    });
                });
                place
            };
            let pos = draw(vec![]);
            assert_eq!((asked.get(), cleared.get()), (0, 0));
            let press = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            draw(vec![egui::Event::PointerMoved(pos), press(true)]);
            draw(vec![press(false)]);
            assert_eq!((asked.get(), cleared.get()), (1, i32::from(yes)));
            assert_eq!(forgotten.get(), i32::from(answer == Some(true)));
            let key = egui::Id::new("web data removal status");
            let status = ctx.data(|d| d.get_temp::<String>(key));
            assert_eq!(status.as_deref(), yes.then_some("Browser data cleared"));
        }
    }
}
