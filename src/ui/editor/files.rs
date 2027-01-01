//! File reads, saves and reloads can finish in any order, including after a tab closed.
use super::*;
use crate::locations::Location;
use std::sync::Weak;

#[derive(Default)]
pub(in crate::ui) struct Opens {
    latest: u64,
    pending: HashMap<u64, PathBuf>,
}

impl Opens {
    pub(super) fn start(&mut self) {
        self.latest += 1;
    }

    fn read(&mut self, path: &Path) -> u64 {
        self.start();
        // Do not install an earlier revision as an already-open tab when a
        // second read of that same file is on the way.
        self.pending.retain(|_, other| other != path);
        self.pending.insert(self.latest, path.to_owned());
        self.latest
    }

    /// Older reads must not reopen a tab the user closed or detached.
    pub(in crate::ui) fn cancel(&mut self) {
        self.pending.clear();
    }
}

pub(in crate::ui) struct Reload {
    path: PathBuf,
    saved: Weak<String>,
    disk: Option<Document>,
}

impl Explorer {
    /// An image paste is already an edit while the clipboard is being read.
    /// Its file and Markdown link are published together when the tab paints.
    pub(in crate::ui) fn unsaved(&self, doc: &Document) -> bool {
        doc.dirty() || self.pages.get(&doc.path).is_some_and(|p| p.paste.is_some())
    }

    pub(in crate::ui) fn has_unsaved(&self) -> bool {
        self.docs.iter().any(Document::dirty) || self.pages.values().any(|p| p.paste.is_some())
    }

    pub(in crate::ui) fn updated_docs(&mut self, docs: Vec<Reload>) {
        for Reload { path, saved, disk } in docs {
            let Some(doc) = self.docs.iter_mut().find(|doc| doc.path == path) else {
                continue;
            };
            // A save or a reopened tab has its own baseline. A keystroke alone
            // keeps the baseline, so a conflicting external edit still shows.
            if self.saving.contains(&path) || !saved.ptr_eq(&doc.saved_revision()) {
                continue;
            }
            match disk {
                Some(updated) if updated.path == path && doc.same_revision(&updated) => {
                    self.stale.remove(&path);
                }
                Some(updated)
                    if updated.path == path
                        && !doc.dirty()
                        && self.pages.get(&path).is_none_or(|p| p.paste.is_none()) =>
                {
                    *doc = updated;
                    self.pages.remove(&path);
                    self.stale.remove(&path);
                }
                _ => {
                    self.stale.insert(path);
                }
            }
        }
    }

    /// Choosing a tab directly supersedes an earlier request to jump to a file.
    pub(in crate::ui) fn select_tab(&mut self, ctx: &Context, session: usize, n: usize) {
        self.opens.start();
        self.select_document(ctx, session, n, None);
    }

    fn select_document(&mut self, ctx: &Context, session: usize, n: usize, jump: Option<Location>) {
        self.leave(ctx, session, n, jump.as_ref().map(|loc| loc.line));
        self.active = Some(n);
        self.close_dirty = None;
        self.jump = jump;
        remember_file(&mut self.recent_files, &self.docs[n].path);
    }
}

impl App {
    pub(in crate::ui) fn open_at(
        &mut self,
        ctx: &Context,
        path: PathBuf,
        jump: Option<crate::locations::Location>,
    ) {
        let i = self.desk.active;
        let roots = self.desk.session().folders.clone();
        let path = match self.session_file(path) {
            Ok(path) => path,
            Err(error) => {
                self.explorer.entry(i).or_default().opens.start();
                self.notice = error.to_string();
                return;
            }
        };
        if paint::is_image(&path) {
            self.explorer.entry(i).or_default().opens.start();
            if let Ok(p) = model::normalise(&path)
                && (p.starts_with(&self.store.media) || roots.iter().any(|r| p.starts_with(r)))
            {
                self.preview(ctx, p, None);
            } else {
                self.notice = "Image is outside the session folders.".into();
            }
            return;
        }
        let request = self.explorer.entry(i).or_default().opens.read(&path);
        self.background(ctx, move || {
            let mut jump = jump;
            let doc = Document::open(path.clone(), &roots).map_err(|error| {
                if error.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                    anyhow::anyhow!("Could not find {} in the session folders. The file may have moved or the reference may be incomplete.", path.display())
                } else {
                    error.context(format!("Could not open {}", path.display()))
                }
            });
            if let (Ok(doc), Some(loc)) = (&doc, &mut jump) {
                loc.path.clone_from(&doc.path);
            }
            Message::Loaded(i, request, doc.map_err(|e| format!("{e:#}")), jump)
        });
    }

    pub(in crate::ui) fn file_loaded(
        &mut self,
        ctx: &Context,
        i: usize,
        request: u64,
        result: Reply<Document>,
        jump: Option<Location>,
    ) {
        let ex = self.explorer.entry(i).or_default();
        if ex.opens.pending.remove(&request).is_none() {
            return;
        }
        let latest = request == ex.opens.latest;
        let doc = match result {
            Ok(doc) => doc,
            Err(error) => {
                if latest {
                    self.notice = error;
                }
                return;
            }
        };
        if !self.desk.sessions[i]
            .folders
            .iter()
            .any(|dir| doc.path.starts_with(dir))
        {
            return;
        }
        let index = ex
            .docs
            .iter()
            .position(|d| d.path == doc.path)
            .unwrap_or_else(|| {
                ex.docs.push(doc);
                ex.docs.len() - 1
            });
        // The last click takes focus. Keep a usable first tab even if a
        // subsequent open fails or is still pending.
        if !latest && ex.active.is_some() {
            return;
        }
        ex.select_document(ctx, i, index, jump);
        if i == self.desk.active {
            let path = &ex.docs[index].path;
            if let Some((n, _)) = ex
                .workspace
                .tabs()
                .iter()
                .enumerate()
                .filter(|(_, r)| path.starts_with(r))
                .max_by_key(|(_, p)| p.as_os_str().len())
            {
                ex.repo = n;
            }
            self.show_editor();
        }
    }

    pub(in crate::ui) fn refresh_documents(&self, ctx: &Context, i: usize) {
        let state = &self.explorer[&i];
        let version = state.generation;
        if state.docs.is_empty() {
            return;
        }
        let paths = state
            .docs
            .iter()
            .map(|d| (d.path.clone(), d.saved_revision()))
            .collect::<Vec<_>>();
        let roots = self.desk.sessions[i].folders.clone();
        self.background(ctx, move || {
            let docs = paths
                .into_iter()
                .map(|(path, saved)| {
                    let disk = Document::open(path.clone(), &roots).ok();
                    Reload { path, saved, disk }
                })
                .collect();
            Message::UpdatedDocs(i, version, docs)
        });
    }

    pub(super) fn write_snapshot(&self, ctx: &Context, session: usize, mut pending: Document) {
        self.background(ctx, move || {
            let path = pending.path.clone();
            let result = pending
                .save()
                .map(|()| pending)
                .map_err(|e| format!("{e:#}"));
            Message::Saved(session, path, result)
        });
    }

    pub(in crate::ui) fn file_saved(
        &mut self,
        ctx: &Context,
        i: usize,
        path: PathBuf,
        result: Reply<Document>,
    ) {
        if let Some(ex) = self.explorer.get_mut(&i) {
            let next = ex.queued_saves.remove(&path);
            match result {
                Ok(saved) => {
                    if let Some(doc) = ex.docs.iter_mut().find(|d| d.path == path) {
                        doc.acknowledge(saved.clone());
                        ex.stale.remove(&path);
                        if let Some(mut pending) = next {
                            pending.acknowledge(saved);
                            if pending.dirty() {
                                // Keep the path busy throughout. Dispatch and closing
                                // must wait for the requested follow-up revision too.
                                self.write_snapshot(ctx, i, pending);
                                return;
                            }
                        }
                    }
                    ex.saving.remove(&path);
                    self.refresh(ctx, i);
                }
                Err(e) => {
                    // A queued snapshot must never overwrite a failed or conflicting save.
                    ex.saving.remove(&path);
                    let message = format!("Could not save {} · {e}", file_name(&path));
                    // Every queue sharing this file waited for the
                    // save. Let the owner resolve it before a CLI
                    // can start on the old revision.
                    for s in &mut self.desk.sessions {
                        if !s.queue.is_empty()
                            && (!s.paused || s.armed)
                            && s.folders.iter().any(|r| path.starts_with(r))
                        {
                            s.hold();
                            s.note(format!("Queue paused · {message}"), true);
                        }
                    }
                    self.notice = message;
                    self.changed(ctx);
                }
            }
        }
    }
}
