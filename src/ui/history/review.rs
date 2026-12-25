//! Uncommitted changes in one repository. They follow each refresh of the
//! working folder.
use super::comments::{self, Go, Notes};
use super::commit::{Ask, Draft};
use super::diff::Page;
use super::files::{Files, Listing};
use super::*;
use crate::review::{self, Source, Subject};

pub(in crate::ui) struct Review {
    pub(super) root: PathBuf,
    opened: u64,
    version: u64,
    pub(super) changes: Vec<(String, String)>,
    pub(super) files: Files,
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

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        ex: &Explorer,
        draft: &mut Draft,
        unsaved: &[PathBuf],
        off: Option<&str>,
        notes: &mut Notes,
    ) -> Option<Ask> {
        let repo = ex.workspace.repos.iter().find(|r| r.root == self.root);
        let Some(repo) = repo else {
            ui.label(label("This repository is no longer open."));
            return None;
        };
        let listed = !ex.loading && repo.error.is_none();
        if self.version != ex.generation && listed && self.files.reread() {
            self.version = ex.generation;
            self.changes = repo.changes.list();
            draft.keep(&self.changes);
        }
        if let Some(file) = draft.again.take() {
            self.files = Files::select(file);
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
        let refresh = refresh.inner.clicked().then_some(Ask::Refresh);
        ui.separator();
        if let Some(message) = &repo.error {
            ui.colored_label(colors().warn, message);
            return refresh;
        }
        let root = &self.root;
        let file = root.join(&self.files.selected);
        let note = unsaved
            .contains(&file)
            .then_some("Unsaved edits in the editor are not included.");
        let subject = Subject {
            root: root.clone(),
            file: String::new(),
            source: Source::Working {
                base: String::new(),
            },
        };
        let mut go = None;
        let area = ui.available_size();
        let up = egui::Layout::bottom_up(egui::Align::Min);
        let order = ui.allocate_ui_with_layout(area, up, |ui| {
            let ticked = || self.changes.iter().filter(|(_, f)| draft.ticks.contains(f));
            let partly = ticked().filter(|(s, _)| s.len() == 2 && s != "??" && !s.contains('U'));
            let partly: Vec<_> = partly.map(|(_, f)| f.as_str()).collect();
            let edited = ticked().filter(|(_, f)| unsaved.contains(&root.join(f)));
            let edited: Vec<_> = edited.map(|(_, f)| f.as_str()).collect();
            let order = draft.show(ui, repo, &partly, &edited, off);
            ui.separator();
            if comments::written(notes.list).next().is_some() {
                let open: Vec<_> = ex.workspace.repos.iter().map(|r| &*r.root).collect();
                go = comments::bar(ui, notes, &open);
                ui.separator();
            }
            let rest = egui::UiBuilder::new()
                .max_rect(ui.available_rect_before_wrap())
                .layout(egui::Layout::top_down(egui::Align::Min));
            ui.scope_builder(rest, |ui| {
                let here = |c: &review::Comment| c.subject.beside(&subject);
                if self.changes.is_empty() && !notes.list.iter().any(here) {
                    ui.label(label("Working tree clean"));
                    return;
                }
                let enabled = !draft.running();
                let files = Listing {
                    files: &self.changes,
                    ticks: Some((&mut draft.ticks, enabled)),
                    note,
                };
                let key = (root, self.opened);
                let notes = Some((&mut *notes, &subject));
                let shown = self.files.show(ui, key, files, notes, |file, comments| {
                    let (root, file) = (root.clone(), file.to_owned());
                    move || {
                        let stamp = workspace::commit::stamp(&root.join(&file));
                        let base = workspace::patch::base(&root)?;
                        let rows = workspace::patch::working(&root, &file, &base)?;
                        let found = review::find(&root, &file, &base, &rows, &comments);
                        let source = Source::Working { base };
                        Ok(Page {
                            stamp,
                            rows,
                            subject: Some(Subject { root, file, source }),
                            found,
                        })
                    }
                });
                if let Some(stamp) = shown {
                    draft.seen.insert(self.files.selected.clone(), stamp);
                }
            });
            order
        });
        match go {
            Some(Go::Jump(id)) => return Some(Ask::Jump(id)),
            Some(Go::Delete(id)) => {
                notes.list.retain(|c| c.id != id);
                notes.changed = true;
            }
            None => {}
        }
        order.inner.map(Ask::Commit).or(refresh)
    }
}
