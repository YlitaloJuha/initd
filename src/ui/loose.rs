//! A chat without a folder works in a temporary one. This starts it, says so beside the files, and
//! gives them a place of their own when asked.
use super::*;
use crate::workspace::loose;
use egui::{Popup, Sense, vec2};
use std::ffi::OsString;

#[derive(Clone)]
pub(super) enum Place {
    New,
    Existing,
    /// The one that an agent found.
    There(PathBuf),
}

/// What agents suggested, until it is taken or the files have moved.
#[cfg(any(windows, target_os = "macos"))]
#[derive(Default)]
pub(super) struct Places {
    pub asked: crate::app_tools::Offers,
    offers: HashMap<String, crate::app_tools::Offer>,
}

#[cfg(any(windows, target_os = "macos"))]
impl Places {
    /// The person wrote or answered something after the agent found the place. That may say no, and the agent
    /// cannot take its offer back. If it still fits, it finds the place again.
    pub fn ask_first(&mut self, chat: &str) {
        self.asked.ask_first(chat);
        if let Some(offer) = self.offers.get_mut(chat) {
            offer.at_once = false;
        }
    }

    #[cfg(all(test, target_os = "macos"))]
    pub fn is_empty(&self) -> bool {
        self.offers.is_empty()
    }
}

/// Remembers that the row above the message box was put away.
fn later(chat: &str) -> egui::Id {
    egui::Id::new(("keep files later", chat))
}

pub(super) struct Moving {
    from: PathBuf,
    to: PathBuf,
    /// Someone pressed for it. A move by itself leaves the keyboard where it is.
    pressed: bool,
}

impl Moving {
    pub(super) fn new(from: &Path, to: &Path) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            pressed: false,
        }
    }

    pub(super) fn affects(&self, path: &Path) -> bool {
        trees::overlap(&self.from, path) || trees::overlap(&self.to, path)
    }
}

/// Whether the folder that an agent found has to be made. The person saw its path, so it may not
/// lead anywhere else by now.
fn still_there(to: &Path) -> Result<bool> {
    ensure!(
        !to.is_symlink(),
        "{} is a link now. Choose the folder yourself.",
        file_name(to)
    );
    Ok(!to.exists())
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

/// The place that an agent found, with a button that takes it. What holds the move up stands in
/// place of the path.
#[cfg(any(windows, target_os = "macos"))]
fn suggestion(
    ui: &mut Ui,
    offer: &crate::app_tools::Offer,
    held: Option<String>,
    later: egui::Id,
) -> Option<Place> {
    let mut place = None;
    ui.horizontal(|ui| {
        let path = crate::app_tools::shown(&offer.to);
        let keep = primary(&crate::app_tools::button(&offer.to));
        let keep = ui.add_enabled(held.is_none(), keep);
        if keep
            .clone()
            .tip(format!("Move the files of this chat to\n{path}"))
            .clicked()
        {
            place = Some(Place::There(offer.to.clone()));
        }
        if held.is_none() {
            place = place.take().or(choices(&ui.button("Elsewhere…"), true));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if Icon::Close.button(ui, 22., false, "Later").clicked() {
                ui.data_mut(|d| d.insert_temp(later, true));
            }
            let left = egui::Layout::left_to_right(egui::Align::Center);
            ui.with_layout(left, |ui| {
                // The place matters more than who found it.
                let text = held.unwrap_or_else(|| match ui.available_width() > 260. {
                    true => format!("{} suggests {path}", offer.who.name()),
                    false => path.clone(),
                });
                ui.add(egui::Label::new(label(&text)).truncate());
            });
        });
    });
    place
}

impl App {
    /// Gives the open chat a temporary folder if it has none. Returns whether it is a new one.
    pub(super) fn begin_loose(&mut self) -> Result<bool> {
        if self.moving(self.desk.active) {
            // Sending says so.
            return Ok(false);
        }
        let s = self.desk.session_mut();
        // Someone may have tidied up behind the back of initd.
        if let Some(dir) = s.folders.iter().find(|dir| loose::is(dir)) {
            let missing = !dir.try_exists()?;
            loose::prepare(&self.store.dir, dir)?;
            if missing {
                s.note(
                    "The temporary folder of this chat was gone. It has a new, empty one.",
                    true,
                );
            }
        }
        if !s.folders.is_empty() {
            return Ok(false);
        }
        self.desk.session_mut().folders = vec![loose::create(&self.store.dir)?];
        Ok(true)
    }

    /// Refuses to start something in a folder that is on its way, and says so.
    pub(super) fn stays(&mut self) -> bool {
        let stays = !self.moving(self.desk.active);
        if !stays {
            self.notice = "Wait until the files of this chat have moved.".into();
        }
        stays
    }

    /// Whether the files of this chat are on their way to another folder right now.
    pub(super) fn moving(&self, i: usize) -> bool {
        let folders = &self.desk.sessions[i].folders;
        self.moving_in(folders)
    }

    pub(super) fn moving_in(&self, folders: &[PathBuf]) -> bool {
        self.keeping
            .as_ref()
            .is_some_and(|m| folders.iter().any(|p| m.affects(p)))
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
        if !s.loose() || self.keeping.is_some() {
            return None;
        }
        let id = later(&s.id);
        if ui.data(|d| d.get_temp(id).unwrap_or(false)) {
            return None;
        }
        let can = self.can_move(i);
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(offer) = self.places.offers.get(&s.id) {
            // Background work can go on for days. It holds the move up, and the row says so.
            if self.jobs.contains_key(&i) {
                return None;
            }
            return suggestion(ui, offer, can.err().map(|e| e.to_string()), id);
        }
        if can.is_err() {
            return None;
        }
        let files = self.explorer[&i].workspace.files.iter();
        let own = |file: &&PathBuf| {
            s.folders
                .iter()
                .any(|d| loose::is(d) && file.starts_with(d))
        };
        let files = files.filter(own).count();
        if files == 0 {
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
        if let Place::There(to) = place {
            let kept = still_there(&to).and_then(|new| self.keep_in(ctx, to, new));
            if let Err(e) = kept {
                self.notice = e.to_string();
            }
            return;
        }
        let picker = rfd::FileDialog::new();
        let new = matches!(place, Place::New);
        let to = match place {
            Place::There(_) => None,
            Place::New => picker
                .set_title("Keep the files in a new folder")
                .set_file_name("my-project")
                .save_file(),
            Place::Existing => picker
                .set_title("Keep the files in this folder")
                .pick_folder(),
        };
        self.keep_chosen(ctx, to, new);
    }

    /// The person chose a folder, or none. If it cannot be that one yet, the files must not go to
    /// the one of the agent instead.
    pub(super) fn keep_chosen(&mut self, ctx: &Context, to: Option<PathBuf>, new: bool) {
        #[cfg(any(windows, target_os = "macos"))]
        self.places.ask_first(&self.desk.session().id);
        if let Some(to) = to
            && let Err(e) = self.keep_in(ctx, to, new)
        {
            self.notice = e.to_string();
        }
    }

    /// Every chat that works in the temporary folder, as they all go along.
    fn sharers(&self, dir: &Path) -> Vec<usize> {
        let sessions = self.desk.sessions.iter().enumerate();
        sessions
            .filter(|(_, s)| s.folders.iter().any(|d| d.starts_with(dir)))
            .map(|(i, _)| i)
            .collect()
    }

    /// Takes what the agents suggested. In a mode that never asks, the files move as soon as
    /// nothing in the chat is under way. Otherwise the offer waits above the message box.
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn suggested_places(&mut self, ctx: &Context) {
        for offer in self.places.asked.take() {
            ctx.data_mut(|d| d.remove::<bool>(later(&offer.chat)));
            self.places.offers.insert(offer.chat.clone(), offer);
        }
        if self.places.offers.is_empty() {
            return;
        }
        let sessions = &self.desk.sessions;
        self.places.offers.retain(|id, offer| {
            let mut chats = sessions.iter().filter(|s| s.id == *id);
            chats.any(|s| s.folders.contains(&offer.from))
        });
        let mut offers = std::mem::take(&mut self.places.offers);
        for offer in offers.values_mut() {
            let i = sessions.iter().position(|s| s.id == offer.chat).unwrap();
            if self.jobs.contains_key(&i) {
                continue;
            }
            // The reply is done. Now or never without a press: Stop means stop, a message that
            // waits or is being written may say no, and work in the background or in another chat
            // of the folder can go on for days. A stricter mode counts too, also when it was
            // chosen during the reply.
            let s = &sessions[i];
            let jobs = model::BOTH.map(|p| self.background_jobs.get(&(i, p)));
            let mut sides = jobs.iter().flatten().flat_map(|job| &job.sides);
            let others_rest = self.sharers(&offer.from).into_iter().all(|k| {
                k == i || sessions[k].queue.is_empty() && self.session_jobs(k).next().is_none()
            });
            let put_away = ctx.data(|d| d.get_temp(later(&s.id)).unwrap_or(false));
            offer.at_once &= !s.paused
                && s.queue.is_empty()
                && s.draft == Default::default()
                && others_rest
                && sides.all(|side| side.targets.is_empty())
                && !put_away
                && s.order.profiles[offer.who as usize].unrestricted();
        }
        self.places.offers = offers;
        // Someone may be drawing on a picture from there.
        if self.keeping.is_some() || self.covered() {
            return;
        }
        let ready = (0..self.desk.sessions.len()).find(|&i| {
            let offer = self.places.offers.get(&self.desk.sessions[i].id);
            // Claude may stay a moment longer.
            offer.is_some_and(|offer| offer.at_once) && self.session_jobs(i).next().is_none()
        });
        if let Some(i) = ready {
            let s = &self.desk.sessions[i];
            let offer = self.places.offers.get_mut(&s.id).unwrap();
            // Only once. After that the person decides.
            offer.at_once = false;
            let to = offer.to.clone();
            let moves = still_there(&to).and_then(|new| self.keep_chat_in(ctx, i, to, new));
            if let Err(e) = moves {
                self.notice = format!("The files of {} did not move. {e}", self.which(i));
            }
        }
    }

    pub(super) fn keep_in(&mut self, ctx: &Context, to: PathBuf, new: bool) -> Result<()> {
        self.keep_chat_in(ctx, self.desk.active, to, new)?;
        if let Some(moving) = &mut self.keeping {
            moving.pressed = true;
        }
        Ok(())
    }

    /// The chat for a notice, which stands over the one in front.
    fn which(&self, i: usize) -> String {
        if i == self.desk.active {
            "this chat".into()
        } else {
            format!("“{}”", self.desk.sessions[i].name())
        }
    }

    fn keep_chat_in(&mut self, ctx: &Context, i: usize, to: PathBuf, new: bool) -> Result<()> {
        ensure!(
            self.keeping.is_none(),
            "Files of another chat are being moved."
        );
        let s = &self.desk.sessions[i];
        let from = s.folders.iter().find(|dir| loose::is(dir));
        let from = from.context("This chat has a folder already.")?.clone();
        loose::check_profile(&self.store.dir, &from)?;
        ensure!(
            !self.undoing(&s.folders),
            "Wait until the changes are undone."
        );
        ensure!(
            !(self.trees.busy
                || (self.trees.owned.iter()).any(|t| trees::overlap(&t.source, &from))),
            "A Git worktree was made from this folder. Merge and remove it first."
        );
        let sharers = self.sharers(&from);
        for &k in &sharers {
            let can = self.can_move(k);
            if k == i {
                can?;
            } else if let Err(e) = can {
                bail!("{} works in this folder too. {e}", self.which(k));
            }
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
        let moving = match self.fits(&from, &to, &sharers) {
            Ok(moving) => moving,
            Err(e) => {
                if made {
                    let _ = std::fs::remove_dir(&to);
                }
                return Err(e);
            }
        };
        let to = moving.to.clone();
        self.keeping = Some(moving);
        // Someone who still thinks up the next message sits in the old folder.
        for &k in &sharers {
            self.desk.sessions[k].suggestion = None;
        }
        if sharers.contains(&self.desk.active) {
            self.notice.clear();
        }
        // The changes of earlier replies stay with their files.
        let replies = sharers.iter().flat_map(|&i| &self.desk.sessions[i].history);
        let replies = replies.filter_map(|e| Some(e.changes.as_ref()?.id.clone()));
        let replies: Vec<_> = replies.collect();
        let store = self.changes_dir();
        self.background(ctx, move || {
            let moved = loose::keep(&from, &to).map_err(|e| {
                if made {
                    let _ = std::fs::remove_dir(&to);
                }
                format!("{e:#}")
            });
            if moved.is_ok() {
                for id in replies {
                    // Old copies may be gone, and then there is nothing to undo.
                    let _ = crate::workspace::turns::relocate(&store, &id, &from, &to);
                }
            }
            Message::Kept(from, moved.map(|left| (to, left)))
        });
        Ok(())
    }

    /// Whether every chat could go on in the new folder. A sent message locks the folders, so
    /// there would be no way to put it right later.
    fn fits(&self, from: &Path, to: &Path, sharers: &[usize]) -> Result<Moving> {
        let to = model::folders(&[to.to_owned()])?.remove(0);
        ensure!(
            !to.starts_with(model::normalise(&self.store.dir)?),
            "Choose a folder outside of the data of initd."
        );
        if let Some(reason) = self.held_up(&to) {
            bail!("{reason}");
        }
        // A request can outlive its dialog. Its answer looks up the original
        // repository path and must arrive before kept() moves the push state.
        let moving = Moving::new(from, &to);
        ensure!(
            !self
                .pushes
                .iter()
                .any(|(root, push)| push.asking_host() && moving.affects(root)),
            "Wait until the pull request check or creation has finished."
        );
        for &i in sharers {
            let s = &self.desk.sessions[i];
            for root in s.folders.iter().filter(|dir| dir.starts_with(from)) {
                let target = model::follow(root, from, &to);
                let others = s
                    .folders
                    .iter()
                    .filter(|dir| !dir.starts_with(from) && **dir != target);
                for other in others {
                    ensure!(
                        !trees::overlap(other, &target),
                        "“{}” works in {} too. Choose that folder itself or one outside of it.",
                        s.name(),
                        file_name(other)
                    );
                }
            }
        }
        Ok(moving)
    }

    pub(super) fn kept(
        &mut self,
        ctx: &Context,
        from: &Path,
        result: Reply<(PathBuf, loose::Left)>,
    ) {
        let pressed = self.keeping.take().is_some_and(|moving| moving.pressed);
        let (to, left) = match result {
            Ok(done) => done,
            Err(e) => {
                let sharers = self.sharers(from);
                self.notice = match sharers.first() {
                    Some(&i) if !sharers.contains(&self.desk.active) => {
                        format!("The files of {} did not move. {e}", self.which(i))
                    }
                    _ => e,
                };
                return;
            }
        };
        let name = file_name(&to);
        let left = left_behind(left.as_deref(), from);
        if let Some(left) = &left {
            self.notice = format!("The files are in {name} now. {left}");
        }
        let sharers = self.sharers(from);
        for &i in &sharers {
            if let Some(ex) = self.explorer.get_mut(&i) {
                ex.follow(from, &to);
            }
            let old = self.desk.sessions[i].folders.clone();
            let new = old
                .iter()
                .map(|dir| model::follow(dir, from, &to))
                .collect();
            let reset = self.relocate(ctx, i, &old, new);
            let s = &mut self.desk.sessions[i];
            s.moved = Some((from.to_owned(), to.clone()));
            if s.history.is_empty() {
                continue;
            }
            let mut note = format!(
                "The files are in {name} now. The next message starts a fresh provider conversation there, with the recent text of this chat."
            );
            if reset {
                note += " Permissions are back to Ask first.";
            }
            if let Some(left) = &left {
                note = format!("{note} {left}");
            }
            s.note(note, false);
            let said = s.history.len();
            for thread in s.threads.iter_mut().chain(&mut s.freehand_threads) {
                thread.before = said;
            }
        }
        let there = |path: &Path| model::follow(path, from, &to);
        let desk = &mut self.desk;
        desk.skills.follow(from, &to);
        let comments = (desk.sessions.iter_mut().enumerate())
            .filter(|(i, _)| sharers.contains(i))
            .flat_map(|(_, s)| s.comments.iter_mut().map(|c| &mut c.subject.root));
        let commands = desk.commands.iter_mut().map(|c| &mut c.folder);
        let templates = desk.session_templates.iter_mut();
        let templates = templates.flat_map(|t| t.folders.iter_mut().chain(&mut t.worktrees));
        for dir in comments.chain(commands).chain(templates) {
            *dir = there(dir);
        }
        // What was written for a commit but not used yet, and the files that were closed.
        let drafts = self.drafts.drain();
        self.drafts = drafts.map(|(root, d)| (there(&root), d)).collect();
        let pushes = self.pushes.drain();
        self.pushes = pushes.map(|(root, p)| (there(&root), p)).collect();
        for (_, file) in &mut self.closed {
            *file = file.as_deref().map(there);
        }
        // Pictures are looked up again, where they are now.
        self.stacks = Default::default();
        if pressed
            && sharers.contains(&self.desk.active)
            && !self.covered()
            && ctx.memory(|m| m.focused().is_none())
        {
            self.focus_prompt = true;
        }
        self.save_now();
    }
}

/// Says which originals are still there after all of them were copied.
fn left_behind(names: Option<&[OsString]>, from: &Path) -> Option<String> {
    const SHOWN: usize = 3;
    let Some(names) = names else {
        return Some(format!(
            "initd could not look into {} afterwards, so some originals may still be there.",
            from.display()
        ));
    };
    let shown: Vec<_> = (names.iter().take(SHOWN))
        .map(|name| name.to_string_lossy())
        .collect();
    let more = match names.len() {
        0 => return None,
        n if n > SHOWN => format!(" and {} more", n - SHOWN),
        _ => String::new(),
    };
    Some(format!(
        "Some originals could not be fully copied, compared or removed, and stay in {}: {}{more}.",
        from.display(),
        shown.join(", ")
    ))
}

/// A quiet line where a chat has no folder yet.
pub(super) fn hint(ui: &mut Ui) {
    let text = "Or just ask. New files wait in a temporary folder until you keep them.";
    ui.add(egui::Label::new(label(text).size(12.)).wrap());
}
