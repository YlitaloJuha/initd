//! Removing what sites have saved, from the browser settings.
use super::*;

pub(super) fn show(ui: &mut Ui) {
    offer(ui, confirmed, |done| {
        let dir = crate::store::Store::path()?;
        webview::clear_website_data(&dir.join(webview::PROFILE), done)
    });
}

/// `sure` asks the user, and only a yes gets to `clear`.
fn offer(
    ui: &mut Ui,
    sure: impl FnOnce() -> bool,
    clear: impl FnOnce(Box<dyn Fn()>) -> Result<()>,
) {
    ui.add_space(4.);
    ui.separator();
    ui.add_space(4.);
    let key = egui::Id::new("web data removal status");
    let status = ui.data(|d| d.get_temp::<String>(key));
    let idle = status.as_deref() != Some("Clearing…");
    let button = ui.add_enabled(idle, egui::Button::new("Clear browser data…"));
    if button.clicked() && sure() {
        let ctx = ui.ctx().clone();
        ctx.data_mut(|d| d.insert_temp(key, "Clearing…".to_owned()));
        let done = move || {
            ctx.data_mut(|d| d.insert_temp(key, "Browser data cleared".to_owned()));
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

fn confirmed() -> bool {
    rfd::MessageDialog::new()
        .set_title("Clear initd browser data?")
        .set_description("Close your other browser tabs first, since open pages can save data again. This permanently removes cookies and website data from initd’s browser and signs you out of sites. Your projects and chat history stay on disk.")
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn nothing_is_cleared_without_a_yes() {
        for yes in [false, true] {
            let ctx = Context::default();
            let (asked, cleared) = (Cell::new(0), Cell::new(0));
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
                            yes
                        };
                        offer(ui, sure, |done| {
                            assert_eq!(asked.get(), 1);
                            cleared.set(cleared.get() + 1);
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
            let key = egui::Id::new("web data removal status");
            let status = ctx.data(|d| d.get_temp::<String>(key));
            assert_eq!(status.as_deref(), yes.then_some("Browser data cleared"));
        }
    }
}
