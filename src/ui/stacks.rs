//! Both stacks belong to the chat. The global Agents view remains available
//! from Flick for managing work in other sessions.
use super::*;
use egui::{Align2, FontId, Rect, Sense, vec2};

mod cards;
mod list;
pub(super) use list::agent_list_takes_wheel;
mod preview;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Kind {
    Files,
    Agents,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Entry(usize),
    Live(Provider),
    Draft,
}

pub(super) struct Item {
    path: PathBuf,
    source: Source,
}
impl Item {
    fn name(&self, media: &Path) -> String {
        if self.path.starts_with(media) && paint::is_image(&self.path) {
            "Image".into()
        } else {
            file_name(&self.path)
        }
    }
    fn origin(&self, s: &model::Session) -> String {
        match self.source {
            Source::Entry(n) => format!("{} · Message {}", s.history[n].author, n + 1),
            Source::Live(p) => format!("{} · In progress", p.name()),
            Source::Draft => "Your draft".into(),
        }
    }
}

/// The running job an agent belongs to, so its Stop reaches the right one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    Active,
    Background(Provider),
}

pub(super) struct Agent {
    provider: Provider,
    id: Option<String>,
    name: String,
    status: String,
    recent: bool,
    history: Option<usize>,
    waiting: bool,
    owner: Option<Owner>,
    age: Option<Duration>,
    stoppable: bool,
}
impl Agent {
    fn finished(&self) -> bool {
        !self.waiting && (self.recent || !model::agent_active(&self.status))
    }

    fn ink(&self) -> Color32 {
        if self.waiting {
            colors().warn
        } else if matches!(self.status.as_str(), "failed" | "interrupted" | "killed") {
            colors().red
        } else if self.recent || !model::agent_active(&self.status) {
            colors().muted
        } else {
            colors().good
        }
    }
}

#[derive(Default)]
pub(super) struct Stacks {
    session: String,
    entries: usize,
    last_provider: [Option<usize>; 2],
    saved: usize,
    pub(super) files: Vec<Item>,
    pub(super) agents: Vec<Agent>,
    /// Absolute prompt rows, including turns before "Load earlier messages".
    pub(super) chapters: Vec<usize>,
    pub(super) jump: Option<usize>,
    pub(super) reading: Option<usize>,
    pub(super) at_bottom: bool,
    pub(super) new_file: bool,
    /// The first picture card shown when they do not all fit.
    start: usize,
    show_finished: bool,
    selection: Option<(Kind, usize)>,
    restore_focus: Option<egui::Id>,
    preview: Option<preview::Preview>,
}

impl Stacks {
    fn focus(&self) -> usize {
        if self.at_bottom {
            return self.files.len().saturating_sub(1);
        }
        let n = self.reading.unwrap_or_default();
        let past = &self.files[..self.saved];
        let end = past.partition_point(|item| matches!(item.source, Source::Entry(i) if i<=n));
        if end == 0 {
            return 0;
        }
        let source = past[end - 1].source;
        past[..end].partition_point(|item| item.source != source)
    }

    // The stack is for pictures. Code and other files a turn touched stay in
    // the transcript and the Git changes panel.
    fn extend(&mut self, source: Source, paths: &[PathBuf]) {
        let pictures = paths.iter().filter(|path| paint::is_image(path));
        self.files.extend(pictures.map(|path| Item {
            path: path.clone(),
            source,
        }));
    }

    fn len(&self, kind: Kind) -> usize {
        match kind {
            Kind::Files => self.files.len(),
            Kind::Agents => self.agents.len(),
        }
    }

    fn select(&mut self, kind: Kind, n: usize) {
        self.selection = Some((kind, n));
        self.preview = None;
    }
}

impl App {
    pub(super) fn sync_stacks(&mut self) {
        let s = self.desk.session();
        self.paint.scope(&s.folders, &self.store.media);
        let idx = self.desk.active;
        let deck = &mut self.stacks;
        if deck.session != s.id || deck.entries > s.history.len() {
            *deck = Stacks {
                session: s.id.clone(),
                at_bottom: true,
                ..Default::default()
            };
        }
        // Checkpointed history is append-only. Only the live tail and draft
        // change between entries. Keep repeated paths from different turns.
        // The user's own attachments are not new to them.
        let received = |deck: &Stacks| {
            let from_agent = |item: &&Item| match item.source {
                Source::Entry(i) => !s.history[i].input,
                Source::Live(_) => true,
                Source::Draft => false,
            };
            deck.files.iter().filter(from_agent).count()
        };
        let old_count = received(deck);
        let selected_file = deck
            .selection
            .filter(|(kind, _)| *kind == Kind::Files)
            .and_then(|(_, n)| Some((n, deck.files.get(n)?.path.clone())));
        if !deck.at_bottom && deck.entries < s.history.len() {
            *self.show_history.entry(idx).or_insert(60) += s.history.len() - deck.entries;
        }
        deck.files.truncate(deck.saved);
        for (i, e) in s.history.iter().enumerate().skip(deck.entries) {
            deck.extend(Source::Entry(i), &e.files);
            if e.input {
                deck.chapters.push(i);
            }
            if !e.input
                && e.work.is_some()
                && let Some(p) = BOTH.into_iter().find(|p| e.author == p.name())
            {
                deck.last_provider[p as usize] = Some(i);
            }
        }
        deck.entries = s.history.len();
        deck.saved = deck.files.len();
        let selected_agent = deck.selection.and_then(|(kind, n)| {
            if kind == Kind::Agents {
                deck.agents.get(n).map(|a| (a.provider, a.id.clone()))
            } else {
                None
            }
        });
        deck.agents.clear();
        let jobs = self
            .jobs
            .get(&idx)
            .map(|job| (Owner::Active, job))
            .into_iter()
            .chain(BOTH.into_iter().filter_map(|p| {
                self.background_jobs
                    .get(&(idx, p))
                    .map(|job| (Owner::Background(p), job))
            }));
        for (owner, job) in jobs {
            let can_stop = !job.stopping();
            let p = job.route.provider();
            let live = &job.sides[p as usize];
            deck.extend(Source::Live(p), &live.files);
            let waiting = !live.requests.is_empty();
            let status = if job.stopping() {
                "Stopping"
            } else if waiting {
                "Needs you"
            } else if job.background() {
                "Background"
            } else if live.activity.is_empty() {
                "Working"
            } else {
                &live.activity
            };
            deck.agents.push(Agent {
                provider: p,
                id: None,
                name: p.name().into(),
                status: status.into(),
                recent: false,
                history: None,
                waiting,
                owner: Some(owner),
                age: Some(job.elapsed()),
                stoppable: can_stop,
            });
            for (id, (name, status)) in &live.agents {
                let active = model::agent_active(status);
                deck.agents.push(Agent {
                    provider: p,
                    id: Some(id.clone()),
                    name: if name.is_empty() { id } else { name }.clone(),
                    status: status.clone(),
                    recent: false,
                    history: None,
                    waiting: false,
                    owner: Some(owner),
                    age: live.since.get(id).filter(|_| active).map(Instant::elapsed),
                    stoppable: can_stop && active && live.targets.contains_key(id),
                });
            }
        }
        if !deck.at_bottom && received(deck) > old_count {
            deck.new_file = true;
        }
        deck.extend(Source::Draft, &s.draft.inputs());
        // Live images arrive ahead of the draft's.
        if let Some((n, path)) = selected_file
            && deck.files.get(n).is_none_or(|f| f.path != path)
            && let Some(n) = deck.files.iter().rposition(|f| f.path == path)
        {
            deck.selection = Some((Kind::Files, n));
        }
        // Keep the latest recorded run for each provider when it goes idle.
        // An old thread id alone does not mean a process is running.
        for p in BOTH {
            if let Some(entry) = deck.last_provider[p as usize]
                && !deck
                    .agents
                    .iter()
                    .any(|a| a.provider == p && a.id.is_none())
            {
                let e = &s.history[entry];
                deck.agents.push(Agent {
                    provider: p,
                    id: None,
                    name: p.name().into(),
                    status: if e.failed { "Failed" } else { "Finished" }.into(),
                    recent: true,
                    history: Some(entry),
                    waiting: false,
                    owner: None,
                    age: None,
                    stoppable: false,
                });
            }
        }
        for sub in &s.subsessions {
            if !deck
                .agents
                .iter()
                .any(|a| a.provider == sub.provider && a.id.as_ref() == Some(&sub.id))
            {
                deck.agents.push(Agent {
                    provider: sub.provider,
                    id: Some(sub.id.clone()),
                    name: if sub.description.is_empty() {
                        &sub.id
                    } else {
                        &sub.description
                    }
                    .clone(),
                    status: sub.status.clone(),
                    recent: true,
                    history: None,
                    waiting: false,
                    owner: None,
                    age: None,
                    stoppable: false,
                });
            }
        }
        deck.agents
            .sort_by_key(|a| (!a.waiting, a.recent, !model::agent_active(&a.status)));
        if let Some((p, id)) = selected_agent {
            deck.selection = deck
                .agents
                .iter()
                .position(|a| a.provider == p && a.id == id)
                .map(|n| (Kind::Agents, n));
        }
    }

    pub(super) fn toggle_stack(&mut self, ctx: &Context, kind: Kind) {
        let visible = match kind {
            Kind::Agents => &mut self.desk.appearance.agents,
            Kind::Files => &mut self.desk.appearance.thumbnails,
        };
        *visible = !*visible;
        self.changed(ctx);
    }

    pub(super) fn show_stack(&mut self, ctx: &Context, kind: Kind) {
        self.hide_chat = false;
        self.sync_stacks();
        if self.stacks.len(kind) == 0 {
            self.notice = match kind {
                Kind::Agents => "No agents in this chat yet.",
                Kind::Files => "No images in this chat yet.",
            }
            .into();
            return;
        }
        let visible = match kind {
            Kind::Agents => self.desk.appearance.agents,
            Kind::Files => self.desk.appearance.thumbnails,
        };
        if !visible {
            self.toggle_stack(ctx, kind);
        }
        self.open_stack(
            kind,
            if kind == Kind::Files {
                self.stacks.focus()
            } else {
                0
            },
            None,
        );
    }

    fn open_stack(&mut self, kind: Kind, n: usize, focus: Option<egui::Id>) {
        self.stacks.restore_focus = focus;
        self.stacks.select(kind, n);
        self.dialog = Dialog::Stack;
    }
}
