//! What the open chat has at hand: its folders and branches, connectors, files and changes.
//! It opens from the corner of the message box. The model, permissions and context are left
//! to the message box, which shows them already.
use super::*;
use crate::{
    model::{Connector, Link},
    text::tidy,
    workspace::glance::{self, Glance, Reply as Named},
};
use egui::{
    FontId, Popup, Rect, Response, Sense, UiBuilder,
    text::{LayoutJob, TextFormat},
    vec2,
};

const WIDTH: f32 = 348.;
const ROW: f32 = 26.;
/// Less room than this above the message box is not enough to read anything.
const LEAST: f32 = 132.;
const PAUSE: Duration = Duration::from_secs(5);

/// What the last look was based on. Another one follows when it changes.
type Stamp = (u64, bool, usize, usize);

#[derive(Default)]
pub(super) struct Info {
    /// The chat that this belongs to, with the folders it had.
    chat: (String, Vec<PathBuf>),
    glance: Option<Glance>,
    looking: bool,
    stamp: Stamp,
    next: Option<Instant>,
    /// The sections that are shown in full.
    full: [bool; 4],
    drawn: bool,
    height: f32,
    /// Whether an agent waited for an answer.
    asked: bool,
    /// Open it in the next frame.
    pub(super) show: bool,
    /// Opened with the keyboard, which goes to the first row and later back to this button.
    enter: bool,
    back: Option<egui::Id>,
    /// Whether each provider was signed in when last looked at.
    signed_in: [Option<bool>; 2],
}

impl Info {
    /// Opens it from the command palette, with the keyboard on its first row.
    pub(super) fn reveal(&mut self) {
        (self.show, self.enter, self.back) = (true, true, None);
    }
}

#[cfg(all(test, unix))]
impl Info {
    pub(super) fn idle(&self) -> bool {
        !self.looking && self.glance.is_none()
    }
    pub(super) fn looking(&self) -> bool {
        self.looking
    }
    pub(super) fn ready(&self) -> bool {
        self.glance.is_some()
    }
    /// As if enough time had passed for another look.
    pub(super) fn hurry(&mut self) {
        self.next = None;
    }
}

enum Act {
    Folder(PathBuf),
    Plugins,
    Open(PathBuf),
    Changes { root: PathBuf, commit: bool },
}

struct Place {
    root: PathBuf,
    name: String,
    branch: String,
    worktree: bool,
    source: Option<PathBuf>,
}

struct Changed {
    root: PathBuf,
    name: String,
    files: usize,
    lines: Option<(usize, usize)>,
}

/// Everything to draw, so that drawing borrows nothing from the app.
struct View<'a> {
    places: Vec<Place>,
    connectors: Vec<(String, Link, [bool; 2])>,
    /// Said while nothing is known, of one provider or of both.
    unknown: Vec<(Option<Provider>, &'static str)>,
    files: Vec<(&'a glance::File, String, String)>,
    changes: Vec<Changed>,
}

fn id() -> egui::Id {
    egui::Id::new("session info")
}

/// The small button in the top right corner of the message box. Returns whether a click on it
/// closed the info, so that writing can go on.
pub(super) fn button(ui: &mut Ui, info: &mut Info, corner: Rect) -> bool {
    let ctx = ui.ctx().clone();
    let mut ui = ui.new_child(UiBuilder::new().max_rect(corner));
    let open = Popup::is_id_open(&ctx, id());
    let button = Icon::Details.button(&mut ui, corner.height(), open, "Session info");
    if button.clicked() {
        Popup::toggle_id(&ctx, id());
        info.enter = !open && button.has_focus();
        info.back = info.enter.then_some(button.id);
    }
    // The keyboard stays on the button when it was used there.
    open && button.clicked() && !button.has_focus()
}

/// Names that are in the list more than once get their parent folder in front.
fn folder_name(all: &[PathBuf], dir: &Path) -> String {
    let twin = |d: &PathBuf| d != dir && d.file_name() == dir.file_name();
    let name = match dir.parent() {
        Some(parent) if all.iter().any(twin) => {
            format!("{}/{}", file_name(parent), file_name(dir))
        }
        _ => file_name(dir),
    };
    tidy(&name, 120)
}

/// Both providers in one list. The same name in two states makes two rows, those that need
/// something first.
fn merged(lists: &[Option<Vec<Connector>>; 2]) -> Vec<(String, Link, [bool; 2])> {
    let mut all: Vec<(String, Link, [bool; 2])> = vec![];
    for (p, list) in lists.iter().enumerate() {
        for (name, link) in list.iter().flatten() {
            // The mark of Claude says this already.
            let name = name.strip_prefix("claude.ai ").unwrap_or(name);
            // Claude calls the server of a plugin `plugin:name:server`.
            let own = name.strip_prefix("plugin:").and_then(|n| n.split_once(':'));
            let name = match own {
                Some((plugin, server)) if plugin == server => plugin.into(),
                Some((plugin, server)) => format!("{plugin} · {server}"),
                None => name.to_owned(),
            };
            match all.iter_mut().find(|(n, l, _)| *n == name && l == link) {
                Some(row) => row.2[p] = true,
                None => all.push((name, *link, [p == 0, p == 1])),
            }
        }
    }
    all.sort_by_cached_key(|(name, link, _)| (*link, name.to_lowercase()));
    all
}

/// What stands beside the name when it matters, what is said about it, and the colour of its dot.
fn state(link: Link) -> (&'static str, &'static str, Color32) {
    let c = colors();
    match link {
        Link::SignIn => ("Sign-in needed", "Sign-in needed", c.warn),
        Link::Failed => ("Failed", "Failed to start", c.red),
        Link::Starting => ("", "Starting when it was last heard of", c.faint),
        Link::Connected => ("", "Connected", c.good),
        Link::Loaded => ("", "Plugin", c.good),
        Link::Off => ("Off", "Turned off", c.faint),
        Link::Unclear => ("", "Status not known", c.faint),
    }
}

/// The way out that the chat gives for a server that did not start.
fn advice(has: [bool; 2]) -> &'static str {
    match has {
        [true, true] => "Run claude or codex in a terminal and use /mcp",
        [true, _] => "Run claude in a terminal and use /mcp",
        _ => "Run codex in a terminal and use /mcp",
    }
}

/// Whether it takes the person to put it right.
fn needs(link: Link) -> bool {
    matches!(link, Link::SignIn | Link::Failed)
}

enum Mark<'a> {
    Icon(Icon, Color32),
    File(&'a Path),
    Dot(Color32),
}

/// One entry: a mark, a name and quieter words after it. `end` is kept free at the right.
fn row(
    ui: &mut Ui,
    mark: Mark,
    name: &str,
    detail: (&str, Color32),
    end: f32,
    on: bool,
) -> Response {
    let sense = if on { Sense::click() } else { Sense::hover() };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
    let mut area = r;
    area.max.x -= end;
    paint(ui, area, r, &resp, mark, name, detail);
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    resp
}

fn paint(
    ui: &Ui,
    area: Rect,
    back: Rect,
    resp: &Response,
    mark: Mark,
    name: &str,
    detail: (&str, Color32),
) {
    if !ui.is_rect_visible(back) {
        return;
    }
    let p = ui.painter();
    if resp.sense.senses_click() {
        choice_background(ui, back, resp, false, Color32::TRANSPARENT);
    }
    let at = area.left_center() + vec2(16., 0.);
    match mark {
        Mark::Icon(icon, ink) => icon.draw(p, at, 15., ink),
        Mark::File(path) => art::file_icon(p, at, path),
        Mark::Dot(ink) => drop(p.circle_filled(at, 3.2, ink)),
    }
    let mut job = LayoutJob::default();
    let format = |size, ink| TextFormat::simple(FontId::proportional(size), ink);
    job.append(name, 0., format(13., colors().fg));
    if !detail.0.is_empty() {
        let gap = if name.is_empty() { 0. } else { 8. };
        job.append(detail.0, gap, format(12., detail.1));
    }
    let text = area.with_min_x(area.left() + 30.);
    chrome::fitted(p, text.with_max_x(area.right() - 6.), job, colors().fg);
}

/// `said` is for a screen reader, when there is more on the line than the name.
fn heading(ui: &mut Ui, name: &str, said: &str, right: impl FnOnce(&mut Ui)) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
    let font = FontId::proportional(12.);
    let text = r.with_min_x(r.left() + 8.);
    chrome::line(ui.painter(), text, name, font, colors().muted);
    let text = format!("{name}{said}");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let place = r.with_max_x(r.right() - 8.);
    right(&mut ui.new_child(UiBuilder::new().max_rect(place).layout(layout)));
}

fn quiet(ui: &mut Ui, text: &str, p: Option<Provider>) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
    let font = FontId::proportional(12.);
    let line = r.shrink2(vec2(8., 0.));
    chrome::line(ui.painter(), line, text, font, colors().faint);
    let mut said = text.to_owned();
    if let Some(p) = p {
        marks(ui, r, BOTH.map(|other| other == p));
        said = format!("{} · {text}", p.name());
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &said));
}

/// The first `few` rows of a section, and one that shows the others.
fn rows<T>(
    ui: &mut Ui,
    full: &mut bool,
    items: &[T],
    few: usize,
    what: &str,
    mut draw: impl FnMut(&mut Ui, &T),
) {
    // One more row takes no more room than saying that there is one.
    let some = if items.len() == few + 1 { few + 1 } else { few };
    let shown = if *full { items.len() } else { some };
    items.iter().take(shown).for_each(|item| draw(ui, item));
    if items.len() > some {
        let text = if *full { "Show less" } else { "Show more" };
        let (icon, ink) = (if *full { Icon::Up } else { Icon::Down }, colors().muted);
        let more = row(ui, Mark::Icon(icon, ink), "", (text, ink), 0., true);
        if art::named(more, &format!("{text}, {what}")).clicked() {
            *full = !*full;
        }
    }
}

/// Fades the edges behind which there is more.
fn fade<R>(ui: &Ui, list: &egui::scroll_area::ScrollAreaOutput<R>) {
    let r = list.inner_rect;
    let above = list.state.offset.y;
    let below = list.content_size.y - r.height() - above;
    for (y, step, hidden) in [(r.top(), 1., above), (r.bottom() - 1., -1., below)] {
        for i in 0..if hidden > 0.5 { 22 } else { 0 } {
            let line = egui::pos2(r.left(), y + step * i as f32);
            let line = Rect::from_min_size(line, vec2(r.width(), 1.));
            let ink = colors().bar.gamma_multiply(1. - i as f32 / 22.);
            ui.painter().rect_filled(line, 0., ink);
        }
    }
}

/// +12 −4 from the right edge to the left.
fn sums(p: &egui::Painter, right: egui::Pos2, lines: Option<(usize, usize)>) {
    let (added, removed) = lines.unwrap_or_default();
    let mut at = right;
    for (sign, n, ink) in [("−", removed, colors().red), ("+", added, colors().good)] {
        if n > 0 {
            let font = FontId::proportional(12.);
            let text = format!("{sign}{n}");
            let text = p.text(at, egui::Align2::RIGHT_CENTER, text, font, ink);
            at.x = text.left() - 6.;
        }
    }
}

fn said(lines: Option<(usize, usize)>) -> String {
    match lines {
        Some((added, removed)) if added + removed > 0 => format!(" · +{added} −{removed}"),
        _ => String::new(),
    }
}

impl View<'_> {
    fn draw(&self, ui: &mut Ui, info: &mut [bool; 4]) -> Option<Act> {
        ui.spacing_mut().item_spacing = vec2(6., 0.);
        let mut act = None;
        let mut first = true;
        let mut next = |ui: &mut Ui| {
            if !std::mem::take(&mut first) {
                chrome::menu_separator(ui);
            }
        };
        let [places, connectors, files, changes] = info;
        if !self.places.is_empty() {
            next(ui);
            rows(ui, places, &self.places, 3, "folders", |ui, place| {
                if place.show(ui) {
                    act = Some(Act::Folder(place.root.clone()));
                }
            });
        }
        if !self.connectors.is_empty() || !self.unknown.is_empty() {
            next(ui);
            let broken = |(_, link, _): &&(String, Link, _)| needs(*link);
            let broken = self.connectors.iter().filter(broken).count();
            heading(ui, "Connectors", "", |ui| {
                let manage = ui.link(label("Manage").color(colors().accent));
                let hint = "Sign in and manage plugins in Settings";
                if manage.tip(hint).clicked() {
                    act = Some(Act::Plugins);
                }
            });
            rows(
                ui,
                connectors,
                &self.connectors,
                // Those that need something come first, and all of them if they are not many.
                broken.clamp(3, 5),
                "connectors",
                |ui, item| {
                    if connector(ui, item) {
                        act = Some(Act::Plugins);
                    }
                },
            );
            for (p, text) in &self.unknown {
                quiet(ui, text, *p);
            }
        }
        if !self.files.is_empty() {
            next(ui);
            heading(ui, "Files from this chat", "", |_| {});
            rows(
                ui,
                files,
                &self.files,
                5,
                "files",
                |ui, (file, name, folder)| {
                    let mark = match file.keys {
                        true => Mark::Icon(Icon::Lock, colors().muted),
                        false => Mark::File(&file.path),
                    };
                    let detail = (folder.as_str(), colors().muted);
                    let resp = row(ui, mark, name, detail, 0., !file.keys);
                    let path = tidy(&file.path.to_string_lossy(), 600);
                    if file.keys {
                        let text = format!("{name}. Usually holds keys or passwords");
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text)
                        });
                        resp.on_hover_text(format!("{path}\nUsually holds keys or passwords"));
                    } else if art::named(resp, &path).clicked() {
                        act = Some(Act::Open(file.path.clone()));
                    }
                },
            );
        }
        if !self.changes.is_empty() {
            next(ui);
            let one = self.changes.len() == 1;
            let sum = match &self.changes[..] {
                [only] => said(only.lines),
                _ => String::new(),
            };
            heading(ui, "Changes", &sum, |ui| {
                if let [only] = &self.changes[..] {
                    let right = ui.max_rect().right_center();
                    sums(ui.painter(), right, only.lines);
                }
            });
            rows(ui, changes, &self.changes, 2, "repositories", |ui, repo| {
                if !one {
                    let mark = Mark::Icon(Icon::Folder, colors().muted);
                    let resp = row(ui, mark, &repo.name, ("", colors().muted), 96., false);
                    let right = resp.rect.right_center() - vec2(8., 0.);
                    sums(ui.painter(), right, repo.lines);
                    let text = format!("{}{}", repo.name, said(repo.lines));
                    let kind = egui::WidgetType::Label;
                    resp.widget_info(|| egui::WidgetInfo::labeled(kind, true, &text));
                }
                if let Some(commit) = actions(ui, (!one).then_some(repo.name.as_str())) {
                    let root = repo.root.clone();
                    act = Some(Act::Changes { root, commit });
                }
            });
        }
        act
    }
}

/// What to do with the changes of one repository. **Push** and **Create pull request** belong at
/// the end of this row once initd has them. A clean repository with commits to push then needs
/// its row above as well.
fn actions(ui: &mut Ui, repo: Option<&str>) -> Option<bool> {
    let mut chosen = None;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 29.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_space(if repo.is_some() { 30. } else { 8. });
            for (icon, name, commit) in [
                (Icon::FileText, "Review", false),
                (Icon::Check, "Commit…", true),
            ] {
                let font = FontId::proportional(12.5);
                let button = chrome::control(ui, Some(icon), name, colors().fg, false, font);
                if let Some(repo) = repo {
                    let text = format!("{} in {repo}", name.trim_end_matches('…'));
                    art::field_name(&button, &text);
                }
                if button.gained_focus() {
                    button.scroll_to_me(None);
                }
                if button.clicked() {
                    chosen = Some(commit);
                }
            }
        },
    );
    chosen
}

/// Each provider has a column of its own at the right.
fn marks(ui: &Ui, row: Rect, has: [bool; 2]) {
    let mut at = row.right_center() - vec2(38., 0.);
    for p in BOTH {
        if has[p as usize] {
            let (icon, ink) = Icon::route(Route::Single(p));
            icon.draw(ui.painter(), at, 14., ink);
        }
        at.x += 22.;
    }
}

/// One connector, with the marks of the providers that have it in columns of their own.
/// Returns whether to open Plugins, which has the sign-in. It does not know the others.
fn connector(ui: &mut Ui, (name, link, has): &(String, Link, [bool; 2])) -> bool {
    let (text, hint, ink) = state(*link);
    let sign_in = *link == Link::SignIn;
    let detail = if needs(*link) { ink } else { colors().muted };
    let resp = row(ui, Mark::Dot(ink), name, (text, detail), 52., sign_in);
    marks(ui, resp.rect, *has);
    let who = match has {
        [true, true] => "Claude and Codex",
        [true, _] => "Claude",
        _ => "Codex",
    };
    let mut text = format!("{name} · {who} · {hint}");
    if *link == Link::Failed {
        text += &format!(". {}", advice(*has));
    }
    if sign_in {
        return art::named(resp, &format!("{text}. Open Plugins")).clicked();
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
    resp.on_hover_text(text);
    false
}

impl Place {
    /// The folder at the left, its branch at the right and a button that copies the path.
    /// Returns whether to show the folder.
    fn show(&self, ui: &mut Ui) -> bool {
        let size = vec2(ui.available_width(), ROW);
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        let id = ui.id().with(("place", &self.root));
        let c = colors();
        let mut text = LayoutJob::default();
        if !self.branch.is_empty() {
            let kind = if self.worktree { " · worktree" } else { "" };
            for (part, ink) in [(self.branch.as_str(), c.muted), (kind, c.faint)] {
                text.append(part, 0., TextFormat::simple(FontId::proportional(12.), ink));
            }
        }
        let width = match text.is_empty() {
            true => 0.,
            false => ui.painter().layout_job(text.clone()).size().x.ceil() + 34.,
        };
        let edge = r.right() - width.min(r.width() * 0.58);
        let whole = r.with_max_x(edge);
        let copy = Rect::from_center_size(whole.right_center() - vec2(12., 0.), vec2(24., 24.));
        let folder = whole.with_max_x(copy.left());
        let resp = ui.interact(folder, id.with("folder"), Sense::click());
        let button = ui.interact(copy, id.with("path"), Sense::click());
        let hot = ui.rect_contains_pointer(r) || resp.has_focus() || button.has_focus();
        // A long name has the room of the button until that shows.
        let area = if hot { folder } else { whole };
        let mark = Mark::Icon(Icon::Folder, c.muted);
        paint(ui, area, folder, &resp, mark, &self.name, ("", c.muted));
        let path = self.root.to_string_lossy();
        transcript::copy_control(ui, copy, button, &path, "Copy path", hot);
        if width > 0. {
            self.show_branch(ui, r.with_min_x(edge + 2.), text, id.with("branch"));
        }
        let resp = art::named(resp, &format!("Show {} in Files", tidy(&path, 600)));
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        resp.clicked()
    }

    fn show_branch(&self, ui: &Ui, r: Rect, text: LayoutJob, id: egui::Id) {
        let c = colors();
        let now = ui.input(|i| i.time);
        let left = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(now) - now;
        // A name that is no branch is nothing to copy.
        let real = self.branch != "HEAD (no branch)";
        let sense = if real { Sense::click() } else { Sense::hover() };
        let resp = ui.interact(r, id, sense);
        choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
        let mark = r.left_center() + vec2(13., 0.);
        let line = r.shrink2(vec2(6., 0.)).with_min_x(r.left() + 24.);
        if left > 0. {
            Icon::Check.draw(ui.painter(), mark, 13., c.good);
            let font = FontId::proportional(12.);
            chrome::line(ui.painter(), line, "Copied", font, c.muted);
            (ui.ctx()).request_repaint_after(Duration::from_secs_f64(left));
        } else {
            Icon::Branch.draw(ui.painter(), mark, 13., c.muted);
            chrome::fitted(ui.painter(), line, text, c.muted);
        }
        let mut hint = match real {
            true => format!("Copy branch name {}", self.branch),
            false => "No branch is checked out".into(),
        };
        if let Some(source) = &self.source {
            hint += &format!("\nWorktree of {}", tidy(&source.to_string_lossy(), 600));
        } else if self.worktree {
            hint += "\nThis folder is a worktree";
        }
        if art::named_action(resp, &hint, real).clicked() {
            ui.ctx().copy_text(self.branch.clone());
            ui.data_mut(|d| d.insert_temp(id, now + 1.4));
        }
    }
}

impl App {
    /// Escape closes it before anything else in the chat hears of the key.
    pub(super) fn leave_info(&mut self, ctx: &Context) {
        let context = Popup::is_id_open(ctx, chat::context_id());
        if (context || Popup::is_id_open(ctx, id()))
            && !self.covered()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            Popup::close_all(ctx);
            let back = match context {
                true => chat::context_back(ctx),
                false => self.info.back.take(),
            };
            match back {
                Some(button) => ctx.memory_mut(|m| m.request_focus(button)),
                None => self.focus_prompt = true,
            }
        }
    }

    /// Draws it above everything that belongs to the message box: a request that waits for an
    /// answer, the queue and the agents stay in sight.
    pub(super) fn session_info(&mut self, ctx: &Context, chat: Rect) {
        let i = self.desk.active;
        let asked = self.session_jobs(i).any(Job::waiting_on_user);
        let arrived = asked && !self.info.asked;
        self.info.asked = asked;
        if arrived {
            // Nor does the context popover.
            Popup::close_id(ctx, chat::context_id());
        }
        if std::mem::take(&mut self.info.show) {
            Popup::open_id(ctx, id());
        }
        if !Popup::is_id_open(ctx, id()) {
            self.info.drawn = false;
            return;
        }
        let s = &self.desk.sessions[i];
        let other = self.info.chat.0 != s.id;
        if other || self.info.chat.1 != s.folders {
            let old = std::mem::take(&mut self.info);
            self.info = Info {
                chat: (s.id.clone(), s.folders.clone()),
                asked,
                enter: old.enter,
                back: old.back,
                height: old.height,
                signed_in: old.signed_in,
                ..Default::default()
            };
            if other && old.drawn {
                return Popup::close_id(ctx, id());
            }
        }
        // It never covers a request that has just come.
        if arrived || self.covered() {
            return Popup::close_id(ctx, id());
        }
        self.info.drawn = true;
        self.look_around(ctx);

        let mut full = self.info.full;
        let mut enter = self.info.enter;
        let box_top = self.composer_area.map_or(chat.bottom(), |r| r.top() + 7.);
        let mut bottom = box_top - 6.;
        // A notice is in the same place and stays readable.
        if !self.notice.is_empty()
            && let Some(notice) = ctx.memory(|m| m.area_rect("notice"))
        {
            bottom = bottom.min(notice.top() - 4.);
        }
        // Only a question stays clear of it at any height. The smallest window has more room.
        let least = if asked { ROW * 2. } else { LEAST };
        bottom = bottom.max(chat.top() + least).min(chat.bottom());
        // The message box stands in from the chat by this much.
        let chat = chat.shrink2(vec2(2., 0.));
        let anchor = Rect::from_x_y_ranges(chat.x_range(), bottom..=bottom);
        let margin = egui::Margin::symmetric(4, 6);
        let room = bottom - chat.top() - 18.;
        let view = self.info_view();
        let shown = Popup::new(id(), ctx.clone(), anchor, egui::LayerId::background())
            .open_memory(None)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .align(egui::emath::RectAlign::TOP_END)
            .align_alternatives(&[])
            .frame(chrome::compact_frame(ctx).inner_margin(margin))
            .show(|ui| {
                // The frame and its margin take ten points of the width.
                ui.set_width(WIDTH.min(chat.width() - 10.));
                // It would keep the height it had before there was more to show.
                ui.set_max_height(room);
                let list = ScrollArea::vertical().max_height(room).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // Nothing takes the keyboard while it is only measured.
                    if enter && !ui.is_sizing_pass() {
                        enter = false;
                        ui.ctx().memory_mut(|m| {
                            if let Some(button) = m.focused() {
                                m.surrender_focus(button);
                            }
                            m.move_focus(egui::FocusDirection::Next);
                        });
                    }
                    view.draw(ui, &mut full)
                });
                fade(ui, &list);
                list.inner
            });
        (self.info.full, self.info.enter) = (full, enter);
        let Some(shown) = shown else {
            return;
        };
        // It stands on its lower edge, placed by the height it had before.
        let height = shown.response.rect.height();
        if (height - self.info.height).abs() > 0.5 {
            self.info.height = height;
            ctx.request_discard("Session info changed its height");
        }
        let Some(act) = shown.inner else {
            return;
        };
        Popup::close_id(ctx, id());
        match act {
            Act::Plugins => self.dialog = Dialog::Plugins,
            Act::Open(file) => self.open_file(ctx, file),
            Act::Folder(root) => self.show_folder(ctx, &root, Tab::Files),
            Act::Changes { root, commit } => self.info_changes(ctx, &root, commit),
        }
    }

    /// Reads the folders and files again in the background when something may have changed.
    fn look_around(&mut self, ctx: &Context) {
        let i = self.desk.active;
        let s = &self.desk.sessions[i];
        let ex = &self.explorer[&i];
        let live: Vec<_> = self
            .session_jobs(i)
            .flat_map(|job| job.sides.iter().flat_map(|side| side.files.iter().cloned()))
            .collect();
        let stamp = (ex.generation, ex.loading, s.history.len(), live.len());
        let now = Instant::now();
        if self.info.looking {
            return;
        }
        if self.info.stamp == stamp
            && let Some(next) = self.info.next
            && now < next
        {
            return ctx.request_repaint_after(next - now);
        }
        let named = |e: &Entry| -> Named {
            let changes = e.changes.as_ref().map(|c| c.id.clone());
            (e.files.iter().map(|f| s.current(f)).collect(), changes)
        };
        // A prompt has files too, but those are the person's own.
        let replies = s.history.iter().rev().filter(|e| !e.input);
        let replies = replies.filter(|e| !e.files.is_empty() || e.changes.is_some());
        let replies = std::iter::once((live, None)).chain(replies.map(named));
        let replies = replies.collect();
        let repos = ex.workspace.repos.iter().map(|r| r.root.clone()).collect();
        let (id, folders) = self.info.chat.clone();
        let (media, store) = (self.store.media.clone(), self.changes_dir());
        self.info.stamp = stamp;
        self.info.looking = true;
        self.background(ctx, move || {
            let began = Instant::now();
            let glance = glance::look(repos, replies, &folders, &media, &store);
            // A large repository gets longer pauses.
            let pause = PAUSE.max(began.elapsed() * 10);
            Message::Glanced(id, folders, Box::new(glance), pause)
        });
    }

    pub(super) fn glanced(
        &mut self,
        ctx: &Context,
        chat: (String, Vec<PathBuf>),
        glance: Glance,
        pause: Duration,
    ) {
        if self.info.chat == chat {
            // A folder that was moved or removed. The scan forgets it, so this happens once.
            let ex = &self.explorer[&self.desk.active];
            let listed = |root: &PathBuf| ex.workspace.repos.iter().any(|r| r.root == *root);
            let again = !ex.loading && glance.gone.iter().any(listed);
            self.info.glance = Some(glance);
            self.info.looking = false;
            self.info.next = Some(Instant::now() + pause);
            if again && self.desk.session().id == self.info.chat.0 {
                self.refresh(ctx, self.desk.active);
            }
        }
    }

    fn info_view(&self) -> View<'_> {
        let i = self.desk.active;
        let s = &self.desk.sessions[i];
        let ws = &self.explorer[&i].workspace;
        let glance = self.info.glance.as_ref();
        let gone = |root: &PathBuf| glance.is_some_and(|g| g.gone.contains(root));
        let repos = || ws.repos.iter().filter(|r| !gone(&r.root));
        // Until the first scan ends there are only the folders.
        let mut roots = s.folders.clone();
        roots.extend(ws.tabs().into_iter().filter(|dir| !s.folders.contains(dir)));
        let looked = |root: &Path| glance?.repos.iter().find(|r| r.root == root);
        let places = roots.iter().map(|root| {
            let known = repos().find(|r| r.root == *root);
            let now = looked(root);
            let branch = now.map(|r| &r.branch).or(known.map(|r| &r.branch));
            let source = self.trees.source(root).map(Path::to_owned);
            Place {
                name: folder_name(&roots, root),
                branch: branch.map_or_else(String::new, |b| tidy(b, 1000)),
                worktree: source.is_some() || now.is_some_and(|r| r.worktree),
                source,
                root: root.clone(),
            }
        });
        let changes = repos().map(|repo| {
            let now = looked(&repo.root);
            Changed {
                root: repo.root.clone(),
                name: folder_name(&roots, &repo.root),
                files: now.map_or(repo.changes.count, |r| r.changes.len()),
                lines: now.and_then(|r| r.lines),
            }
        });
        let files = glance.map_or(&[][..], |g| &g.files).iter().map(|file| {
            let inside = s.folders.iter().find(|f| file.path.starts_with(f));
            let above = file.path.parent().unwrap_or(Path::new(""));
            let folder = match inside {
                Some(root) => {
                    let above = above.strip_prefix(root).unwrap_or(above);
                    match s.folders.len() {
                        1 => above.to_owned(),
                        _ if above.as_os_str().is_empty() => folder_name(&roots, root).into(),
                        _ => Path::new(&folder_name(&roots, root)).join(above),
                    }
                }
                None => PathBuf::new(),
            };
            let mut name = tidy(&file_name(&file.path), 200);
            // Generated images are named after their content.
            if inside.is_none() && name.len() == 68 && name.ends_with(".png") {
                name = format!("Image · {}", name.chars().take(8).collect::<String>());
            }
            (file, name, tidy(&folder.to_string_lossy(), 200))
        });
        let mut files: Vec<_> = files.collect();
        // The folder only matters where two files have the same name.
        let names: Vec<_> = files.iter().map(|(_, name, _)| name.clone()).collect();
        for (_, name, folder) in &mut files {
            if names.iter().filter(|other| *other == name).count() == 1 {
                folder.clear();
            }
        }
        View {
            places: places.collect(),
            connectors: merged(&s.connectors),
            unknown: self.unknown_connectors(),
            files,
            changes: changes.filter(|repo| repo.files > 0).collect(),
        }
    }

    /// Whose connectors are not known. Providers list them when a turn starts.
    fn unknown_connectors(&self) -> Vec<(Option<Provider>, &'static str)> {
        let s = self.desk.session();
        let used = |p: Provider| {
            let mut threads = [&s.threads, &s.freehand_threads].into_iter();
            threads.any(|t| t[p as usize].id.is_some())
        };
        let text = |used: bool| match used {
            true => "Shown after the next message",
            false => "Shown after the first message",
        };
        if s.connectors.iter().all(Option::is_none) {
            return vec![(None, text(BOTH.into_iter().any(used)))];
        }
        // A provider that the person does not have is no news.
        let has = |p: &Provider| self.setup.info[*p as usize].signed_in || used(*p);
        let unknown = |p: &Provider| s.connectors[*p as usize].is_none();
        let missing = BOTH.into_iter().filter(unknown).filter(has);
        missing.map(|p| (Some(p), text(used(p)))).collect()
    }

    /// After a sign-in or sign-out the last list says nothing about the next turn.
    pub(super) fn forget_connectors(&mut self, p: Provider) {
        for s in &mut self.desk.sessions {
            s.connectors[p as usize] = None;
        }
    }

    /// Notices when a provider was signed in or out, wherever that happened.
    pub(super) fn follow_sign_ins(&mut self) {
        for p in BOTH {
            let now = self.setup.info[p as usize].signed_in;
            if self.info.signed_in[p as usize].replace(now) == Some(!now) {
                self.forget_connectors(p);
            }
        }
    }

    /// Shows a folder of the chat in the sidebar.
    fn show_folder(&mut self, ctx: &Context, root: &Path, tab: Tab) {
        let ex = self.explorer.get_mut(&self.desk.active).unwrap();
        if let Some(n) = ex.workspace.tabs().iter().position(|dir| dir == root) {
            ex.repo = n;
        }
        self.show_tab(ctx, tab);
    }

    fn info_changes(&mut self, ctx: &Context, root: &Path, commit: bool) {
        let i = self.desk.active;
        let ws = &self.explorer[&i].workspace;
        let Some(repo) = ws.repos.iter().find(|r| r.root == root) else {
            return;
        };
        let listed = repo.changes.list();
        let glance = self.info.glance.as_ref();
        let now = glance.and_then(|g| g.repos.iter().find(|r| r.root == root));
        let files = now.map_or(&listed, |r| &r.changes);
        // The view opens on a file. That is never one with keys.
        let safe = files.iter().find(|(_, file)| {
            let path = root.join(file);
            !workspace::turns::holds_keys_on_disk(&path, Path::new(file))
        });
        let safe = safe.map(|(_, file)| root.join(file));
        if *files != listed && !self.explorer[&i].loading {
            self.refresh(ctx, i);
        }
        match safe {
            Some(file) if commit => self.commit_file(&file),
            Some(file) => self.review_file(&file),
            None => self.show_folder(ctx, root, Tab::Changes),
        }
    }
}
