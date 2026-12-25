//! Removing what sites have saved, from the browser settings.
use super::*;

pub(super) fn show(ui: &mut Ui) {
    ui.add_space(4.);
    ui.separator();
    ui.add_space(4.);
    let key = egui::Id::new("web data removal status");
    let status = ui.data(|d| d.get_temp::<String>(key));
    let idle = status.as_deref() != Some("Clearing…");
    let button = ui.add_enabled(idle, egui::Button::new("Clear browser data…"));
    if button.clicked() && confirmed() {
        let ctx = ui.ctx().clone();
        ctx.data_mut(|d| d.insert_temp(key, "Clearing…".to_owned()));
        let done = move || {
            ctx.data_mut(|d| d.insert_temp(key, "Browser data cleared".to_owned()));
            ctx.request_repaint();
        };
        let cleared = crate::store::Store::path()
            .and_then(|dir| webview::clear_website_data(&dir.join(webview::PROFILE), done));
        if let Err(e) = cleared {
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
