//! Claude caches a conversation for up to an hour. After that, the next
//! message reads all of it again, which costs most in a large one.
use super::*;

impl App {
    // How many tokens that is, and the reply it has been idle since.
    fn cold(&self) -> Option<(u64, usize)> {
        let p = Provider::Claude;
        let s = self.desk.session();
        if s.order.route.provider() != p
            || s.paused
            || s.interrupted
            || !s.queue.is_empty()
            || self.session_jobs(self.desk.active).next().is_some()
        {
            return None;
        }
        let model = &s.order.profiles[p as usize].model;
        let freehand = self.desk.freehand_models[p as usize].contains(model);
        let used = s.thread(p, freehand).usage.used?;
        let own = |e: &Entry| e.freehand == freehand && transcript::author(&e.author) == Some(p);
        let reply = s.history.iter().rposition(own)?;
        let idle = jiff::Timestamp::now().as_second() - s.history[reply].sent?;
        (used >= 200_000 && idle > 3600).then_some((used, reply))
    }

    pub(super) fn compact_first(&self, ui: &mut Ui) -> bool {
        let Some((used, reply)) = self.cold() else {
            return false;
        };
        let id = egui::Id::new(("compact first", &self.desk.session().id, reply));
        if ui.data(|d| d.get_temp(id).unwrap_or(false)) {
            return false;
        }
        ui.horizontal(|ui| {
            let compact = ui
                .button("Compact first")
                .on_hover_text("Claude summarizes the conversation, so later messages read less. Details can be lost.")
                .clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Icon::Close.button(ui, 22., false, "Dismiss").clicked() {
                    ui.data_mut(|d| d.insert_temp(id, true));
                }
                let why = format!(
                    "Your next message rereads {} tokens. Idle for over an hour.",
                    token_count(used)
                );
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(label(&why)).truncate())
                        .on_hover_text(why);
                });
            });
            compact
        })
        .inner
    }
}
