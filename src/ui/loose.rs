//! A chat without a folder works in a temporary one. This starts it, says so beside the files, and
//! gives them a place of their own when asked.
use super::*;
use crate::workspace::loose;
use egui::{Popup, Sense, vec2};

#[derive(Clone, Copy)]
pub(super) enum Place {
    New,
    Existing,
}

impl Explorer {
    // Typing can continue while another disk receives a copy. Retarget the
    // existing buffers before relocation clears the old folder's state.
    fn move_documents(&mut self, from: &Path, to: &Path) {
        for doc in &mut self.docs {
            let Ok(relative) = doc.path.strip_prefix(from) else {
                continue;
            };
            let new = to.join(relative);
            if let Some(pages) = self.pages.remove(&doc.path) {
                self.pages.insert(new.clone(), pages);
            }
            if self.stale.remove(&doc.path) {
                self.stale.insert(new.clone());
            }
            doc.path = new;
        }
        for path in &mut self.recent_files {
            if let Ok(relative) = path.strip_prefix(from) {
                *path = to.join(relative);
            }
        }
    }
}

/// The two ways out, in a menu below or above what was pressed.
fn choices(button: &egui::Response, above: bool) -> Option<Place> {
    let align = if above {
        egui::emath::RectAlign::TOP_START
    } else {
        egui::emath::RectAlign::BOTTOM_START
    };
    Popup::menu(button)
        .align(align)
        .gap(4.)
        .frame(chrome::menu_frame(&button.ctx))
        .show(|ui| {
            ui.set_width(190.);
            ui.spacing_mut().item_spacing.y = 0.;
            let mut place = None;
            for (icon, name, to) in [
                (Icon::FolderPlus, "New folder…", Place::New),
                (Icon::Folder, "Existing folder…", Place::Existing),
            ] {
                if chrome::menu_row(ui, icon, name, None, false).clicked() {
                    place = Some(to);
                    ui.close();
                }
            }
            place
        })
        .and_then(|menu| menu.inner)
}

impl App {
    /// Gives the open chat a temporary folder if it has none. Returns whether it is a new one.
    pub(super) fn begin_loose(&mut self) -> Result<bool> {
        if self.moving(self.desk.active) {
            // Sending says so.
            return Ok(false);
        }
        let folders = &self.desk.session().folders;
        if let Some(dir) = folders.iter().find(|dir| loose::is(dir)) {
            // Someone may have tidied up behind the back of initd.
            loose::prepare(&self.store.dir, dir)?;
        }
        if !folders.is_empty() {
            return Ok(false);
        }
        self.desk.session_mut().folders = vec![loose::create(&self.store.dir)?];
        Ok(true)
    }

    /// Whether the files of this chat are on their way to another folder right now.
    pub(super) fn moving(&self, i: usize) -> bool {
        let folders = &self.desk.sessions[i].folders;
        self.keeping
            .as_ref()
            .is_some_and(|dir| folders.contains(dir))
    }

    /// The message was not sent after all.
    pub(super) fn drop_loose(&mut self) {
        for dir in std::mem::take(&mut self.desk.session_mut().folders) {
            loose::discard(&dir);
        }
    }

    /// Stands above the files in the place of the worktrees, which a temporary folder has not.
    pub(super) fn loose_card(&mut self, ui: &mut Ui, ctx: &Context) {
        let c = colors();
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
        let moving = self.moving(self.desk.active);
        choice_background(ui, r, &response, false, c.bubble);
        let p = ui.painter_at(r);
        let icon = r.left_center() + vec2(17., 0.);
        if moving {
            dots::late(&p, response.id, icon, dots::SIZE, Sign::Work);
        } else {
            Icon::FolderPlus.draw(&p, icon, 16., c.muted);
        }
        let text = r.with_min_x(r.left() + 34.).with_max_x(r.right() - 24.);
        let (top, bottom) = text.split_top_bottom_at_fraction(0.5);
        let (title, detail) = if moving {
            ("Moving the files…", "This takes a moment on another disk")
        } else {
            ("Keep these files…", "They are in a temporary folder")
        };
        let font = egui::FontId::proportional;
        chrome::line(&p, top.translate(vec2(0., 3.)), title, font(13.), c.fg);
        chrome::line(
            &p,
            bottom.translate(vec2(0., -3.)),
            detail,
            font(12.),
            c.muted,
        );
        if moving {
            let kind = egui::WidgetType::Label;
            return response.widget_info(|| egui::WidgetInfo::labeled(kind, true, title));
        }
        Icon::Down.draw(&p, r.right_center() - vec2(13., 0.), 13., c.muted);
        let response = art::named(response, "Keep these files in a folder of your own");
        if let Some(place) = choices(&response, false) {
            self.keep_files(ctx, place);
        }
    }

    /// The same offer above the message box, once there is something to keep.
    pub(super) fn loose_offer(&self, ui: &mut Ui) -> Option<Place> {
        let i = self.desk.active;
        let s = self.desk.session();
        if !s.loose() || self.keeping.is_some() || self.can_move(i).is_err() {
            return None;
        }
        let files = self.explorer[&i].workspace.files.len();
        let id = egui::Id::new(("keep files later", &s.id));
        if files == 0 || ui.data(|d| d.get_temp(id).unwrap_or(false)) {
            return None;
        }
        let text = match files {
            1 => "1 file is in a temporary folder".to_owned(),
            n => format!("{n} files are in a temporary folder"),
        };
        let mut place = None;
        ui.horizontal(|ui| {
            place = choices(&ui.button("Keep files…"), true);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Icon::Close.button(ui, 22., false, "Later").clicked() {
                    ui.data_mut(|d| d.insert_temp(id, true));
                }
                let left = egui::Layout::left_to_right(egui::Align::Center);
                ui.with_layout(left, |ui| {
                    ui.add(egui::Label::new(label(&text)).truncate());
                });
            });
        });
        place
    }

    pub(super) fn keep_files(&mut self, ctx: &Context, place: Place) {
        let picker = rfd::FileDialog::new();
        let to = match place {
            Place::New => picker
                .set_title("Keep the files in a new folder")
                .set_file_name("my-project")
                .save_file(),
            Place::Existing => picker
                .set_title("Keep the files in this folder")
                .pick_folder(),
        };
        if let Some(to) = to
            && let Err(e) = self.keep_in(ctx, to, matches!(place, Place::New))
        {
            self.notice = e.to_string();
        }
    }

    /// Every chat that works in the temporary folder, as they all go along.
    fn sharers(&self, dir: &Path) -> Vec<usize> {
        let sessions = self.desk.sessions.iter().enumerate();
        sessions
            .filter(|(_, s)| s.folders.iter().any(|d| d == dir))
            .map(|(i, _)| i)
            .collect()
    }

    pub(super) fn keep_in(&mut self, ctx: &Context, to: PathBuf, new: bool) -> Result<()> {
        ensure!(
            self.keeping.is_none(),
            "Files of another chat are being moved."
        );
        let s = self.desk.session();
        let from = s.folders.iter().find(|dir| loose::is(dir));
        let from = from.context("This chat has a folder already.")?.clone();
        loose::check_profile(&self.store.dir, &from)?;
        ensure!(
            !self.undoing(&s.folders),
            "Wait until the changes are undone."
        );
        for i in self.sharers(&from) {
            self.can_move(i)?;
        }
        let mut made = false;
        if new {
            // The dialog may have asked about one that is there. Only an empty one will do.
            let empty = |dir: &Path| dir.read_dir().is_ok_and(|mut rest| rest.next().is_none());
            if !empty(&to) {
                ensure!(
                    !to.exists(),
                    "{} is there already. Choose Existing folder to add to it.",
                    file_name(&to)
                );
                std::fs::create_dir(&to)
                    .with_context(|| format!("Could not create {}", to.display()))?;
                made = true;
            }
        }
        let checked = model::folders(std::slice::from_ref(&to));
        if made && checked.is_err() {
            let _ = std::fs::remove_dir(&to);
        }
        let to = checked?.remove(0);
        self.keeping = Some(from.clone());
        self.notice.clear();
        self.background(ctx, move || {
            let moved = loose::keep(&from, &to).map_err(|e| {
                if made {
                    let _ = std::fs::remove_dir(&to);
                }
                format!("{e:#}")
            });
            Message::Kept(from, moved.map(|()| to))
        });
        Ok(())
    }

    pub(super) fn kept(&mut self, ctx: &Context, from: &Path, result: Reply<PathBuf>) {
        self.keeping = None;
        let to = match result {
            Ok(to) => to,
            Err(e) => {
                self.notice = e;
                return;
            }
        };
        let name = file_name(&to);
        for i in self.sharers(from) {
            let old = self.desk.sessions[i].folders.clone();
            if let Some(ex) = self.explorer.get_mut(&i) {
                ex.move_documents(from, &to);
            }
            for (session, file) in &mut self.closed {
                if *session == i
                    && let Some(path) = file
                    && let Ok(relative) = path.strip_prefix(from)
                {
                    *path = to.join(relative);
                }
            }
            let place = |dir: &PathBuf| if dir == from { to.clone() } else { dir.clone() };
            let new = old.iter().map(place).collect();
            let reset = self.relocate(ctx, i, &old, new);
            let s = &mut self.desk.sessions[i];
            s.moved = Some(from.to_owned());
            let mut note = format!(
                "The files are in {name} now. The next message starts a fresh provider conversation there, with the recent text of this chat."
            );
            if reset {
                note += " Permissions are back to Ask first.";
            }
            s.note(note, false);
        }
        self.focus_prompt = true;
        self.save_now();
    }
}

/// A quiet line where a chat has no folder yet.
pub(super) fn hint(ui: &mut Ui) {
    let text = "Or just ask. New files wait in a temporary folder until you keep them.";
    ui.add(egui::Label::new(label(text).size(12.)).wrap());
}
