use super::diff::Page;
use super::files::{Files, Listing, Reading};
use super::*;
use git::Details;

pub(in crate::ui) struct Inspection {
    root: PathBuf,
    commit: Commit,
    details: Reading<Details>,
    files: Files,
}

impl Inspection {
    pub(in crate::ui) fn new(ctx: &Context, root: PathBuf, commit: Commit) -> Self {
        let dir = root.clone();
        let id = commit.id.clone();
        let details = Reading::new(ctx, move || git::details(&dir, &id));
        Self {
            root,
            commit,
            details,
            files: Files::default(),
        }
    }
    pub(in crate::ui) fn show(&mut self, ui: &mut Ui) {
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
            ui.add(
                egui::Label::new(label(format!("{}   ·   {}", c.author, date(c.timestamp))))
                    .truncate(),
            );
        });
        let Some(details) = self.details.show(ui, "Reading commit…") else {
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
        self.files.show(ui, id, files, None, |file, _| {
            let (dir, id, file) = (root.clone(), id.clone(), file.to_owned());
            move || {
                Ok(Page {
                    rows: workspace::patch::committed(&dir, &id, &file)?,
                    ..Default::default()
                })
            }
        });
    }
}
