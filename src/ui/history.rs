//! Git history is independent of the working tree and its scroll position.
mod comments;
mod commit;
mod diff;
mod files;
mod graph;
mod inspection;
mod leaks;
mod outbox;
mod reply;
mod request;
mod review;
mod ship;
use super::*;
use crate::workspace::history::{self as git, Commit, Log};
pub(super) use commit::Draft;
use egui::{Align2, FontId, Rect, Sense, vec2};
pub(super) use inspection::Inspection;
pub(super) use outbox::Outbox;
pub(super) use reply::Past;
pub(super) use review::Review;
pub(super) use ship::Push;

const PAGE: usize = 100;
const ROW_HEIGHT: f32 = 43.;

// A new selection drops the old receiver. A late reply can never fill the
// panel for another repository, revision, or file.
struct Task<T>(Receiver<Reply<T>>);
impl<T: Send + 'static> Task<T> {
    fn start(ctx: &Context, read: impl FnOnce() -> Result<T> + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(read().map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        Self(rx)
    }
    fn poll(&self) -> Option<Reply<T>> {
        match self.0.try_recv() {
            Ok(reply) => Some(reply),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Git reader stopped.".into())),
        }
    }
}

struct Graph {
    log: Log,
    rows: Vec<graph::Row>,
    width: f32,
}
impl Graph {
    fn new(log: Log) -> Self {
        let rows = graph::layout(&log.commits);
        let width = graph::width(&rows);
        Self { log, rows, width }
    }
}

#[derive(Default)]
pub(super) struct View {
    root: PathBuf,
    version: (usize, u64),
    collapsed: bool,
    current_only: bool,
    limit: usize,
    graph: Option<Graph>,
    pending: Option<Task<Graph>>,
    selected: String,
    error: String,
}

impl View {
    fn fetch(&mut self, ctx: &Context, limit: usize) {
        let root = self.root.clone();
        let all = !self.current_only;
        self.limit = limit;
        self.error.clear();
        self.pending = Some(Task::start(ctx, move || {
            git::log(&root, all, limit).map(Graph::new)
        }));
    }

    pub(super) fn panel(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        version: (usize, u64),
    ) -> Option<Inspection> {
        let changed = self.root != root || self.version.0 != version.0;
        if changed || self.version != version {
            self.pending = None;
            self.error.clear();
            if changed {
                self.graph = None;
                self.selected.clear();
                self.limit = PAGE;
            }
            self.root = root.to_owned();
            self.version = version;
            if !self.collapsed {
                self.fetch(ui.ctx(), self.limit.max(PAGE));
            } else {
                self.graph = None;
            }
        }
        let room = ui.available_height();
        let panel = if self.collapsed {
            egui::TopBottomPanel::bottom("closed commit tree").exact_height(31.)
        } else {
            egui::TopBottomPanel::bottom("commit tree")
                .resizable(true)
                .default_height(room * 0.53)
                .height_range(114.0..=(room - 68.).max(114.))
        };
        panel
            .frame(Frame::new().fill(colors().canvas))
            .show_separator_line(true)
            .show_inside(ui, |ui| {
                ui.set_min_height(ui.available_height());
                let old = self.current_only;
                let was_closed = self.collapsed;
                ui.horizontal(|ui| {
                    ui.set_height(30.);
                    ui.spacing_mut().item_spacing.x = 2.;
                    let icon = if self.collapsed {
                        Icon::Right
                    } else {
                        Icon::Down
                    };
                    if chrome::control(
                        ui,
                        Some(icon),
                        "Commit tree",
                        colors().fg,
                        false,
                        FontId::new(12.5, bold()),
                    )
                    .clicked()
                    {
                        self.collapsed = !self.collapsed;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.collapsed {
                            return;
                        }
                        let scope = if self.current_only {
                            "Current"
                        } else {
                            "All branches"
                        };
                        let button = chrome::control(
                            ui,
                            None,
                            scope,
                            colors().muted,
                            true,
                            FontId::proportional(11.5),
                        );
                        egui::Popup::menu(&button)
                            .frame(chrome::menu_frame(ui.ctx()))
                            .show(|ui| {
                                ui.set_width(160.);
                                ui.spacing_mut().item_spacing.y = 0.;
                                for (current, name) in
                                    [(false, "All branches"), (true, "Current branch")]
                                {
                                    if chrome::menu_choice(ui, name, self.current_only == current)
                                        .clicked()
                                    {
                                        self.current_only = current;
                                        ui.close();
                                    }
                                }
                            });
                    });
                });
                if was_closed || self.collapsed {
                    if was_closed != self.collapsed {
                        ui.ctx().request_repaint();
                    }
                    return None;
                }
                if old != self.current_only {
                    self.graph = None;
                    self.fetch(ui.ctx(), PAGE);
                } else if self.graph.is_none() && self.pending.is_none() && self.error.is_empty() {
                    self.fetch(ui.ctx(), PAGE);
                }
                self.list(ui)
            })
            .inner
    }

    fn list(&mut self, ui: &mut Ui) -> Option<Inspection> {
        if let Some(result) = self.pending.as_ref().and_then(Task::poll) {
            self.pending = None;
            match result {
                Ok(graph) => self.graph = Some(graph),
                Err(message) => self.error = message,
            }
        }
        if !self.error.is_empty() {
            ui.add(egui::Label::new(label(&self.error).color(colors().warn)).truncate())
                .on_hover_text(&self.error);
            if ui.button("Retry").clicked() {
                self.fetch(ui.ctx(), self.limit);
            }
        }
        let Some(graph) = &self.graph else {
            if self.pending.is_some() {
                dots::line(ui, Sign::Load, label("Reading commits…"));
            }
            return None;
        };
        let commits = &graph.log.commits;
        if commits.is_empty() {
            ui.label(label("No commits yet."));
            return None;
        }
        let mut inspect = None;
        let mut more = false;
        ScrollArea::vertical()
            .id_salt(("commits", &self.root, self.current_only))
            .auto_shrink([false, false])
            .show_rows(
                ui,
                ROW_HEIGHT,
                commits.len() + usize::from(graph.log.more),
                |ui, range| {
                    for i in range {
                        if i == commits.len() {
                            let caption = if self.pending.is_some() {
                                "Reading commits…"
                            } else {
                                "Load more commits"
                            };
                            ui.horizontal(|ui| {
                                more = ui
                                    .add_enabled(self.pending.is_none(), egui::Button::new(caption))
                                    .clicked();
                                if self.pending.is_some() {
                                    dots::show(ui, Sign::Load);
                                }
                            });
                            break;
                        }
                        let commit = &commits[i];
                        let (r, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), ROW_HEIGHT),
                            Sense::click(),
                        );
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let active = self.selected == commit.id;
                        let p = ui.painter_at(r);
                        let fill = choice_background(ui, r, &resp, active, Color32::TRANSPARENT);
                        graph.rows[i].draw(
                            &p,
                            Rect::from_min_size(r.min, vec2(graph.width, r.height())),
                            commit.head,
                            active,
                            if fill == Color32::TRANSPARENT {
                                colors().canvas
                            } else {
                                fill
                            },
                        );
                        let body = Rect::from_min_max(
                            r.min + vec2(graph.width + 5., 0.),
                            r.max - vec2(6., 0.),
                        );
                        summary(&p, body, commit);
                        let tip = format!(
                            "{}\n{}  ·  {}\n{} {}",
                            commit.subject,
                            commit.author,
                            date(commit.timestamp),
                            commit.id,
                            commit.refs.join(", ")
                        );
                        if art::named(resp, &tip).clicked() {
                            self.selected = commit.id.clone();
                            inspect =
                                Some(Inspection::new(ui.ctx(), self.root.clone(), commit.clone()));
                        }
                    }
                },
            );
        if more {
            self.fetch(ui.ctx(), self.limit.saturating_add(PAGE));
        }
        inspect
    }
}

pub(super) fn deleted(status: &str) -> bool {
    matches!(status, "D" | "DD" | "MD" | "AD")
}

pub(super) fn status_ink(status: &str) -> Color32 {
    match status {
        _ if deleted(status) => colors().red,
        "??" | "A" => colors().good,
        _ => colors().warn,
    }
}

fn date(timestamp: i64) -> String {
    crate::model::local_time(timestamp)
        .map(|t| t.strftime("%d %b %Y, %H:%M").to_string())
        .unwrap_or_default()
}

fn summary(p: &egui::Painter, rect: Rect, commit: &Commit) {
    let mut top = rect;
    top.max.y = rect.center().y + 3.;
    let subject = if commit.subject.is_empty() {
        "Untitled commit"
    } else {
        &commit.subject
    };
    chrome::line(p, top, subject, FontId::proportional(13.), colors().fg);
    let mut meta = rect;
    meta.min.y = rect.center().y - 3.;
    let hash = p.text(
        meta.right_center(),
        Align2::RIGHT_CENTER,
        &commit.id[..7],
        FontId::monospace(11.),
        colors().faint,
    );
    meta.max.x = hash.left() - 5.;
    if commit.head || !commit.refs.is_empty() {
        let name = commit.refs.first().map_or("HEAD", String::as_str);
        let color = if commit.head {
            colors().detail
        } else {
            colors().good
        };
        Icon::Branch.draw(p, meta.left_center() + vec2(6., 0.), 12., color);
        meta.min.x += 16.;
        chrome::line(p, meta, name, FontId::new(11.5, bold()), color);
    } else {
        chrome::line(
            p,
            meta,
            &commit.author,
            FontId::proportional(11.5),
            colors().muted,
        );
    }
}
