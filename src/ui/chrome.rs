//! Window frame, branch indicator and tool strips.
use super::*;
use egui::{Align, FontId, Layout, Rect, Response, Sense, vec2};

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

pub(super) fn line(p: &egui::Painter, rect: Rect, text: &str, font: FontId, color: Color32) {
    if rect.width() < 5. {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let text = p.layout_job(job);
    p.galley(
        rect.left_center() - vec2(0., text.size().y * 0.5),
        text,
        color,
    );
}

pub(super) fn control(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    ink: Color32,
    arrow: bool,
    font: FontId,
) -> Response {
    tinted(
        ui,
        icon.map(|i| (i, colors().muted)),
        label,
        ink,
        arrow,
        font,
    )
}

/// A control whose icon keeps its own colour, such as a provider mark.
pub(super) fn tinted(
    ui: &mut Ui,
    icon: Option<(Icon, Color32)>,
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
        ui.painter().rect_filled(r, 5., colors().hover);
    }
    if let Some((icon, tint)) = icon {
        icon.draw(ui.painter(), r.left_center() + vec2(12., 0.), 15., tint);
    }
    if arrow {
        Icon::Down.draw(
            ui.painter(),
            r.right_center() - vec2(10., 0.),
            11.,
            colors().muted,
        );
    }
    let pos = r.left_center() + vec2(5. + offset, -0.5 * galley.size().y);
    ui.painter().galley(pos, galley, ink);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The close mark in a tab's right corner. It turns red under the pointer, so
/// closing a tab never looks like selecting it.
pub(super) fn close_mark(p: &egui::Painter, x: &Response, ink: Color32) {
    let hot = x.hovered() || x.has_focus();
    if hot {
        p.rect_filled(x.rect, 5., colors().red.gamma_multiply(0.2));
    }
    let ink = if hot { colors().red } else { ink };
    Icon::Close.draw(p, x.rect.center(), 13., ink);
}

/// Where a tab's close mark sits: tucked into the right corner of `tab`.
pub(super) fn close_rect(tab: Rect) -> Rect {
    Rect::from_center_size(tab.right_center() - vec2(13., 0.), vec2(20., 20.))
}

/// A rounded tab, as in the session strip. `close` gives the close mark's
/// label; the second response is that mark, so the caller decides what
/// closing means.
pub(super) fn tab(
    ui: &mut Ui,
    id: egui::Id,
    icon: Option<Icon>,
    name: &str,
    selected: bool,
    max: f32,
    close: Option<&str>,
) -> (Response, Option<Response>) {
    let color = if selected {
        colors().fg
    } else {
        colors().muted
    };
    let text = ui
        .painter()
        .layout_no_wrap(name.into(), FontId::proportional(13.), color);
    let lead = if icon.is_some() { 31. } else { 13. };
    let trail = if close.is_some() { 30. } else { 12. };
    let (area, _) = ui.allocate_exact_size(
        vec2((lead + trail + text.size().x).min(max.max(50.)), 32.),
        Sense::hover(),
    );
    let r = area.shrink2(vec2(1., 3.));
    // The tab and its close mark are separate targets that never overlap.
    let mut target = r;
    let x = close.map(|hint| {
        let x = close_rect(r);
        target.max.x = x.left();
        art::named(ui.interact(x, id.with("close"), Sense::click()), hint)
    });
    let response = ui.interact(target, id, Sense::click());
    if ui.is_rect_visible(r) {
        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let hot = response.hovered() || response.has_focus();
        if selected {
            p.rect_filled(r, 9., colors().select);
        } else if hot || x.as_ref().is_some_and(Response::hovered) {
            p.rect_filled(r, 9., colors().select.gamma_multiply(0.6));
        }
        if let Some(icon) = icon {
            let ink = if selected { colors().blue } else { color };
            icon.draw(&p, r.left_center() + vec2(16., 0.), 15., ink);
        }
        let mut line = r;
        line.min.x += lead - 1.;
        line.max.x -= trail - 4.;
        let origin = line.left_center() - vec2(0., 0.5 * text.size().y);
        p.with_clip_rect(line.intersect(p.clip_rect()))
            .galley(origin, text, color);
        if let Some(x) = &x {
            close_mark(&p, x, color);
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            response.enabled(),
            selected,
            name,
        )
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    (response, x)
}

pub(super) fn strip(ui: &mut Ui, draw: impl FnOnce(&mut Ui)) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(
        r.x_range(),
        r.top() + 31.5,
        Stroke::new(1_f32, colors().edge),
    );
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
        self.sidebar = true;
        self.tab = tab;
        #[cfg(any(windows, target_os = "macos"))]
        if !self.dock.fits(595.) {
            self.dock.toggle();
        } else if !self.dock.fits(890.) && !self.hide_chat {
            self.hide_editor = true;
        }
        if ctx.content_rect().width() < 1060. && !self.hide_chat {
            self.hide_editor = true;
        }
    }
    pub(super) fn keeper(&self) -> (Flick, &'static str) {
        if self
            .all_jobs()
            .any(|j| j.sides.iter().any(|s| !s.requests.is_empty()))
        {
            (Flick::Waiting, "Waiting for you")
        } else if !self.jobs.is_empty() {
            (Flick::Working, "Working")
        } else if !self.background_jobs.is_empty() {
            (Flick::Working, "Background work")
        } else if self.desk.session().history.last().is_some_and(|e| e.failed) {
            (Flick::Failed, "Stopped with an error")
        } else {
            (Flick::Tail, "Ready")
        }
    }
    pub(super) fn current_branch(&self) -> Option<&str> {
        let ex = &self.explorer[&self.desk.active];
        let ws = &ex.workspace;
        let repo = ws
            .tabs()
            .get(ex.repo)
            .and_then(|d| ws.repo_for(d))
            .or_else(|| ws.repos.first())?;
        (!repo.branch.is_empty()).then_some(repo.branch.as_str())
    }
    pub(super) fn status(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(22.)
            .frame(Frame::new())
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 20.;
                ui.horizontal_centered(|ui| {
                    ui.add_space(4.);
                    let (flick, caption) = self.keeper();
                    if flick != Flick::Tail {
                        let (r, response) = ui.allocate_exact_size(vec2(18., 18.), Sense::click());
                        flick.draw(ui.painter(), r.center(), 16.);
                        if art::named(response, "Working agents and subsessions").clicked() {
                            self.show_tab(ctx, Tab::Agents);
                        }
                        ui.label(label(caption));
                        ui.add(
                            egui::Separator::default()
                                .vertical()
                                .spacing(10.)
                                .shrink(4.),
                        );
                    }
                    hints::status(ui);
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
                                ui.painter().circle_filled(r.center(), 2.6, colors().warn);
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
                .frame(Frame::new().inner_margin(5))
                .show_separator_line(false)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.;
                    if left {
                        self.tool(ui, ctx, Icon::Folder, Tab::Files, "Files", sidebar);
                        if Icon::Search
                            .button(
                                ui,
                                30.,
                                self.dialog == Dialog::Palette,
                                &format!("Search everywhere · {}", shortcut("K")),
                            )
                            .hint("K")
                            .clicked()
                        {
                            self.open_palette();
                        }
                        self.tool(ui, ctx, Icon::Branch, Tab::Changes, "Git changes", sidebar);
                        self.tool(ui, ctx, Icon::Sessions, Tab::Sessions, "Sessions", sidebar);
                        self.tool(ui, ctx, Icon::Tail, Tab::Agents, "Agents", sidebar);
                    } else {
                        let chat = Icon::Chat.button(
                            ui,
                            30.,
                            !self.hide_chat || !editor,
                            if !editor {
                                "Focus chat"
                            } else if self.hide_chat {
                                "Show chat"
                            } else {
                                "Hide chat"
                            },
                        );
                        #[cfg(any(windows, target_os = "macos"))]
                        let chat = if !self.dock.browser_selected() {
                            chat.hint("L")
                        } else {
                            chat
                        };
                        #[cfg(not(any(windows, target_os = "macos")))]
                        let chat = chat.hint("L");
                        if chat.clicked() {
                            if editor {
                                self.hide_chat = !self.hide_chat;
                            } else {
                                self.hide_chat = false;
                                self.focus_prompt = true;
                            }
                        }
                        #[cfg(any(windows, target_os = "macos"))]
                        if Icon::Split
                            .button(
                                ui,
                                30.,
                                self.dock.open,
                                &format!("Toggle side panel · {}", shortcut("Shift+B")),
                            )
                            .panel_hint("Shift+B", true)
                            .clicked()
                        {
                            self.dock.toggle();
                        }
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
                                .hint("U")
                                .clicked()
                            {
                                self.dialog = Dialog::Stats;
                            }
                        } else {
                            if Icon::Settings
                                .button(
                                    ui,
                                    30.,
                                    matches!(
                                        self.dialog,
                                        Dialog::Appearance
                                            | Dialog::Setup
                                            | Dialog::Learning
                                            | Dialog::About
                                    ),
                                    "Settings",
                                )
                                .clicked()
                            {
                                self.dialog = Dialog::Appearance;
                            }
                            if let Some(v) = self.desk.news.app.available()
                                && Icon::Package
                                    .button(
                                        ui,
                                        30.,
                                        true,
                                        &format!("initd {v} is available · View update"),
                                    )
                                    .clicked()
                            {
                                self.dialog = Dialog::About;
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
                                    colors().accent,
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
        let button = icon.button(ui, 30., visible, caption);
        let button = match tab {
            Tab::Files => button.hint("1"),
            Tab::Changes => button.hint("2"),
            Tab::Sessions => button.hint("3"),
            _ => button,
        };
        if button.clicked() {
            if visible {
                self.sidebar = false;
            } else {
                self.show_tab(ctx, tab);
            }
        }
    }
}
