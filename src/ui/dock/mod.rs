//! Shared desktop side panel. Tabs keep their native resources when hidden.
//! A browser grant belongs to the tabs of one main conversation. It outlives a
//! hidden tab. An agent can read a page there, but only acts where the user sees it.
mod annotation;
mod ask;
mod browser;
#[cfg(target_os = "macos")]
mod clear;
mod commands;
mod launcher;
pub(super) mod preview;
mod share;
use super::*;
use crate::browser_tools::Bridge;
use crate::shared::{self, access::Rights};
#[cfg(all(target_os = "macos", debug_assertions))]
pub(super) use browser::check::{nobody, run as check_tab};
use browser::{Browser, Scene};
pub(super) use commands::Saved;
use egui::{Align, FontId, Layout, Rect, Sense, vec2};
use share::{Around, Share};
use std::collections::BTreeSet;

// Validate the full target, including any query or fragment. The transcript
// opens it only on an explicit click, never to fetch a preview.
pub(super) fn reply_url(token: &str) -> Option<url::Url> {
    if token.len() > 4096 || token.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(token).ok()?;
    webview::allowed(&url).then_some(url)
}

#[derive(Default)]
pub(super) struct Dock {
    owner: Option<usize>,
    pub(super) open: bool,
    pub(super) native_parent: isize,
    main_width: f32,
    panes: Vec<Pane>,
    selected: usize,
    split: f32,
    grant: Option<Grant>,
    pending: Option<(Launch, String)>,
}
struct Grant {
    session: String,
    bridge: Bridge,
    share: Share,
}
#[derive(Default)]
struct Pane {
    tabs: Vec<Tool>,
    active: usize,
}
struct Tool {
    id: u64,
    kind: Kind,
}
enum Kind {
    Launcher(launcher::Launcher),
    Browser(Box<Browser>),
    Terminal(Box<terminal::Terminal>),
    Notes(String),
}
#[derive(Clone, Copy)]
pub(super) enum Launch {
    New,
    Browser,
    Terminal,
    Notes,
}
enum Action {
    Activate(usize),
    /// Close the pane's active tab, as Ctrl+W does.
    Close,
    /// Close a tab from its own close mark, active or not.
    CloseTab(usize),
    Add,
    Split,
    Replace(Launch, String),
    Run(Saved),
    Hide,
}
impl Tool {
    // A new tab has no icon: a plus on a tab read as a button that adds one.
    fn title(&self) -> (Option<Icon>, &str) {
        match &self.kind {
            Kind::Launcher(_) => (None, "New tab"),
            Kind::Browser(b) => (Some(Icon::Globe), b.title()),
            Kind::Terminal(t) => (Some(Icon::Terminal), t.title()),
            Kind::Notes(_) => (Some(Icon::Notes), "Notes"),
        }
    }
    /// The page in it has asked the user something.
    fn waits(&self) -> bool {
        matches!(&self.kind, Kind::Browser(b) if b.waits())
    }
    /// The agent that uses it.
    fn used_by(&self) -> Option<Provider> {
        match &self.kind {
            Kind::Browser(b) => b.held_by(),
            _ => None,
        }
    }
    fn browser(&mut self) -> Option<&mut Browser> {
        match &mut self.kind {
            Kind::Browser(b) => Some(b),
            _ => None,
        }
    }
}
impl Dock {
    pub(super) fn has_shell(&self) -> bool {
        self.panes
            .iter()
            .flat_map(|p| &p.tabs)
            .any(|t| matches!(t.kind, Kind::Terminal(_)))
    }
    pub(super) fn for_session(index: usize) -> Self {
        Self {
            owner: Some(index),
            ..Self::default()
        }
    }
    // Keep the command strip in sync with what actually fit on the previous
    // frame. Clicking a collapsed tool must still bring that tool into view.
    pub(super) fn fits(&self, minimum: f32) -> bool {
        !self.open || self.main_width == 0. || self.main_width >= minimum
    }

    pub(super) fn layout(&self, sidebar: bool, editor: bool, hide_chat: bool) -> (bool, bool) {
        let editor = editor && (hide_chat || self.fits(655.));
        let sidebar = sidebar && self.fits(if editor && !hide_chat { 890. } else { 595. });
        (sidebar, editor)
    }

    #[cfg(test)]
    fn terminal(&self) -> &terminal::Terminal {
        let Kind::Terminal(tab) = &self.panes[0].tabs.last().unwrap().kind else {
            panic!("no terminal");
        };
        tab
    }
    #[cfg(test)]
    pub(super) fn print(&self, text: &str) {
        terminal::print(self.terminal(), text);
    }
    #[cfg(test)]
    pub(super) fn resize(&self, rows: u16, cols: u16) {
        terminal::resize(self.terminal(), rows, cols);
    }
    #[cfg(test)]
    pub(super) fn failed_terminal(&mut self) -> std::sync::mpsc::Receiver<Vec<u8>> {
        let (tab, typed) = terminal::fixture(true);
        self.open = true;
        self.add(0, None, Kind::Terminal(Box::new(tab)));
        typed
    }
    pub(super) fn toggle(&mut self) {
        self.open = !self.open;
    }
    pub(super) fn launch(&mut self, what: Launch) {
        self.open = true;
        self.pending = Some((what, String::new()));
    }
    pub(super) fn preview_html(&mut self, text: &str) -> std::io::Result<()> {
        let browser = Browser::preview(text)?;
        self.open = true;
        self.add(self.selected, None, Kind::Browser(Box::new(browser)));
        Ok(())
    }
    pub(super) fn open_url(&mut self, address: String) {
        self.open = true;
        self.pending = Some((Launch::Browser, address));
    }
    /// A note may have its first edit in the same frame as the shortcut.
    /// Return its ID so the close is handled after its editor has run.
    pub(super) fn shortcuts(&mut self, ctx: &Context, dialog: &mut Dialog) -> Option<u64> {
        use egui::Modifiers as M;
        if ctx.input_mut(|i| i.consume_key(M::COMMAND | M::SHIFT, Key::B)) {
            self.toggle();
        } else if ctx.input_mut(|i| i.consume_key(M::COMMAND, Key::T)) {
            self.launch(Launch::New);
        } else if ctx.input_mut(|i| {
            i.consume_key(M::COMMAND, Key::Backtick)
                || (cfg!(target_os = "macos") && i.consume_key(M::CTRL, Key::Backtick))
        }) {
            self.launch(Launch::Terminal);
        } else if self.open && (cfg!(target_os = "macos") || !terminal::focused(ctx)) {
            if ctx.input_mut(|i| i.consume_key(M::COMMAND, Key::W)) {
                let active = self.panes.get(self.selected).map_or(0, |p| p.active);
                if let Some(tool) = self
                    .panes
                    .get(self.selected)
                    .and_then(|p| p.tabs.get(active))
                    && matches!(tool.kind, Kind::Notes(_))
                {
                    return Some(tool.id);
                }
                self.request_close(self.selected, active, dialog);
            } else if let Some(b) = self
                .panes
                .get_mut(self.selected)
                .and_then(|p| p.tabs.get_mut(p.active))
                .and_then(Tool::browser)
                && ctx.input_mut(|i| i.consume_key(M::COMMAND, Key::L))
            {
                b.focus_address();
            }
        }
        None
    }
    fn active_kind(&self) -> Option<&Kind> {
        let p = self.panes.get(self.selected)?;
        Some(&p.tabs.get(p.active)?.kind)
    }
    pub(super) fn browser_selected(&self) -> bool {
        self.open && matches!(self.active_kind(), Some(Kind::Browser(_)))
    }
    pub(super) fn tool_shortcuts(&mut self, ctx: &Context) {
        for (key, _, _, what) in launcher::TOOLS {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                self.launch(what);
                break;
            }
        }
    }
    pub(super) fn writing(&self, ctx: &Context) -> bool {
        self.open
            && self.panes.iter().any(|p| {
                p.tabs.get(p.active).is_some_and(|t| {
                    !matches!(t.kind, Kind::Launcher(_))
                        && ctx.memory(|m| {
                            m.has_focus(edit_id(t.id)) || m.has_focus(edit_id(t.id).with("comment"))
                        })
                        || matches!(&t.kind, Kind::Browser(b) if b.answering(ctx))
                })
            })
    }
    fn add(&mut self, pane: usize, pos: Option<usize>, kind: Kind) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut tool = Tool { id, kind };
        if let Some(browser) = tool.browser() {
            browser.id = id;
        }
        if self.panes.len() == pane {
            self.panes.push(Pane::default());
        }
        let p = &mut self.panes[pane];
        if let Some(i) = pos {
            p.tabs[i] = tool;
            p.active = i;
        } else {
            p.active = p.tabs.len();
            p.tabs.push(tool);
        }
        self.selected = pane;
    }
    fn request_close(&mut self, pane: usize, tab: usize, dialog: &mut Dialog) {
        let page = self.panes.get_mut(pane).and_then(|p| {
            let page = p.tabs.get_mut(tab)?.browser()?;
            // The question is in the tab, so the user has to see it.
            (!page.may_close()).then(|| p.active = tab)
        });
        if page.is_some() {
            self.selected = pane;
            return;
        }
        if let Some(tool) = self.panes.get(pane).and_then(|p| p.tabs.get(tab))
            && let Kind::Notes(text) = &tool.kind
            && !text.is_empty()
        {
            *dialog = Dialog::DiscardNote(tool.id);
            return;
        }
        self.close(pane, tab);
    }

    pub(super) fn notes(&self) -> impl Iterator<Item = (u64, &str)> {
        self.panes
            .iter()
            .flat_map(|pane| &pane.tabs)
            .filter_map(|tool| match &tool.kind {
                Kind::Notes(text) => Some((tool.id, text.as_str())),
                _ => None,
            })
    }

    pub(super) fn note(&self, id: u64) -> Option<&str> {
        self.notes()
            .find_map(|(tab, text)| (tab == id).then_some(text))
    }

    /// Return the field to focus after the dialog has left the screen.
    pub(super) fn show_note(&mut self, id: u64) -> Option<egui::Id> {
        let (pane, tab) = self.note_tab(id)?;
        self.open = true;
        self.selected = pane;
        self.panes[pane].active = tab;
        Some(edit_id(id))
    }

    // A close mark can target an inactive tab in either pane.
    fn note_tab(&self, id: u64) -> Option<(usize, usize)> {
        self.panes.iter().enumerate().find_map(|(pane, p)| {
            p.tabs
                .iter()
                .position(|t| t.id == id && matches!(t.kind, Kind::Notes(_)))
                .map(|tab| (pane, tab))
        })
    }

    pub(super) fn close_note(&mut self, id: u64, dialog: &mut Dialog) {
        if let Some((pane, tab)) = self.note_tab(id) {
            self.request_close(pane, tab, dialog);
        }
    }

    pub(super) fn discard_note(&mut self, id: u64) {
        if let Some((pane, tab)) = self.note_tab(id) {
            self.close(pane, tab);
        }
    }

    fn close(&mut self, pane: usize, tab: usize) {
        let Some(p) = self.panes.get_mut(pane) else {
            return;
        };
        if tab >= p.tabs.len() {
            return;
        }
        p.tabs.remove(tab);
        // Closing a tab to the left keeps the same tab active.
        if tab < p.active {
            p.active -= 1;
        }
        p.active = p.active.min(p.tabs.len().saturating_sub(1));
        if p.tabs.is_empty() {
            self.panes.remove(pane);
            self.selected = 0;
            self.open = !self.panes.is_empty();
        }
    }
    fn create(
        &mut self,
        app: &mut App,
        ctx: &Context,
        pane: usize,
        what: Launch,
        value: String,
        replace: bool,
    ) {
        let kind = match what {
            Launch::New => Kind::Launcher(launcher::Launcher::new()),
            Launch::Browser => Kind::Browser(Box::new(Browser::new(value))),
            Launch::Terminal if !app.stays() => return,
            Launch::Terminal => {
                let cwd = app
                    .desk
                    .session()
                    .folders
                    .first()
                    .cloned()
                    .or_else(std::env::home_dir)
                    .unwrap_or_else(|| PathBuf::from("."));
                Kind::Terminal(Box::new(terminal::Terminal::new(&cwd)))
            }
            Launch::Notes => Kind::Notes(String::new()),
        };
        let pos = replace.then(|| self.panes[pane].active);
        self.add(pane, pos, kind);
        app.focus_prompt = false;
        ctx.request_repaint();
    }
    fn act(&mut self, app: &mut App, ctx: &Context, n: usize, action: Action) {
        match action {
            Action::Activate(i) => {
                self.panes[n].active = i;
                self.selected = n;
            }
            Action::Close => {
                let active = self.panes.get(n).map_or(0, |p| p.active);
                self.request_close(n, active, &mut app.dialog);
            }
            Action::CloseTab(i) => self.request_close(n, i, &mut app.dialog),
            Action::Add => self.create(app, ctx, n, Launch::New, String::new(), false),
            Action::Replace(what, v) => self.create(app, ctx, n, what, v, true),
            Action::Run(_) if !app.stays() => {}
            Action::Run(saved) => {
                self.selected = n;
                self.run(ctx, saved);
                app.focus_prompt = false;
            }
            Action::Hide => self.toggle(),
            Action::Split if self.panes.len() == 1 => {
                self.split = 0.5;
                self.create(app, ctx, 1, Launch::New, String::new(), false);
            }
            Action::Split => {
                let bottom = self.panes.remove(1);
                if n == 1 {
                    self.panes[0].active = self.panes[0].tabs.len() + bottom.active;
                }
                self.panes[0].tabs.extend(bottom.tabs);
                self.selected = 0;
            }
        }
        ctx.request_repaint();
    }
    fn draw(&mut self, app: &mut App, ctx: &Context, ui: &mut Ui) {
        // Child UIs do not allocate space in their parent. Retain the width
        // negotiated by SidePanel, including the user's drag.
        ui.set_min_size(ui.available_size());
        let whole = ui.available_rect_before_wrap();
        let split = self.panes.len() == 2;
        let mut areas = [whole; 2];
        if split {
            let min = (166. / whole.height().max(1.)).min(0.48);
            let mut y = whole.top() + whole.height() * self.split.clamp(min, 1. - min);
            let bar =
                Rect::from_center_size(egui::pos2(whole.center().x, y), vec2(whole.width(), 8.));
            let drag = ui
                .interact(bar, ui.id().with("divider"), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeVertical);
            if drag.dragged()
                && let Some(p) = drag.interact_pointer_pos()
            {
                self.split = ((p.y - whole.top()) / whole.height()).clamp(min, 1. - min);
                y = whole.top() + whole.height() * self.split;
            }
            let ink = if drag.hovered() || drag.dragged() {
                colors().accent
            } else {
                colors().border
            };
            ui.painter()
                .hline(whole.x_range(), y, Stroke::new(1_f32, ink));
            ui.painter().rect_filled(
                Rect::from_center_size(egui::pos2(whole.center().x, y), vec2(34., 3.)),
                2.,
                ink,
            );
            areas[0].max.y = y - 4.;
            areas[1].min.y = y + 4.;
        }
        let mut op = None;
        for (n, p) in self.panes.iter_mut().enumerate() {
            let area = areas[n];
            if ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer.interact_pos().is_some_and(|p| area.contains(p))
            }) {
                self.selected = n;
            }
            let mut part = ui.new_child(egui::UiBuilder::new().id_salt(n).max_rect(area));
            part.set_clip_rect(area.intersect(ui.clip_rect()));
            part.spacing_mut().item_spacing.y = 0.;
            if let Some(a) = p.header(&mut part, split, n, n == self.selected) {
                op = Some((n, a));
            }
            let tool = &mut p.tabs[p.active];
            let id = tool.id;
            let bounds = part.available_rect_before_wrap();
            let mut body = part.new_child(egui::UiBuilder::new().id_salt(id).max_rect(bounds));
            body.set_clip_rect(bounds.intersect(part.clip_rect()));
            body.spacing_mut().item_spacing = vec2(5., 5.);
            if app.covered() {
                body.disable();
            }
            let ui = &mut body;
            // A page has a history of its own.
            if tool.browser().is_some() {
                app.side_button.take_if(|(_, pos)| area.contains(*pos));
            }
            let action = match &mut tool.kind {
                Kind::Launcher(l) => l.show(ui, id, app, n == self.selected),
                Kind::Browser(b) => b.show(
                    ui,
                    id,
                    self.native_parent,
                    app,
                    &mut self.grant,
                    n == self.selected,
                ),
                Kind::Terminal(t) => {
                    use {terminal::Request, transcript::Target};
                    match t.show(ui, &app.desk.session().folders) {
                        Some(Request::Draft(text)) => app.add_to_draft(ui.ctx(), &text),
                        Some(Request::Open(Target::Line(loc))) => {
                            app.open_at(ui.ctx(), loc.path.clone(), Some(loc));
                        }
                        Some(Request::Open(Target::Web(url))) => {
                            self.pending = Some((Launch::Browser, url));
                            ui.ctx().request_repaint();
                        }
                        Some(Request::Open(Target::File(_))) | None => {}
                    }
                    None
                }
                Kind::Notes(text) => {
                    launcher::notes(ui, id, text, app);
                    None
                }
            };
            if let Some(a) = action {
                op = Some((n, a));
            }
        }
        if let Some((n, action)) = op {
            self.act(app, ctx, n, action);
        }
    }
    // A native child sits above the GPU surface. Never let a hidden tab or a
    // modal occlude egui. Without a session the whole panel is out of sight.
    pub(super) fn finish(&mut self, ctx: &Context, session: Option<&str>, modal: bool) {
        let mut valid = false;
        let ours = |g: &Grant| session.is_none_or(|session| g.session == session);
        let granted = self.grant.as_ref().is_some_and(ours);
        for p in &mut self.panes {
            for (i, t) in p.tabs.iter_mut().enumerate() {
                let shown = session.is_some() && self.open && i == p.active;
                if let Some(b) = t.browser() {
                    valid |= granted;
                    b.finish(ctx, shown, shown && !modal, granted);
                }
            }
        }
        if !valid {
            self.end_grant();
        }
        // The page had nothing unsaved, or the user leaves it.
        while let Some((pane, tab)) = self.panes.iter_mut().enumerate().find_map(|(n, p)| {
            let mut tabs = p.tabs.iter_mut().filter_map(|t| Some((t.id, t.browser()?)));
            let (id, _) = tabs.find(|(_, page)| page.closes)?;
            Some((n, p.tabs.iter().position(|t| t.id == id)?))
        }) {
            self.close(pane, tab);
            ctx.request_repaint();
        }
    }
    /// The shared tabs are gone, and the user's answers with it.
    fn end_grant(&mut self) {
        if let Some(grant) = self.grant.take() {
            shared::access::end_session(&grant.session);
        }
    }
}
impl Pane {
    fn header(&self, ui: &mut Ui, split: bool, n: usize, active_pane: bool) -> Option<Action> {
        let mut action = None;
        let available = ui.available_width();
        // On Windows a focused terminal keeps Ctrl+W for its shell.
        let close_key = active_pane && (cfg!(target_os = "macos") || !terminal::focused(ui.ctx()));
        chrome::strip(ui, |ui| {
            let room = available - if n == 0 { 81. } else { 55. };
            let count = self.tabs.len() as f32;
            let width = ((room - 2. * (count - 1.)) / count).clamp(100., 196.);
            egui::ScrollArea::horizontal()
                .id_salt(("tabs", n))
                .auto_shrink([true, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .max_width(room)
                .show(ui, |ui| {
                    // Reserve the entire strip before centering the scrollable
                    // row. The default 24pt row drops tabs below the divider.
                    ui.spacing_mut().interact_size.y = 32.;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.;
                        for (i, t) in self.tabs.iter().enumerate() {
                            let (icon, name) = t.title();
                            let selected = i == self.active;
                            let hint = if selected {
                                format!("Close tab · {}", shortcut("W"))
                            } else {
                                "Close tab".to_owned()
                            };
                            let id = ui.id().with(("side tab", t.id));
                            let (resp, x) = chrome::tab(
                                ui,
                                id,
                                icon,
                                name,
                                selected,
                                width,
                                Some(hint.as_str()),
                            );
                            // An answer of the user comes first.
                            let waits = !selected && t.waits();
                            let user = t.used_by();
                            let mark = if waits {
                                Some(colors().warn)
                            } else {
                                user.map(|p| Icon::route(Route::Single(p)).1)
                            };
                            if let Some(ink) = mark {
                                let at = resp.rect.left_center() + vec2(22., -6.);
                                let edge = Stroke::new(1.5_f32, colors().surface);
                                ui.painter().circle(at, 3.5, ink, edge);
                            }
                            let resp = match user {
                                _ if waits => resp.tip(format!("{name} · Waiting for your answer")),
                                Some(p) => {
                                    resp.tip(format!("{name} · {} is using this tab", p.name()))
                                }
                                None => resp.tip(name),
                            };
                            if resp.clicked() {
                                action = Some(Action::Activate(i));
                            }
                            let bounds = x.as_ref().map_or(resp.rect, |x| resp.rect.union(x.rect));
                            if let Some(x) = x {
                                let x = x.panel_hint("W", selected && close_key);
                                if x.clicked() || resp.middle_clicked() {
                                    action = Some(Action::CloseTab(i));
                                }
                            }
                            if selected {
                                let key = ui.id().with("last-active");
                                let view = (t.id, room, width);
                                if ui.data(|d| d.get_temp(key)) != Some(view) {
                                    ui.scroll_to_rect(bounds, None);
                                    ui.data_mut(|d| d.insert_temp(key, view));
                                }
                            }
                        }
                    });
                });
            if Icon::Add
                .button(ui, 25., false, &format!("New tab · {}", shortcut("T")))
                .panel_hint("T", active_pane)
                .clicked()
            {
                action = Some(Action::Add);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if n == 0
                    && Icon::Split
                        .button(
                            ui,
                            25.,
                            false,
                            &format!("Hide side panel · {}", shortcut("Shift+B")),
                        )
                        .clicked()
                {
                    action = Some(Action::Hide);
                }
                if Icon::SplitDown
                    .button(
                        ui,
                        25.,
                        split,
                        if split { "Merge panes" } else { "Split below" },
                    )
                    .clicked()
                {
                    action = Some(Action::Split);
                }
            });
        });
        action
    }
}
fn edit_id(id: u64) -> egui::Id {
    egui::Id::new(("side-input", id))
}
impl App {
    /// Runs before the frame is drawn, so that a new question shows in it.
    pub(super) fn serve_agents(&mut self, ctx: &Context) {
        let front = self.desk.session().id.clone();
        let wait = self.hides_pages(ctx);
        let Self {
            dock,
            explorer,
            desk,
            store,
            jobs,
            background_jobs,
            ..
        } = self;
        let mut busy = [const { BTreeSet::new() }; 2];
        for (i, job) in jobs.iter().filter(|(_, job)| !job.stopping()) {
            busy[job.route.provider() as usize].insert(*i);
        }
        for ((i, p), _) in background_jobs.iter().filter(|(_, job)| !job.stopping()) {
            busy[*p as usize].insert(*i);
        }
        let mut ask = |i, p, question| {
            let job = jobs
                .get_mut(&i)
                .filter(|j| j.route.provider() == p)
                .or_else(|| background_jobs.get_mut(&(i, p)))
                .filter(|j| !j.stopping());
            let Some(job) = job else {
                return false;
            };
            job.sides[p as usize].requests.push_back(question);
            true
        };
        let mut around = Around {
            ctx,
            front: dock.grant.as_ref().is_some_and(|g| g.session == front),
            wait,
            desk,
            dir: &store.dir,
            busy: &|i, p| busy[p as usize].contains(&i),
        };
        dock.serve(&around, &mut ask);
        around.front = false;
        for parked in explorer.values_mut().filter_map(|e| e.parked.as_mut()) {
            parked.serve(&around, &mut ask);
        }
        for job in jobs.values_mut().chain(background_jobs.values_mut()) {
            for side in &mut job.sides {
                side.requests.retain(|request| !request.withdrawn());
            }
        }
    }

    /// For a session that closes. Its panel may already be out of sight.
    pub(super) fn end_browser_access(&mut self, ctx: &Context, session: usize) {
        shared::access::end_session(&self.desk.sessions[session].id);
        let parked = self.explorer.get_mut(&session);
        if self.desk.active == session {
            self.dock.grant = None;
        } else if let Some(dock) = parked.and_then(|e| e.parked.as_mut()) {
            dock.grant = None;
            dock.finish(ctx, None, true);
        }
    }

    // Hide native views before parking a session.
    // Terminals keep running in their original project until closed.
    pub(super) fn switch_side_panel(&mut self, ctx: &Context) {
        let Some(old) = self.dock.owner else { return };
        let next = self.desk.active;
        if next == old {
            return;
        }
        let parent = self.dock.native_parent;
        self.dock.finish(ctx, None, true);
        let restored = self
            .explorer
            .entry(next)
            .or_default()
            .parked
            .take()
            .unwrap_or_else(|| Dock::for_session(next));
        self.explorer.entry(old).or_default().parked =
            Some(std::mem::replace(&mut self.dock, restored));
        self.dock.native_parent = parent;
    }

    pub(super) fn side_panel(&mut self, ctx: &Context) {
        if !self.dock.open {
            return;
        }
        let mut dock = std::mem::take(&mut self.dock);
        if dock
            .grant
            .as_ref()
            .is_some_and(|g| g.session != self.desk.session().id)
        {
            dock.grant = None;
        }
        if let Some((what, value)) = dock.pending.take().or_else(|| {
            dock.panes
                .is_empty()
                .then_some((Launch::New, String::new()))
        }) {
            let replace = !matches!(what, Launch::New)
                && matches!(dock.active_kind(), Some(Kind::Launcher(_)));
            dock.create(self, ctx, dock.selected, what, value, replace);
        }
        let room = ctx.available_rect().width();
        let max = (room - 340.).max(330.);
        egui::SidePanel::right("workbench")
            .resizable(true)
            .width_range(330.0..=max)
            .default_width((room * 0.49).clamp(330., max))
            .frame(side_frame(
                colors().surface,
                egui::Margin {
                    left: 4,
                    ..Default::default()
                },
            ))
            .show_separator_line(false)
            .show(ctx, |ui| dock.draw(self, ctx, ui));
        dock.main_width = ctx.available_rect().width();
        self.dock = dock;
        self.switch_side_panel(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_tabs_align_with_actions_and_clear_the_separator() {
        let ctx = Context::default();
        configure(&ctx);
        for count in [1, 3] {
            let pane = Pane {
                tabs: (0..count)
                    .map(|id| Tool {
                        id,
                        kind: Kind::Notes(String::new()),
                    })
                    .collect(),
                active: 0,
            };
            for width in [330., 720.] {
                let mut top = 0.;
                let out = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = 0.;
                        top = ui.cursor().top();
                        pane.header(ui, false, 0, true);
                        assert!((ui.cursor().top() - top - 32.).abs() < 1.);
                    });
                });
                let tab = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == "Notes" => {
                            Some(t.pos.y + t.galley.size().y * 0.5)
                        }
                        _ => None,
                    })
                    .expect("active tab label");
                assert!(
                    (tab - top - 16.).abs() < 1.,
                    "Tab centered at {tab} with top {top}"
                );
            }
        }
    }
}
