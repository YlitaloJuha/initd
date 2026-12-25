//! Conversions belong to the draft that requested them, never to the front tab.
use super::*;
use crate::{markitdown::Reader, model::Session};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct Documents {
    jobs: HashMap<String, Job>,
}

struct Job {
    paths: Vec<PathBuf>,
    cancel: Arc<AtomicBool>,
    step: Step,
    external_cli: bool,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

type Converted = Vec<(PathBuf, String)>;
enum Step {
    Setup,
    Changed,
    Running(Receiver<Reply<Converted>>, bool),
    Ready(Converted),
    Failed(String),
}

impl Documents {
    pub fn pending(&self, s: &Session) -> bool {
        self.jobs.contains_key(&s.id)
    }

    fn start(&mut self, ctx: &Context, s: &Session, data: &Path, install: bool) {
        let paths = s.draft.documents();
        let cancel = Arc::new(AtomicBool::new(false));
        let reader = Reader::find(data);
        let external_cli = !install && matches!(reader, Some(Reader::Cli(_)));
        let step = if !install && reader.is_none() {
            Step::Setup
        } else {
            let (tx, rx) = mpsc::channel();
            let files = paths.clone();
            let ctx = ctx.clone();
            let data = data.to_owned();
            let flag = cancel.clone();
            thread::spawn(move || {
                let read = || -> Result<Converted> {
                    let reader = if install {
                        Reader::install(&data, &flag)?
                    } else {
                        reader.context("MarkItDown unavailable")?
                    };
                    reader.convert(&files, &flag)
                };
                let _ = tx.send(read().map_err(|e| e.to_string()));
                ctx.request_repaint();
            });
            Step::Running(rx, install)
        };
        self.jobs.insert(
            s.id.clone(),
            Job {
                paths,
                cancel,
                step,
                external_cli,
            },
        );
    }

    pub fn poll(&mut self, s: &mut Session) -> bool {
        if self.jobs.is_empty() && s.draft.markdown.is_empty() {
            return false;
        }
        // One chat's reader setup holds back the install button in the others.
        for job in self.jobs.values_mut() {
            if let Step::Running(rx, _) = &job.step {
                job.step = match rx.try_recv() {
                    Ok(Ok(files)) => Step::Ready(files),
                    Ok(Err(message)) => Step::Failed(message),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Step::Failed("Conversion interrupted".into())
                    }
                    Err(mpsc::TryRecvError::Empty) => continue,
                };
            }
        }
        let paths = s.draft.documents();
        let n = s.draft.markdown.len();
        if paths.is_empty() {
            self.jobs.remove(&s.id);
            s.draft.markdown.clear();
            return n > 0;
        }
        // Removing references only discards their own snapshots. Adding a
        // new source requires a click before reading it or sending the turn.
        if n > 0 {
            s.draft.markdown.retain(|(file, _)| paths.contains(file));
            if s.draft.markdown.len() == paths.len() {
                return n != paths.len();
            }
            s.draft.markdown.clear();
        }
        if n > 0 || self.jobs.get(&s.id).is_some_and(|job| paths != job.paths) {
            self.jobs.insert(
                s.id.clone(),
                Job {
                    paths,
                    cancel: Arc::default(),
                    step: Step::Changed,
                    external_cli: false,
                },
            );
            return n > 0;
        }
        if let Some(job) = self.jobs.get_mut(&s.id)
            && let Step::Ready(files) = &mut job.step
        {
            s.draft.markdown = std::mem::take(files);
            self.jobs.remove(&s.id);
            return true;
        }
        false
    }

    pub fn control(&mut self, ui: &mut Ui, s: &mut Session, data: &Path) -> bool {
        let files = s.draft.documents();
        if files.is_empty() {
            return false;
        }
        let done = !s.draft.markdown.is_empty();
        let hint = if done {
            format!(
                "Including Markdown from {}. Review it in Preview prompt. Turn off to send just the file references.",
                model::count(files.len(), "document")
            )
        } else if self.pending(s) {
            "Turn off MarkItDown to cancel and keep only the file references.".into()
        } else {
            format!(
                "Convert {} locally and include the Markdown in this prompt. Off sends only the file references. Review the extracted text for private content before sending.",
                model::count(files.len(), "document")
            )
        };
        if chat::mode_button(ui, Icon::File, "MarkItDown", done || self.pending(s), &hint) {
            if self.jobs.remove(&s.id).is_some() || done {
                s.draft.markdown.clear();
                return true;
            }
            self.start(ui.ctx(), s, data, false);
        }
        let mut start = None;
        if let Some(job) = self.jobs.get(&s.id) {
            match &job.step {
                Step::Running(_, install) => {
                    dots::show(ui, Sign::Work);
                    ui.label(label(if *install {
                        "Setting up…"
                    } else {
                        "Converting…"
                    }));
                }
                Step::Ready(_) => {}
                Step::Changed => {
                    ui.label(label("Documents changed"));
                    if ui.button("Convert again").clicked() {
                        start = Some(false);
                    }
                }
                Step::Setup | Step::Failed(_) => {
                    let failed = matches!(job.step, Step::Failed(_));
                    if failed && ui.button("Retry").clicked() {
                        start = Some(false);
                    }
                    if !failed || job.external_cli {
                        let source = if files.len() == 1 {
                            chrome::short(&file_name(&files[0]), 40)
                        } else {
                            model::count(files.len(), "document")
                        };
                        ui.end_row();
                        ui.label(label(format!(
                            "Extract Markdown from {source} locally. The provider receives the text when you send. Review it in Preview prompt."
                        )));
                        ui.end_row();
                        if ui
                            .button("Use reference")
                            .on_hover_text("Leave only the file references in your draft")
                            .clicked()
                        {
                            self.jobs.remove(&s.id);
                            s.draft.markdown.clear();
                            return true;
                        }
                        let name = if failed {
                            "Install readers"
                        } else {
                            "Install MarkItDown"
                        };
                        if self.jobs.values().any(|j| matches!(j.step, Step::Running(_, true))) {
                            ui.label(label("Setup in progress"));
                        } else if ui.button(name)
                            .on_hover_text("Download MarkItDown and its document readers into initd’s private Python environment, then convert the files. Requires uv (selects Python 3.13) or Python 3.11–3.14.")
                            .clicked()
                        {
                            start = Some(true);
                        }
                    }
                    if let Step::Failed(message) = &job.step {
                        ui.end_row();
                        ui.add(egui::Label::new(label(message).color(colors().warn)).wrap());
                    }
                }
            }
        }
        if let Some(install) = start {
            self.start(ui.ctx(), s, data, install);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_attachments_drops_stale_results_without_crossing_sessions() {
        let mut docs = Documents::default();
        let route = Route::Single(Provider::Codex);
        let mut s = Session::new(vec![], route);
        let mut other = Session::new(vec![], route);
        let a = PathBuf::from("a.pdf");
        let b = PathBuf::from("b.docx");
        s.draft.add_reference("@a.pdf".into(), a.clone());
        let (tx, rx) = mpsc::channel();
        let flag = Arc::new(AtomicBool::new(false));
        docs.jobs.insert(
            s.id.clone(),
            Job {
                paths: vec![a.clone()],
                cancel: flag.clone(),
                step: Step::Running(rx, false),
                external_cli: false,
            },
        );
        tx.send(Ok(vec![(a.clone(), "old".into())])).unwrap();
        other.draft = s.draft.clone();
        assert!(!docs.poll(&mut other));
        assert!(other.draft.markdown.is_empty() && docs.pending(&s));
        s.draft.add_reference("@b.docx".into(), b.clone());
        docs.poll(&mut s);
        assert!(flag.load(Ordering::Acquire));
        assert!(s.draft.markdown.is_empty() && matches!(docs.jobs[&s.id].step, Step::Changed));
        docs.jobs.remove(&s.id);
        s.draft.markdown = vec![(a, "first".into()), (b.clone(), "second".into())];
        s.draft.text = "Review @b.docx.".into();
        assert!(docs.poll(&mut s));
        assert_eq!(s.draft.markdown, [(b, "second".into())]);
        s.draft.text = "Review @b.docx.bak".into();
        assert!(docs.poll(&mut s));
        assert!(s.draft.markdown.is_empty() && !docs.pending(&s));
    }
    #[test]
    fn a_failed_setup_in_another_chat_no_longer_blocks_this_one() {
        let ctx = Context::default();
        configure(&ctx);
        let mut docs = Documents::default();
        let route = Route::Single(Provider::Codex);
        let mut left = Session::new(vec![], route);
        left.draft.add_reference("@a.pdf".into(), "a.pdf".into());
        let mut front = Session::new(vec![], route);
        front.draft = left.draft.clone();
        let (tx, rx) = mpsc::channel();
        for (s, step) in [(&left, Step::Running(rx, true)), (&front, Step::Setup)] {
            let job = Job {
                paths: s.draft.documents(),
                cancel: Arc::default(),
                step,
                external_cli: false,
            };
            docs.jobs.insert(s.id.clone(), job);
        }
        let mut shows = |text: &str| {
            let out = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    docs.poll(&mut front);
                    docs.control(ui, &mut front, Path::new("data"));
                });
            });
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text))
        };
        assert!(shows("Setup in progress") && !shows("Install MarkItDown"));
        // Only the front chat is drawn while the other one's setup ends.
        tx.send(Err("offline".into())).unwrap();
        assert!(shows("Install MarkItDown") && !shows("Setup in progress"));
        docs.poll(&mut left);
        assert!(matches!(&docs.jobs[&left.id].step, Step::Failed(e) if e == "offline"));
    }
}
