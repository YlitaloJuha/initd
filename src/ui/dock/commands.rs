//! Commands that the person saved for project folders, and setting up new worktrees with one.
use super::*;
use crate::store::{NewWorktrees, ProjectCommand};
use terminal::Job;

/// A saved command and the folder it runs in.
#[derive(Clone)]
pub(in crate::ui) struct Saved {
    folder: PathBuf,
    pub(super) job: Job,
    /// What its name does not say.
    pub(super) detail: String,
}

impl Saved {
    pub(in crate::ui) fn caption(&self) -> String {
        format!("Run   /   {} · {}", self.job.title, self.detail)
    }
}

impl Dock {
    pub(in crate::ui) fn run(&mut self, ctx: &Context, saved: Saved) {
        let tab = terminal::Terminal::run(ctx, &saved.folder, saved.job);
        let launcher = matches!(self.active_kind(), Some(Kind::Launcher(_)));
        let pos = launcher.then(|| self.panes[self.selected].active);
        self.open = true;
        self.add(self.selected, pos, Kind::Terminal(Box::new(tab)));
    }
}

/// Holds the number of a new command until its field has the keyboard.
fn fresh() -> egui::Id {
    egui::Id::new("new project command")
}

impl App {
    /// The folder whose commands apply. A worktree shares those of the folder it came from.
    fn project<'a>(&'a self, folder: &'a Path) -> &'a Path {
        let from = |folder: &&'a Path| self.trees.source(folder);
        let chain = std::iter::successors(Some(folder), from);
        chain.take(9).last().unwrap_or(folder)
    }

    fn saved(&self, folder: &Path, command: &ProjectCommand) -> Saved {
        let name = command.name.trim();
        let line = command.command.trim();
        let place = file_name(folder);
        let detail = match name {
            "" => place,
            _ if self.desk.session().folders.len() > 1 => format!("{line} · {place}"),
            _ => line.into(),
        };
        Saved {
            folder: folder.into(),
            detail,
            job: Job {
                title: if name.is_empty() { line } else { name }.into(),
                command: line.into(),
                source: self.trees.source(folder).unwrap_or(folder).into(),
                setup: false,
            },
        }
    }

    /// The commands of this chat's folders.
    pub(in crate::ui) fn project_commands(&self) -> Vec<Saved> {
        let mut found = vec![];
        for folder in &self.desk.session().folders {
            let project = self.project(folder);
            let commands = self.desk.commands.iter();
            let commands = commands.filter(|c| c.folder == project && !c.command.trim().is_empty());
            found.extend(commands.map(|c| self.saved(folder, c)));
        }
        found
    }

    pub(in crate::ui) fn open_commands(&mut self, ctx: &Context) {
        let commands = &mut self.desk.commands;
        commands.retain(|c| !c.command.trim().is_empty());
        self.dialog = Dialog::ProjectCommands;
        if let Some(folder) = self.desk.session().folders.first()
            && self.project_commands().is_empty()
        {
            self.add_command(ctx, self.project(folder).to_owned());
        }
    }

    fn add_command(&mut self, ctx: &Context, folder: PathBuf) {
        ctx.data_mut(|d| d.insert_temp(fresh(), self.desk.commands.len()));
        self.desk.commands.push(ProjectCommand {
            folder,
            ..Default::default()
        });
    }

    pub(in crate::ui) fn commands_dialog(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut projects: Vec<PathBuf> = vec![];
        for folder in &self.desk.session().folders {
            let project = self.project(folder);
            if !projects.iter().any(|p| p == project) {
                projects.push(project.into());
            }
        }
        if projects.is_empty() {
            ui.label("Add a project folder to this session first.");
            return;
        }
        ui.label(label("Run them from a new side tab or from search. Worktrees share the commands of their project."));
        // Beside the fields go their margins, two gaps and the button.
        let room = ui.available_width() - 42. - 2. * ui.spacing().item_spacing.x;
        for project in projects {
            section(ui, &file_name(&project));
            let git = project.join(".git").exists();
            let (mut changed, mut remove, mut setup) = (false, None, None);
            let commands = self.desk.commands.iter_mut().enumerate();
            for (i, c) in commands.filter(|(_, c)| c.folder == project) {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let edit = TextEdit::singleline(&mut c.command);
                        let edit = edit.font(FontId::monospace(13.)).hint_text("npm run dev");
                        let edit = ui.add(edit.desired_width(room * 0.64));
                        art::field_name(&edit, "Command");
                        if ctx.data(|d| d.get_temp(fresh())) == Some(i) {
                            ctx.data_mut(|d| d.remove::<usize>(fresh()));
                            edit.request_focus();
                        }
                        if edit.changed() {
                            c.command.retain(|c| !c.is_control());
                            if c.new_worktrees == NewWorktrees::Always {
                                c.new_worktrees = NewWorktrees::Ask;
                            }
                        }
                        let name = TextEdit::singleline(&mut c.name).hint_text("Name (optional)");
                        let name = ui.add(name.desired_width(room * 0.36));
                        art::field_name(&name, "Name");
                        changed |= edit.changed() || name.changed();
                        if Icon::Close.button(ui, 26., false, "Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                    if !git {
                        return;
                    }
                    ui.horizontal(|ui| {
                        let mut on = c.new_worktrees != NewWorktrees::Ignore;
                        let tick = checkbox(ui, &mut on, label("Set up new worktrees"));
                        let tick = tick.on_hover_text("When you create a worktree from this folder, initd offers to run this command there.");
                        if tick.changed() {
                            c.new_worktrees = NewWorktrees::Ignore;
                            setup = Some((i, on));
                        }
                        if c.new_worktrees == NewWorktrees::Always {
                            ui.label(label("Runs without asking"));
                            if ui.small_button("Ask again").clicked() {
                                c.new_worktrees = NewWorktrees::Ask;
                                changed = true;
                            }
                        }
                    });
                    if c.new_worktrees != NewWorktrees::Ignore {
                        let path = if cfg!(windows) { "$env:INITD_SOURCE" } else { "$INITD_SOURCE" };
                        let example = format!("INITD_SOURCE is the path of the original folder, as in cp \"{path}/.env\" .");
                        ui.add(egui::Label::new(label(&example)).wrap());
                    }
                });
                ui.add_space(4.);
            }
            if let Some((i, on)) = setup {
                changed = true;
                for (n, c) in self.desk.commands.iter_mut().enumerate() {
                    if n == i && on {
                        c.new_worktrees = NewWorktrees::Ask;
                    } else if on && c.folder == project {
                        c.new_worktrees = NewWorktrees::Ignore;
                    }
                }
            }
            if let Some(i) = remove {
                self.desk.commands.remove(i);
                changed = true;
            }
            if changed {
                self.changed(ctx);
            }
            if ui.button("Add a command").clicked() {
                self.add_command(ctx, project);
            }
        }
    }

    /// Offer to set up new worktrees, one after the other. Where the person agreed to the
    /// command for good, it runs at once.
    pub(in crate::ui) fn set_up(&mut self, ctx: &Context, mut folders: Vec<PathBuf>) {
        while let Some(folder) = folders.first() {
            match self.setup_command(folder) {
                Some(i) if self.desk.commands[i].new_worktrees == NewWorktrees::Always => {
                    self.run_setup(ctx, folder, i);
                }
                Some(_) => {
                    self.dialog = Dialog::SetUp(folders, false);
                    self.dialog_return_focus = Some(egui::Id::new(("prompt", self.desk.active)));
                    return;
                }
                None => {}
            }
            folders.remove(0);
        }
    }

    fn setup_command(&self, folder: &Path) -> Option<usize> {
        let project = self.project(folder);
        self.desk.commands.iter().position(|c| {
            c.folder == project
                && c.new_worktrees != NewWorktrees::Ignore
                && !c.command.trim().is_empty()
        })
    }

    fn run_setup(&mut self, ctx: &Context, folder: &Path, i: usize) {
        let mut saved = self.saved(folder, &self.desk.commands[i]);
        saved.job.setup = true;
        self.dock.run(ctx, saved);
    }

    pub(in crate::ui) fn set_up_dialog(&mut self, ui: &mut Ui, ctx: &Context) {
        let Dialog::SetUp(folders, mut always) = self.dialog.clone() else {
            return;
        };
        let Some(i) = self.setup_command(&folders[0]) else {
            self.dialog = Dialog::None;
            return;
        };
        let command = self.desk.commands[i].command.trim();
        ui.label(format!(
            "initd runs your command in a terminal in {}.",
            file_name(&folders[0])
        ))
        .on_hover_text(folders[0].display().to_string());
        inset().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let height = (ctx.content_rect().height() - 300.).clamp(40., 200.);
            ScrollArea::vertical().max_height(height).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(command).monospace()).wrap());
            });
        });
        checkbox(ui, &mut always, "Always run this command in new worktrees");
        self.dialog = Dialog::SetUp(folders.clone(), always);
        ui.add_space(10.);
        let answer = ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let run = ui.add(primary("Run").min_size(vec2(76., 32.))).clicked();
                let skip = ui.add(Button::new("Not now").min_size(vec2(76., 32.)));
                run.then_some(true).or(skip.clicked().then_some(false))
            })
            .inner
        });
        if let Some(run) = answer.inner {
            self.dialog = Dialog::None;
            self.focus_prompt = true;
            if run {
                if always {
                    self.desk.commands[i].new_worktrees = NewWorktrees::Always;
                    self.changed(ctx);
                }
                self.run_setup(ctx, &folders[0], i);
            }
            self.set_up(ctx, folders[1..].to_vec());
        }
    }

    /// Say above the message box that a worktree is being set up, or that it failed.
    pub(in crate::ui) fn setup_status(&mut self, ui: &mut Ui) {
        let mut show = None;
        for (n, pane) in self.dock.panes.iter_mut().enumerate() {
            for (i, tab) in pane.tabs.iter_mut().enumerate() {
                let Kind::Terminal(tab) = &mut tab.kind else {
                    continue;
                };
                let Some(job) = tab.job.clone().filter(|job| job.setup) else {
                    continue;
                };
                let failed = match tab.ended() {
                    None => None,
                    Some(Err(why)) => Some(why.clone()),
                    Some(Ok(_)) => continue,
                };
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Show").clicked() {
                            show = Some((n, i));
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let (text, ink) = if let Some(why) = failed {
                                let text = format!("Setting up this worktree failed · {why}");
                                (text, colors().red)
                            } else {
                                dots::show(ui, Sign::Work);
                                ("Setting up this worktree".into(), colors().muted)
                            };
                            let text = format!("{text} · {}", job.command);
                            ui.add(egui::Label::new(label(&text).color(ink)).truncate())
                                .on_hover_text(text);
                        });
                    });
                });
            }
        }
        if let Some((n, i)) = show {
            self.dock.open = true;
            self.dock.selected = n;
            self.dock.panes[n].active = i;
        }
    }
}
