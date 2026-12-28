//! Find in files: the palette's window and keys for the lines that contain a text.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use workspace::search;

/// Dropped when its result is no longer wanted, which also stops Git.
struct Search {
    cancel: Arc<AtomicBool>,
    found: Receiver<search::Found>,
}
impl Drop for Search {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(in crate::ui) struct Files {
    session: usize,
    folders: Vec<PathBuf>,
    /// When to search, a moment after the last key.
    due: Option<Instant>,
    search: Option<Search>,
    pub note: String,
}

impl Files {
    /// Connect one worker. Replacing the receiver cancels the previous search
    /// and drops any results it had already sent.
    pub fn begin(&mut self) -> (Arc<AtomicBool>, mpsc::Sender<search::Found>) {
        self.due = None;
        let (tx, found) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.search = Some(Search {
            cancel: cancel.clone(),
            found,
        });
        (cancel, tx)
    }

    fn finished(&mut self) -> Option<search::Found> {
        let found = match self.search.as_ref()?.found.try_recv() {
            Ok(found) => found,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => search::Found {
                partial: true,
                ..Default::default()
            },
        };
        self.search = None;
        Some(found)
    }
}

impl Palette {
    /// The heading and the width of the window.
    pub fn window(&self) -> (&'static str, f32) {
        match self.files {
            Some(_) => ("Find in files", 640.),
            None => ("Search everywhere", 490.),
        }
    }

    pub fn stop(&mut self) {
        if let Some(files) = &mut self.files {
            files.due = None;
            files.search = None;
        }
    }
}

impl App {
    /// The text and the lines stay for the next match to open, with a search for what is new.
    pub(in crate::ui) fn find_in_files(&mut self) {
        let session = self.desk.active;
        self.dialog = Dialog::Palette;
        let p = &mut self.palette;
        if p.files.as_ref().is_none_or(|f| f.session != session) {
            *p = Palette::default();
        }
        p.focus = true;
        let files = p.files.get_or_insert_default();
        files.session = session;
        files.due = Some(Instant::now());
    }

    /// Searches once nobody is typing, and returns what to say while there are no lines.
    pub(super) fn search_files(&mut self, ctx: &Context, edited: bool) -> &'static str {
        let p = &mut self.palette;
        let Some(files) = &mut p.files else {
            return "";
        };
        let folders = &self.desk.session().folders;
        let ex = &self.explorer[&self.desk.active];
        let changed_folders = files.folders != *folders;
        if edited || changed_folders || files.session != self.desk.active {
            p.matches.clear();
            p.select = 0;
            files.search = None;
            files.note.clear();
            files.session = self.desk.active;
            if changed_folders {
                files.folders.clone_from(folders);
            }
            let delay = if edited {
                Duration::from_millis(150)
            } else {
                Duration::ZERO
            };
            files.due = Some(Instant::now() + delay);
        }
        if folders.is_empty() {
            return "Choose folders for this session first.";
        } else if p.query.trim().chars().count() < 2 {
            return "";
        }
        if let Some(due) = files.due {
            let wait = due.saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
            } else if ex.workspace.roots == *folders {
                let (flag, tx) = files.begin();
                let ctx = ctx.clone();
                let (dirs, query) = (ex.workspace.tabs(), p.query.clone());
                thread::spawn(move || {
                    let until = Instant::now() + Duration::from_secs(20);
                    let _ = tx.send(search::search(&dirs, &query, until, &flag));
                    ctx.request_repaint();
                });
            }
        }
        if let Some(found) = files.finished() {
            let lower = text::lower(&p.query);
            let unsaved = ex.docs.iter().any(|doc| {
                let listed = found.files.contains_key(&doc.path);
                doc.dirty() && (listed || text::contains(doc.text(), &lower))
            });
            files.note = [
                (unsaved, "Unsaved edits are not searched."),
                (found.partial, "Not all files were searched."),
                (
                    found.more,
                    "More lines match. Type more to narrow them down.",
                ),
            ]
            .into_iter()
            .filter_map(|(applies, note)| applies.then_some(note))
            .collect::<Vec<_>>()
            .join(" ");
            p.matches.clear();
            for (path, lines) in found.files {
                for (line, found) in lines {
                    let at = crate::locations::Location {
                        path: path.clone(),
                        line,
                        column: found.column,
                    };
                    let found = Found {
                        lead: format!("{line:>5}"),
                        text: found.text,
                        hit: found.hit,
                    };
                    p.matches.push((found, Target::Line(at)));
                }
            }
            p.select = p.select.min(p.matches.len().saturating_sub(1));
        }
        if files.due.is_some() || files.search.is_some() {
            "Searching…"
        } else {
            "No matches"
        }
    }
}
