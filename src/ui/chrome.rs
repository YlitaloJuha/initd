//! Window frame, branch indicator and tool strips.
use super::*;
mod segments;
pub(super) use crate::model::short;
use egui::{
    Align, FontId, Layout, Rect, Response, Sense,
    text::{LayoutJob, TextFormat},
    vec2,
};
pub(super) use segments::{segments, segments_with_hints};

pub(super) fn line(p: &egui::Painter, rect: Rect, text: &str, font: FontId, color: Color32) {
    let job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    fitted(p, rect, job, color);
}

pub(super) fn fitted(p: &egui::Painter, rect: Rect, mut job: LayoutJob, color: Color32) {
    if rect.width() < 5. {
        return;
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let text = p.layout_job(job);
    p.galley(
        rect.left_center() - vec2(0., text.size().y * 0.5),
        text,
        color,
    );
}

pub(super) fn compact_frame(ctx: &Context) -> Frame {
    Frame::popup(ctx.style().as_ref())
        .fill(colors().bar)
        .corner_radius(8)
        .stroke(Stroke::new(1_f32, colors().edge))
        .inner_margin(0)
}

pub(super) fn compact_header(ui: &mut Ui, name: &str) -> bool {
    ui.horizontal(|ui| {
        ui.set_height(44.);
        ui.add_space(16.);
        let (_, slot) = ui.allocate_space(vec2(ui.available_width() - 48., 24.));
        line(
            ui.painter(),
            slot,
            name,
            FontId::new(15., bold()),
            colors().fg,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(10.);
            Icon::Close.button(ui, 28., false, "Close dialog").clicked()
        })
        .inner
    })
    .inner
}

pub(super) const MENU_ROW_HEIGHT: f32 = 28.;

pub(super) fn menu_frame(ctx: &Context) -> Frame {
    compact_frame(ctx).inner_margin(4)
}

pub(super) fn menu_separator(ui: &mut Ui) {
    let (_, slot) = ui.allocate_space(vec2(ui.available_width(), 9.));
    ui.painter().hline(
        slot.shrink2(vec2(8., 0.)).x_range(),
        slot.center().y,
        Stroke::new(1_f32, colors().edge),
    );
}

pub(super) fn menu_row(
    ui: &mut Ui,
    icon: Icon,
    text: &str,
    key: Option<&str>,
    selected: bool,
) -> Response {
    menu_item(ui, Some(icon), caption(text), text, key, selected, false)
}

fn caption(text: &str) -> LayoutJob {
    LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(14.), colors().fg)
}

/// Something found: a quiet start, and the text with the match marked in it.
#[derive(Default)]
pub(super) struct Found {
    pub lead: String,
    pub text: String,
    pub hit: std::ops::Range<usize>,
}
impl From<String> for Found {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Default::default()
        }
    }
}

/// The file that the lines below it are in.
pub(super) fn file_heading(ui: &mut Ui, path: &std::path::Path, name: &str) -> Rect {
    let c = colors();
    let size = vec2(ui.available_width(), MENU_ROW_HEIGHT);
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(r) {
        art::file_icon(ui.painter(), r.left_center() + vec2(16., 0.), path);
        // The name first, as a long path is cut at its end.
        let (folder, name) = name.rsplit_once('/').unwrap_or(("", name));
        let format = |ink| TextFormat::simple(FontId::proportional(13.), ink);
        let mut job = LayoutJob {
            break_on_newline: false,
            ..Default::default()
        };
        job.append(name, 0., format(c.fg));
        job.append(folder, 10., format(c.muted));
        let area = r.with_min_x(r.left() + 32.).with_max_x(r.right() - 8.);
        fitted(ui.painter(), area, job, c.fg);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name));
    r
}

/// A line of a file has its number where others have an icon.
pub(super) fn found_row(
    ui: &mut Ui,
    icon: Option<Icon>,
    found: &Found,
    key: Option<&str>,
    selected: bool,
) -> Response {
    let c = colors();
    let font = if icon.is_some() {
        FontId::proportional(14.)
    } else {
        FontId::monospace(12.5)
    };
    let format = |ink| TextFormat::simple(font.clone(), ink);
    let mut job = LayoutJob {
        break_on_newline: false,
        ..Default::default()
    };
    job.append(&found.lead, 0., format(c.muted));
    let gap = if found.lead.is_empty() { 0. } else { 10. };
    let (hit, text) = (&found.hit, &found.text);
    job.append(&text[..hit.start], gap, format(c.fg));
    let mark = TextFormat {
        background: mix(c.bar, c.accent, 0.3),
        ..format(c.fg)
    };
    job.append(&text[hit.clone()], 0., mark);
    job.append(&text[hit.end..], 0., format(c.fg));
    let name = format!("{} {text}", found.lead);
    menu_item(ui, icon, job, name.trim(), key, selected, false)
}

pub(super) fn menu_choice(ui: &mut Ui, text: &str, selected: bool) -> Response {
    menu_item(ui, None, caption(text), text, None, selected, true)
}

fn menu_item(
    ui: &mut Ui,
    icon: Option<Icon>,
    job: LayoutJob,
    name: &str,
    key: Option<&str>,
    selected: bool,
    choice: bool,
) -> Response {
    let (mut r, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), MENU_ROW_HEIGHT), Sense::click());
    let c = colors();
    if ui.is_rect_visible(r) {
        let p = ui.painter();
        choice_background(ui, r, &resp, selected, Color32::TRANSPARENT);
        if let Some(icon) = icon {
            let ink = if selected || resp.hovered() || resp.has_focus() {
                c.fg
            } else {
                c.muted
            };
            icon.draw(p, r.left_center() + vec2(16., 0.), 16., ink);
            r.min.x += 24.;
        }
        r = r.shrink2(vec2(8., 0.));
        if let Some(key) = key {
            let hint = p.text(
                r.right_center(),
                egui::Align2::RIGHT_CENTER,
                shortcut(key),
                FontId::proportional(12.),
                c.muted,
            );
            r.max.x = hint.left() - 10.;
        } else if choice {
            if selected {
                Icon::Check.draw(p, r.right_center() - vec2(7., 0.), 14., c.fg);
            }
            r.max.x -= 20.;
        }
        fitted(p, r, job, c.fg);
    }
    resp.widget_info(|| {
        if choice {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                resp.enabled(),
                selected,
                name,
            )
        } else {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), name)
        }
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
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
    tinted_reserved(ui, icon, label, ink, arrow, font, label)
}

/// Reserve the longer caption's width so a change of state leaves the hit
/// target and neighboring controls in the same position.
pub(super) fn tinted_reserved(
    ui: &mut Ui,
    icon: Option<(Icon, Color32)>,
    label: &str,
    ink: Color32,
    arrow: bool,
    font: FontId,
    reserved: &str,
) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), ink);
    let offset = if icon.is_some() { 19. } else { 0. };
    let extra = if reserved == label {
        0.
    } else {
        (ui.painter()
            .layout_no_wrap(reserved.to_string(), font, ink)
            .size()
            .x
            - galley.size().x)
            .max(0.)
    };
    let width = 10. + offset + galley.size().x + extra + if arrow { 16. } else { 0. };
    let (r, resp) = ui.allocate_exact_size(vec2(width, 23.), Sense::click());
    choice_background(ui, r, &resp, false, colors().bar);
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
    let pos = r.left_center() + vec2(5. + offset + extra / 2., -0.5 * galley.size().y);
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
        choice_background(ui, r, &response, selected, Color32::TRANSPARENT);
        if let Some(icon) = icon {
            let ink = if selected { colors().accent } else { color };
            icon.draw(&p, r.left_center() + vec2(16., 0.), 15., ink);
        }
        let mut line = r;
        line.min.x += lead - 1.;
        line.max.x -= trail - 4.;
        if line.width() < text.size().x {
            self::line(&p, line, name, FontId::proportional(13.), color);
        } else {
            let origin = line.left_center() - vec2(0., 0.5 * text.size().y);
            p.galley(origin, text, color);
        }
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
        if self.all_jobs().any(Job::waiting_on_user) {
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
    pub(super) fn status(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(22.)
            .frame(Frame::new().inner_margin(egui::Margin::symmetric(16, 0)))
            .show_separator_line(false)
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 20.;
                ui.horizontal_centered(|ui| {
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
                    let ex = &self.explorer[&self.desk.active];
                    let doc = ex
                        .active
                        .and_then(|i| ex.docs.get(i))
                        .filter(|_| !self.hide_editor)
                        .map(|d| super::editor::kind(&d.path));
                    let back = !ex.trail.back.is_empty();
                    hints::status(ui, !self.closed.is_empty(), back);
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
                    let upstream = repo.map_or("", |r| r.tracking.upstream.as_str()).to_owned();
                    let branch = repo
                        .or_else(|| ex.workspace.repos.first())
                        .map(|r| r.branch.clone())
                        .filter(|name| !name.is_empty());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                                    .on_hover_text(format!("Commits behind {upstream}"));
                            }
                            if ahead > 0 {
                                ui.label(label(format!("↑{ahead}")))
                                    .on_hover_text(format!("Commits ahead of {upstream}"));
                            }
                            if let Some(name) = branch.filter(|_| ui.available_width() > 64.) {
                                let overlap = self.concurrent_folders();
                                let ink = if overlap { colors().warn } else { colors().muted };
                                let font = FontId::monospace(11.5);
                                let width = ui.painter().layout_no_wrap(name.clone(), font.clone(), ink).size().x + 20.;
                                let (mut rect, response) = ui.allocate_exact_size(vec2(width.min(ui.available_width()).min(220.), 20.), Sense::click());
                                Icon::Branch.draw(ui.painter(), rect.left_center() + vec2(7.,0.), 13., ink);
                                rect.min.x += 20.;
                                self::line(ui.painter(), rect, &name, font, ink);
                                egui::Popup::context_menu(&response).frame(menu_frame(ctx)).show(|ui| {
                                    ui.set_width(174.);
                                    if menu_row(ui, Icon::Copy, "Copy branch name", None, false).clicked() {
                                        ctx.copy_text(name.clone());
                                        ui.close();
                                    }
                                });
                                response.on_hover_text(if overlap {
                                    format!("{name}\nConcurrent agents can overwrite shared files. Use a worktree to isolate edits.\nRight-click to copy branch name")
                                } else {
                                    format!("{name}\nRight-click to copy branch name")
                                });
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
                            if Icon::Automation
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
                                            | Dialog::Plugins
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
