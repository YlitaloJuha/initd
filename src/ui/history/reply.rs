//! What one reply changed on disk, however the folder looks by now.
use super::files::{Files, Reading};
use super::*;
use crate::workspace::turns::{self, Repo};
use std::sync::Arc;

type Row = (String, String);

pub(in crate::ui) struct Past {
    store: PathBuf,
    changes: model::Changes,
    /// Who replied, when, and to what.
    heading: String,
    record: Reading<(Arc<Vec<Repo>>, Vec<Row>)>,
    files: Files,
}

impl Past {
    fn new(ctx: &Context, store: PathBuf, s: &model::Session, n: usize) -> Option<Self> {
        let entry = &s.history[n];
        let changes = entry.changes.clone()?;
        let mut heading = vec![entry.author.clone()];
        heading.extend(entry.sent.map(date));
        if let Some(prompt) = s.history[..n].iter().rfind(|e| e.input) {
            let line = prompt.body.trim().lines().next().unwrap_or_default();
            heading.push(format!("“{}”", model::short(line, 200)));
        }
        let (dir, id) = (store.clone(), changes.id.clone());
        let record = Reading::new(ctx, move || {
            let repos = turns::open(&dir, &id)?;
            let rows = turns::rows(&repos);
            Ok((Arc::new(repos), rows))
        });
        Some(Self {
            store,
            changes,
            heading: heading.join("   ·   "),
            record,
            files: Files::select(String::new()),
        })
    }

    /// Returns a file to open in the editor.
    fn show(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let mut open = None;
        let side = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 26.), side, |ui| {
            let file = self.record.get().and_then(|(repos, rows)| {
                let n = rows.iter().position(|(_, f)| *f == self.files.selected)?;
                Some(turns::path(repos, n)).filter(|path| path.is_file())
            });
            let button = ui.add_enabled(file.is_some(), Button::new("Open file"));
            open = file.filter(|_| button.clicked());
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(label(&self.heading)).truncate())
                    .on_hover_text(&self.heading);
            });
        });
        let note = match self.changes.beside.join(" and ") {
            who if who.is_empty() => {
                "Everything that changed in these folders during the reply is here, whoever did it."
                    .into()
            }
            who => {
                format!("{who} worked in the same folder meanwhile. Those changes are here too.")
            }
        };
        ui.add(egui::Label::new(label(&note)).truncate())
            .on_hover_text(&note);
        ui.separator();
        let (repos, rows) = self.record.show(ui, "Reading changes…")?;
        let id = &self.changes.id;
        self.files.show(ui, id, rows, None, None, |file| {
            let (store, id, repos) = (self.store.clone(), id.clone(), repos.clone());
            let n = rows.iter().position(|(_, name)| name == file);
            move || {
                Ok((
                    None,
                    turns::lines(&store, &id, &repos, n.unwrap_or_default())?,
                ))
            }
        });
        open
    }
}

impl App {
    /// Shows what the reply with these changes did, from the open chat.
    pub(in crate::ui) fn show_reply(&mut self, ctx: &Context, id: &str) {
        let s = self.desk.session();
        let own = |e: &Entry| e.changes.as_ref().is_some_and(|c| c.id == id);
        let n = s.history.iter().position(own);
        self.past = n.and_then(|n| Past::new(ctx, self.changes_dir(), s, n));
        if self.past.is_some() {
            self.dialog = Dialog::Reply;
        }
    }

    pub(in crate::ui) fn changes_dir(&self) -> PathBuf {
        self.store.dir.join("changes")
    }

    pub(in crate::ui) fn reply_changes(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(mut past) = self.past.take() else {
            return;
        };
        if let Some(file) = past.show(ui) {
            self.dialog = Dialog::None;
            self.open_file(ctx, file);
        }
        self.past = Some(past);
    }
}
