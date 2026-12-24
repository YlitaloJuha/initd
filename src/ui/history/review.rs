//! Uncommitted changes in one repository. They follow each refresh of the
//! working folder.
use super::files::Files;
use super::*;

pub(in crate::ui) struct Review {
    root: PathBuf,
    opened: u64,
    version: u64,
    changes: Vec<(String, String)>,
    files: Files,
}

impl Review {
    pub(in crate::ui) fn new(ex: &Explorer, path: &Path) -> Option<Self> {
        // A submodule is a repository too, but its parent lists the change.
        let repo = ex.workspace.repo_for(path.parent()?)?;
        let file = path.strip_prefix(&repo.root).ok()?;
        let changes = repo.changes.list();
        let selected = changes.iter().find(|(_, p)| Path::new(p) == file);
        let selected = selected.map_or_else(|| file.to_string_lossy().into(), |c| c.1.clone());
        Some(Self {
            root: repo.root.clone(),
            opened: ex.generation,
            // A scan in progress still has to be shown when it ends.
            version: ex.generation - u64::from(ex.loading),
            changes,
            files: Files::select(selected),
        })
    }

    /// True when the user asks to refresh the working folder.
    pub(in crate::ui) fn show(&mut self, ui: &mut Ui, ex: &Explorer) -> bool {
        let repo = ex.workspace.repos.iter().find(|r| r.root == self.root);
        let Some(repo) = repo else {
            ui.label(label("This repository is no longer open."));
            return false;
        };
        if self.version != ex.generation && !ex.loading && self.files.reread() {
            self.version = ex.generation;
            self.changes = repo.changes.list();
        }
        let text = format!(
            "{}   ·   {}   ·   Staged and unstaged changes",
            file_name(&self.root),
            repo.branch
        );
        let refresh = ui.horizontal(|ui| {
            let room = ui.available_width() - 34.;
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(egui::Label::new(label(text)).truncate())
                    .on_hover_text(self.root.display().to_string());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                Icon::Refresh.button(ui, 26., false, "Refresh folders and changes")
            })
            .inner
        });
        let refresh = refresh.inner.clicked();
        ui.separator();
        if let Some(message) = &repo.error {
            ui.colored_label(colors().warn, message);
        } else if self.changes.is_empty() {
            ui.label(label("Working tree clean"));
        } else {
            let root = &self.root;
            let file = root.join(&self.files.selected);
            let unsaved = ex.docs.iter().any(|d| d.dirty() && d.path == file);
            self.files.show(
                ui,
                (root, self.opened),
                "Reading changes…",
                &self.changes,
                unsaved.then_some("Unsaved edits in the editor are not included."),
                |file| {
                    let (root, file) = (root.clone(), file.to_owned());
                    move || workspace::patch::working(&root, &file)
                },
            );
        }
        refresh
    }
}
