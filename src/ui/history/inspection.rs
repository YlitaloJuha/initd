use super::comments::Notes;
use super::diff::Page;
use super::files::{Files, Listing, Reading};
use super::outbox::{Go, Offer};
use super::*;
use crate::review::{Comment, Source, Subject};
use git::Details;

pub(in crate::ui) struct Inspection {
    root: PathBuf,
    commit: Commit,
    /// With the commit itself when only its ID was known.
    details: Reading<(Details, Option<Commit>)>,
    files: Files,
}

impl Inspection {
    pub(in crate::ui) fn new(ctx: &Context, root: PathBuf, commit: Commit) -> Self {
        let dir = root.clone();
        let id = commit.id.clone();
        let details = Reading::new(ctx, move || Ok((git::details(&dir, &id)?, None)));
        Self {
            root,
            commit,
            details,
            files: Files::default(),
        }
    }
    /// A commit of which only the ID is known.
    pub(super) fn find(ctx: &Context, root: PathBuf, id: &str) -> Self {
        let (dir, own) = (root.clone(), id.to_owned());
        let details = Reading::new(ctx, move || {
            let commit = git::commit(&dir, &own)?;
            Ok((git::details(&dir, &own)?, Some(commit)))
        });
        Self {
            root,
            commit: Commit {
                id: id.into(),
                ..Default::default()
            },
            details,
            files: Files::default(),
        }
    }

    pub(super) fn is(&self, root: &Path, id: &str) -> bool {
        self.root == root && self.commit.id == id
    }

    pub(super) fn jump(&mut self, c: &Comment) {
        self.files.jump(&c.subject.file, c.id);
    }

    fn show(&mut self, ui: &mut Ui, notes: &mut Notes, offer: &Offer) -> Option<Go> {
        if self.commit.author.is_empty()
            && let Some((_, Some(commit))) = self.details.poll()
        {
            self.commit = commit.clone();
        }
        let c = &self.commit;
        ui.horizontal(|ui| {
            ui.label(label(file_name(&self.root)))
                .on_hover_text(self.root.display().to_string());
            if ui
                .button(format!("{}   Copy SHA", &c.id[..9]))
                .on_hover_text(&c.id)
                .clicked()
            {
                ui.ctx().copy_text(c.id.clone());
            }
            if !c.author.is_empty() {
                let text = format!("{}   ·   {}", c.author, date(c.timestamp));
                ui.add(egui::Label::new(label(text)).truncate());
            }
        });
        let mut go = None;
        let up = egui::Layout::bottom_up(egui::Align::Min);
        ui.allocate_ui_with_layout(ui.available_size(), up, |ui| {
            go = offer.show(ui, notes);
            let rest = egui::UiBuilder::new()
                .max_rect(ui.available_rect_before_wrap())
                .layout(egui::Layout::top_down(egui::Align::Min));
            ui.scope_builder(rest, |ui| self.files(ui, notes));
        });
        go.or_else(|| offer.pressed(notes))
    }

    fn files(&mut self, ui: &mut Ui, notes: &mut Notes) {
        let c = &self.commit;
        let Some((details, _)) = self.details.show(ui, "Reading commit…") else {
            return;
        };
        ScrollArea::vertical()
            .id_salt(("message", &c.id))
            .max_height(105.)
            .show(ui, |ui| {
                ui.label(title(&c.subject));
                if let Some((_, body)) = details.message.split_once("\n\n") {
                    ui.label(body.trim());
                } else if details.message.trim() != c.subject {
                    ui.label(&details.message);
                }
                if !c.refs.is_empty() {
                    ui.colored_label(colors().fg, c.refs.join("   ·   "));
                }
                if c.parents.len() > 1 {
                    ui.label(label(format!(
                        "Merge   ·   Compared with first parent {}",
                        &c.parents[0][..7]
                    )));
                }
            });
        ui.separator();
        if details.files.is_empty() {
            ui.label(label("This commit has no file changes."));
            return;
        }
        let (root, id) = (&self.root, &c.id);
        let files = Listing {
            files: &details.files,
            ticks: None,
            note: None,
        };
        let subject = |file: &str| Subject {
            root: root.clone(),
            file: file.into(),
            source: Source::Commit { id: id.clone() },
        };
        let notes = Some((notes, &subject as _));
        self.files.show(ui, id, files, notes, |file, _| {
            let (dir, id, file) = (root.clone(), id.clone(), file.to_owned());
            let subject = Some(subject(&file));
            move || {
                Ok(Page {
                    rows: workspace::patch::committed(&dir, &id, &file)?,
                    subject,
                    ..Default::default()
                })
            }
        });
    }
}

impl App {
    pub(in crate::ui) fn commit_details(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(mut commit) = self.commit.take() else {
            return;
        };
        let offer = self.offer(ctx);
        let mut notes = Notes::new(&mut self.desk.session_mut().comments);
        notes.locked = offer.looking;
        let go = commit.show(ui, &mut notes, &offer);
        let (changed, edited) = (notes.changed, notes.edited);
        self.commit = Some(commit);
        self.noted(ctx, changed, edited, go);
    }
}
