//! The window frame, project and branch pickers and the two tool strips.
use super::*;
use egui::{Align, Align2, FontId, Layout, Rect, Response, Sense, StrokeKind, vec2};

pub(super) fn short(text: &str, limit: usize) -> String {
    if text.chars().count() > limit {
        format!(
            "{}…",
            text.chars()
                .take(limit.saturating_sub(1))
                .collect::<String>()
        )
    } else {
        text.to_owned()
    }
}

pub(super) fn control(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    ink: Color32,
    arrow: bool,
    font: FontId,
) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, ink);
    let offset = if icon.is_some() { 19. } else { 0. };
    let width = 10. + offset + galley.size().x + if arrow { 16. } else { 0. };
    let (r, resp) = ui.allocate_exact_size(vec2(width, 23.), Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 5., HOVER);
    }
    if let Some(icon) = icon {
        icon.draw(ui.painter(), r.left_center() + vec2(12., 0.), 15., MUTED);
    }
    if arrow {
        Icon::Down.draw(ui.painter(), r.right_center() - vec2(10., 0.), 11., MUTED);
    }
    let pos = r.left_center() + vec2(5. + offset, -0.5 * galley.size().y);
    ui.painter().galley(pos, galley, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn tab(ui: &mut Ui, icon: Icon, name: &str, selected: bool, max: f32) -> Response {
    let color = if selected { FG } else { MUTED };
    let text = ui
        .painter()
        .layout_no_wrap(name.into(), FontId::proportional(13.), color);
    let (r, response) = ui.allocate_exact_size(
        vec2((37. + text.size().x).min(max.max(50.)), 32.),
        Sense::click(),
    );
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    if selected {
        p.rect_filled(r, 0, CANVAS);
        p.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 2.)), 0, ACCENT);
        p.vline(r.right() - 0.5, r.y_range(), Stroke::new(1_f32, EDGE));
    } else if response.hovered() {
        p.rect_filled(r.shrink(1.), 0, HOVER);
    }
    icon.draw(&p, r.left_center() + vec2(16., 0.), 15., color);
    let origin = r.left_center() + vec2(29., -0.5 * text.size().y);
    p.galley(origin, text, color);
    art::named(response, name)
}

pub(super) fn strip(ui: &mut Ui, draw: impl FnOnce(&mut Ui)) {
    let r = ui.available_rect_before_wrap();
    ui.painter()
        .hline(r.x_range(), r.top() + 31.5, Stroke::new(1_f32, EDGE));
    ui.allocate_ui_with_layout(
        vec2(r.width(), 32.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            draw(ui);
        },
    );
}

impl App {
    pub(super) fn show_tab(&mut self, ctx: &Context, tab: Tab) {
        if let Some(job) = self.jobs.get_mut(&self.desk.active)
            && job.review.is_some()
        {
            job.focus_review = false;
        }
        self.sidebar = true;
        self.tab = tab;
        if ctx.content_rect().width() < 1060. && !self.hide_chat {
            self.hide_editor = true;
        }
    }
    pub(super) fn keeper(&self) -> (Glim, &'static str) {
        if self
            .all_jobs()
            .any(|j| j.sides.iter().any(|s| !s.requests.is_empty()))
        {
            (Glim::Waiting, "Waiting for you")
        } else if self
            .jobs
            .values()
            .any(|j| j.review.is_some() && !j.applying)
        {
            (Glim::Ready, "Ready for review")
        } else if !self.jobs.is_empty() {
            (Glim::Working, "Working")
        } else if !self.background_jobs.is_empty() {
            (Glim::Working, "Background work")
        } else if self.desk.session().history.last().is_some_and(|e| e.failed) {
            (Glim::Failed, "Stopped with an error")
        } else {
            (Glim::Quiet, "Ready")
        }
    }
    pub(super) fn toolbar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("bar")
            .frame(Frame::new().fill(CANVAS))
            .show_separator_line(false)
            .exact_height(40.)
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                let drag = ui.interact(bar, ui.id().with("drag"), Sense::drag());
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                let start = if cfg!(target_os = "macos") && !cfg!(test) {
                    86.
                } else {
                    8.
                };
                let search_width = (bar.width() * 0.25).clamp(182., 300.);
                let mut search = Rect::from_center_size(bar.center(), vec2(search_width, 26.));
                if bar.width() < 1000. {
                    search = search.translate(vec2(47., 0.));
                }
                let left = Rect::from_min_max(
                    bar.min + vec2(start, 0.),
                    egui::pos2(search.left() - 10., bar.bottom()),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(left)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.set_clip_rect(left);
                        self.project_menu(ui, ctx);
                        self.branch_menu(ui, ctx);
                    },
                );
                let button = ui.interact(search, ui.id().with("palette"), Sense::click());
                let hot = button.hovered() || button.has_focus();
                ui.painter().rect_stroke(
                    search,
                    7.,
                    Stroke::new(1_f32, if hot { ACCENT } else { EDGE }),
                    StrokeKind::Inside,
                );
                Icon::Search.draw(
                    ui.painter(),
                    search.left_center() + vec2(15., 0.),
                    15.,
                    FAINT,
                );
                ui.painter().text(
                    search.left_center() + vec2(28., 0.),
                    Align2::LEFT_CENTER,
                    "Search everywhere",
                    FontId::proportional(13.),
                    FAINT,
                );
                if search.width() > 225. {
                    ui.painter().text(
                        search.right_center() - vec2(9., 0.),
                        Align2::RIGHT_CENTER,
                        shortcut("K"),
                        FontId::proportional(11.),
                        FAINT,
                    );
                }
                if art::named(button, "Search files, sessions and actions").clicked() {
                    self.open_palette();
                }
                let right = Rect::from_min_max(
                    egui::pos2(search.right() + 15., bar.top()),
                    bar.max - vec2(9., 0.),
                );
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(right)
                        .layout(Layout::right_to_left(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        let dropdown = Icon::Down.button(ui, 23., false, "More session options");
                        egui::Popup::menu(&dropdown).show(|ui| {
                            if ui
                                .add_enabled(
                                    !self.desk.session().folders.is_empty(),
                                    Button::new("New session with same folders"),
                                )
                                .clicked()
                            {
                                self.new_chat(ctx, true);
                                ui.close();
                            }
                        });
                        if control(
                            ui,
                            Some(Icon::Add),
                            "New session",
                            FG,
                            false,
                            FontId::proportional(13.),
                        )
                        .on_hover_text(shortcut("N"))
                        .clicked()
                        {
                            self.new_chat(ctx, false);
                        }
                    },
                );
            });
    }
    fn project_menu(&mut self, ui: &mut Ui, ctx: &Context) {
        let s = self.desk.session();
        let idx = self.desk.active;
        let folders = &s.folders;
        let locked = !s.history.is_empty()
            || !s.queue.is_empty()
            || s.interrupted
            || self.desk.schedules.iter().any(|a| a.session == s.id);
        let mut label = folders
            .first()
            .map_or_else(|| "Open folder".into(), |p| file_name(p));
        if folders.len() > 1 {
            label.push_str(&format!(" +{}", folders.len() - 1));
        }
        let mut add = false;
        let mut remove = None;
        let button = control(
            ui,
            Some(Icon::Folder),
            &short(&label, if ui.available_width() > 375. { 23 } else { 14 }),
            FG,
            true,
            FontId::new(13., bold()),
        )
        .on_hover_text(label);
        egui::Popup::menu(&button).show(|ui| {
            ui.set_min_width(210.);
            for (n, d) in folders.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(file_name(d))
                        .on_hover_text(d.display().to_string());
                    if !locked && ui.small_button("Remove").clicked() {
                        remove = Some(n);
                        ui.close();
                    }
                });
            }
            if !folders.is_empty() {
                ui.separator();
            }
            if ui
                .button(if locked {
                    "Open folders in a new session…"
                } else {
                    "Add folders…"
                })
                .clicked()
            {
                add = true;
                ui.close();
            }
            if ui.button("Clone from GitHub…").clicked() {
                self.dialog = Dialog::GitHub;
                ui.close();
            }
        });
        if let Some(n) = remove {
            let root = &folders[n];
            let ex = self.explorer.get_mut(&idx).unwrap();
            if ex.saving.iter().any(|p| p.starts_with(root))
                || ex
                    .docs
                    .iter()
                    .any(|doc| doc.path.starts_with(root) && doc.dirty())
            {
                self.notice = "Save or close unsaved files before removing a folder.".into();
                return;
            }
            let active = ex.active.map(|i| ex.docs[i].path.clone());
            ex.docs.retain(|d| !d.path.starts_with(root));
            ex.active = ex
                .docs
                .iter()
                .position(|d| Some(&d.path) == active.as_ref())
                .or_else(|| ex.docs.len().checked_sub(1));
            ex.close_dirty = None;
            ex.stale.retain(|p| !p.starts_with(root));
            ex.pages.retain(|p, _| !p.starts_with(root));
            ex.workspace = Workspace::default();
            ex.repo = 0;
            let session = self.desk.session_mut();
            let removed = session.folders.remove(n);
            session
                .draft
                .references
                .retain(|(_, p)| !p.starts_with(&removed));
            self.refresh(ctx, idx);
            self.changed(ctx);
        }
        if add {
            self.pick(ctx);
        }
    }
    fn branch_menu(&mut self, ui: &mut Ui, ctx: &Context) {
        let ex = &self.explorer[&self.desk.active];
        let ws = &ex.workspace;
        let roots = ws.tabs();
        let Some(repo) = roots
            .get(ex.repo)
            .and_then(|d| ws.repo_for(d))
            .or_else(|| ws.repos.first())
        else {
            return;
        };
        let branch = if repo.branch.is_empty() {
            "Git"
        } else {
            repo.branch.as_str()
        };
        if ui.available_width() < 75. {
            return;
        }
        let max = ((ui.available_width() - 46.) / 7.6).floor() as usize;
        let button = control(
            ui,
            Some(Icon::Branch),
            &short(branch, max),
            FG,
            true,
            FontId::monospace(11.5),
        )
        .on_hover_text(branch);
        let mut select = None;
        egui::Popup::menu(&button).show(|ui| {
            for r in &ws.repos {
                if ui
                    .button(format!(
                        "{}    {}    {} changed",
                        file_name(&r.root),
                        r.branch,
                        r.changes.count
                    ))
                    .clicked()
                {
                    select = roots.iter().position(|p| *p == r.root);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Copy branch name").clicked() {
                ctx.copy_text(branch.to_owned());
                ui.close();
            }
        });
        if let Some(i) = select {
            self.explorer.get_mut(&self.desk.active).unwrap().repo = i;
            self.show_tab(ctx, Tab::Changes);
        }
    }
    pub(super) fn status(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(22.)
            .frame(Frame::new().fill(CANVAS))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 20.;
                ui.horizontal_centered(|ui| {
                    ui.add_space(4.);
                    let (glim, caption) = self.keeper();
                    let (r, response) = ui.allocate_exact_size(vec2(18., 18.), Sense::click());
                    glim.draw(ui, r.center(), 16.);
                    if art::named(response, "Working agents and subsessions").clicked() {
                        self.show_tab(ctx, Tab::Agents);
                    }
                    if !self.jobs.is_empty()
                        || !self.background_jobs.is_empty()
                        || matches!(glim, Glim::Failed)
                    {
                        ui.label(label(caption));
                    }
                    let ex = &self.explorer[&self.desk.active];
                    let doc = ex
                        .active
                        .and_then(|i| ex.docs.get(i))
                        .filter(|_| !self.hide_editor)
                        .map(|d| super::editor::kind(&d.path));
                    let line = ex.line;
                    let has_git = !ex.workspace.repos.is_empty();
                    let repo = ex
                        .workspace
                        .tabs()
                        .get(ex.repo)
                        .and_then(|root| ex.workspace.repo_for(root));
                    let changed = repo.map_or_else(
                        || {
                            ex.workspace
                                .repos
                                .iter()
                                .map(|r| r.changes.count)
                                .sum::<usize>()
                        },
                        |r| r.changes.count,
                    );
                    let (ahead, behind) =
                        repo.map_or((0, 0), |r| (r.tracking.ahead, r.tracking.behind));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(7.);
                        ui.spacing_mut().item_spacing.x = 12.;
                        if let Some(d) = doc {
                            ui.label(label(d));
                            ui.label(label(format!(
                                "Ln {}, Col {}",
                                line.0.max(1),
                                line.1.max(1)
                            )));
                        }
                        if has_git {
                            if ui
                                .add(
                                    egui::Label::new(label(if changed == 0 {
                                        "Clean".into()
                                    } else {
                                        format!("{changed} changed")
                                    }))
                                    .sense(Sense::click()),
                                )
                                .clicked()
                            {
                                self.show_tab(ctx, Tab::Changes);
                            }
                            if changed > 0 {
                                let (r, _) = ui.allocate_exact_size(vec2(4., 4.), Sense::hover());
                                ui.painter().circle_filled(r.center(), 2.6, WARN);
                            }
                            if behind > 0 {
                                ui.label(label(format!("↓{behind}")))
                                    .on_hover_text("Commits behind the upstream branch");
                            }
                            if ahead > 0 {
                                ui.label(label(format!("↑{ahead}")))
                                    .on_hover_text("Commits ahead of the upstream branch");
                            }
                        }
                    });
                });
            });
    }
    pub(super) fn tools(&mut self, ctx: &Context, sidebar: bool, editor: bool) {
        for left in [true, false] {
            let strip = if left {
                egui::SidePanel::left("tools")
            } else {
                egui::SidePanel::right("chat tools")
            };
            strip
                .resizable(false)
                .exact_width(40.)
                .frame(Frame::new().fill(CANVAS).inner_margin(5))
                .show_separator_line(false)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    if left {
                        self.tool(ui, ctx, Icon::Folder, Tab::Files, "Files", sidebar);
                        if Icon::Search
                            .button(ui, 30., self.dialog == Dialog::Palette, "Search everywhere")
                            .clicked()
                        {
                            self.open_palette();
                        }
                        self.tool(ui, ctx, Icon::Branch, Tab::Changes, "Git changes", sidebar);
                        self.tool(ui, ctx, Icon::Sessions, Tab::Sessions, "Sessions", sidebar);
                    } else {
                        if Icon::Chat
                            .button(ui, 30., !self.hide_chat || !editor, "Chat")
                            .clicked()
                        {
                            if editor {
                                self.hide_chat = !self.hide_chat;
                            } else {
                                self.hide_chat = false;
                                self.focus_prompt = true;
                            }
                        }
                        self.tool(
                            ui,
                            ctx,
                            Icon::Agents,
                            Tab::Agents,
                            "Agents and subsessions",
                            sidebar,
                        );
                        self.tool(
                            ui,
                            ctx,
                            Icon::Media,
                            Tab::Media,
                            "Input and output files",
                            sidebar,
                        );
                    }
                    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                        if left {
                            if Icon::Clock
                                .button(ui, 30., self.dialog == Dialog::Schedule, "Automations")
                                .clicked()
                            {
                                self.dialog = Dialog::Schedule;
                            }
                            if Icon::Chart
                                .button(
                                    ui,
                                    30.,
                                    self.dialog == Dialog::Stats,
                                    &format!("Usage · {}", shortcut("U")),
                                )
                                .clicked()
                            {
                                self.dialog = Dialog::Stats;
                            }
                        } else {
                            if Icon::Settings
                                .button(ui, 30., self.dialog == Dialog::Setup, "Providers")
                                .clicked()
                            {
                                self.dialog = Dialog::Setup;
                            }
                            let news = Icon::Globe.button(
                                ui,
                                30.,
                                self.dialog == Dialog::Updates,
                                "Provider updates",
                            );
                            if self.desk.news.items.iter().any(|i| i.unread)
                                || !self.desk.news.changes.is_empty()
                            {
                                ui.painter().circle_filled(
                                    news.rect.right_top() + vec2(-5., 5.),
                                    3.,
                                    ACCENT,
                                );
                            }
                            if news.clicked() {
                                self.dialog = Dialog::Updates;
                            }
                        }
                    });
                });
        }
    }
    fn tool(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        icon: Icon,
        tab: Tab,
        caption: &str,
        sidebar: bool,
    ) {
        let visible = sidebar && self.tab == tab;
        if icon.button(ui, 30., visible, caption).clicked() {
            if visible {
                self.sidebar = false;
            } else {
                self.show_tab(ctx, tab);
            }
        }
    }
}
