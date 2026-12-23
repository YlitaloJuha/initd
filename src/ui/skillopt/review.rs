use super::*;
use similar::{ChangeTag, TextDiff};

impl App {
    pub(super) fn review(&mut self, ui: &mut Ui, ctx: &Context, p: Provider, id: &str) {
        ui.label(label("Enable approved rules in Macro to include them in future prompts for these exact folders."));
        let folders = self.desk.session().folders.clone();
        let blank = crate::store::skills::Project::default();
        let project = self.desk.skills.project(&folders).unwrap_or(&blank);
        let empty = Rules::default();
        let learned = rules_card(ui, project.learned(p, id).unwrap_or(&empty), false);
        let shared = rules_card(ui, &project.shared, true);
        if !self.learning.editor.export_status.is_empty() {
            ui.label(label(&self.learning.editor.export_status));
        }
        if learned.is_some() || shared.is_some() {
            let project = self.desk.skills.project_mut(&folders);
            if let Some(action) = learned {
                action.apply(project.learned_mut(p, id));
            }
            if let Some(action) = shared {
                self.learning.editor.export_status.clear();
                if matches!(action, Action::Export) {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Export the approved shared skill to a new file")
                        .set_file_name("SKILL.md")
                        .save_file()
                    {
                        self.learning.editor.export_status = match export(&path, &project.shared) {
                            Ok(()) => format!("Saved {}", path.display()),
                            Err(e) => format!("Export failed · {e}. Choose a new file."),
                        };
                    }
                    return;
                }
                action.apply(&mut project.shared);
            }
            self.learning.editor.consent = false;
            self.learning.status.clear();
            self.save_now();
            ctx.request_repaint();
        }
    }
}

fn export(path: &Path, rules: &Rules) -> Result<()> {
    use std::io::Write;
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("Choose a destination")?)?;
    tmp.write_all(rules.portable().as_bytes())?;
    tmp.persist_noclobber(path)?;
    Ok(())
}

enum Action {
    Export,
    Accept,
    Discard,
    Rollback,
}

impl Action {
    fn apply(self, rules: &mut Rules) {
        match self {
            Self::Export => unreachable!("Export does not modify the approved skill"),
            Self::Accept => rules.accept(),
            Self::Discard => rules.pending = None,
            Self::Rollback => rules.rollback(),
        }
    }
}

fn rules_card(ui: &mut Ui, rules: &Rules, shared: bool) -> Option<Action> {
    let mut action = None;
    ui.push_id(shared, |ui| {
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let name = if shared {
                "Shared project skill"
            } else {
                "Learned rules"
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(title(format!("{name} · v{}", rules.version)));
                if let Some(change) = &rules.pending {
                    ui.label(label(format!("Pending · {}",change.origin)));
                }
            });
            if shared {
                ui.label(label(
                    "One copy in initd for Claude and Codex. Only Export writes a file.",
                ));
            }
            if let Some(change) = &rules.pending {
                diff(ui, &rules.text, &change.text);
                if !change.evidence.is_empty() {
                    section(ui, "Evidence");
                    ScrollArea::vertical()
                        .id_salt("proposal evidence")
                        .max_height(96.)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(&change.evidence).wrap().selectable(true));
                        });
                }
                ui.horizontal_wrapped(|ui| {
                    let valid = rules.version == change.base;
                    if ui
                        .add_enabled(
                            valid,
                            primary(if shared {
                                "Accept skill"
                            } else {
                                "Accept rules"
                            }),
                        )
                        .clicked()
                    {
                        action = Some(Action::Accept);
                    }
                    if ui.button("Discard").clicked() {
                        action = Some(Action::Discard);
                    }
                    if !valid {
                        ui.colored_label(colors().warn, "Outdated proposal");
                    }
                });
            } else if rules.text.is_empty() {
                ui.label(label("No approved instructions."));
            } else {
                ui.add(egui::Label::new(&rules.text).wrap().selectable(true));
                if let Some((version, previous)) = rules.earlier.last() {
                    ui.collapsing(format!("Review rollback to v{version}"), |ui| {
                        section(ui, &format!("Roll back from v{} to v{version}", rules.version));
                        inset().show(ui,|ui|{
                            ui.set_width(ui.available_width());
                            diff(ui, &rules.text, previous);
                        });
                        ui.label(label("Queued and scheduled prompts keep their saved text."));
                        if ui.add(danger("Roll back")).clicked() {
                            action = Some(Action::Rollback);
                        }
                    });
                }
            }
            if shared && !rules.text.is_empty() && ui.button("Export SKILL.md…")
                .on_hover_text("Save the approved version as a new initd-project/SKILL.md file. Existing files are preserved.").clicked() {
                action = Some(Action::Export);
            }
        })
    });
    action
}

fn diff(ui: &mut Ui, current: &str, next: &str) {
    for line in TextDiff::from_lines(current, next).iter_all_changes() {
        let (mark, color) = match line.tag() {
            ChangeTag::Delete => ("−", colors().red),
            ChangeTag::Insert => ("+", colors().good),
            ChangeTag::Equal => (" ", colors().muted),
        };
        ui.add(
            egui::Label::new(
                RichText::new(format!("{mark} {}", line.value().trim_end_matches('\n')))
                    .monospace()
                    .color(color),
            )
            .wrap()
            .selectable(true),
        );
    }
}

#[test]
fn export_is_approved_only_and_never_overwrites() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("SKILL.md");
    let mut rules = Rules::default();
    rules.propose("Use cents.".into(), "fixture", "evidence");
    rules.accept();
    rules.propose("Pending rule.".into(), "fixture", "evidence");
    export(&path, &rules)?;
    let saved = std::fs::read_to_string(&path)?;
    assert!(saved.starts_with("---\nname: initd-project") && saved.ends_with("Use cents.\n"));
    rules.accept();
    assert!(export(&path, &rules).is_err());
    assert_eq!(std::fs::read_to_string(path)?, saved);
    Ok(())
}
