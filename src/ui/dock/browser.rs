mod search;
#[cfg(test)]
mod tests;
use super::annotation::{Annotation, Edit};
use super::*;
use crate::blocklist::Cover;
use crate::browser_tools::{Action as Task, Request};
use crate::shared::{self, Page, Refusal, Site};
use crate::store::SearchEngine;
use crate::ui::webview::{Event, Seen, Shield, WebView};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use url::Url;

pub(super) fn url(input: &str) -> Reply<String> {
    let v = input.trim();
    let err = "Enter an HTTP or HTTPS address, or choose a workspace file.".to_owned();
    if v.is_empty() || v.chars().any(|c| c.is_control()) || v.contains('\\') || v.len() > 8192 {
        return Err(err);
    }
    let full = if v.contains("://") {
        v.to_string()
    } else {
        let host = v
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let scheme = if host == "localhost"
            || host.starts_with("localhost:")
            || host.starts_with("127.")
            || host.starts_with("[::1]")
            || host.starts_with("0.0.0.0")
        {
            "http"
        } else {
            "https"
        };
        format!("{scheme}://{v}")
    };
    let parsed = Url::parse(&full).map_err(|_| err.clone())?;
    if !webview::allowed(&parsed) {
        return Err(err);
    }
    Ok(parsed.into())
}
pub(super) fn page_name(source: &str) -> String {
    Url::parse(source)
        .map(|p| format!("{}{}", p.origin().ascii_serialization(), p.path()))
        .unwrap_or_default()
}
/// What the address bar shows at rest. The parser leaves internationalized
/// hosts in their ASCII form, so a lookalike letter cannot pose as another.
fn site(source: &str) -> String {
    let Ok(url) = Url::parse(source) else {
        return source.to_owned();
    };
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

const PILL: f32 = 31.;
const TOOL: f32 = 27.;

fn pill_edge() -> Stroke {
    if colors().light {
        Stroke::new(1_f32, colors().edge)
    } else {
        Stroke::NONE
    }
}

fn pill(ui: &mut Ui, draw: impl FnOnce(&mut Ui)) {
    Frame::new()
        .inner_margin((PILL - TOOL) / 2.)
        .corner_radius(PILL / 2.)
        .fill(colors().select)
        .stroke(pill_edge())
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 1.;
            draw(ui);
        });
}

/// A round button inside a pill.
fn tool(
    ui: &mut Ui,
    icon: Icon,
    caption: Option<&str>,
    ink: Color32,
    name: &str,
) -> egui::Response {
    let c = colors();
    let font = FontId::proportional(13.);
    let caption = caption.map(|s| ui.painter().layout_no_wrap(s.to_owned(), font, c.fg));
    let width = caption.as_ref().map_or(TOOL, |g| TOOL + g.size().x + 9.);
    let (r, resp) = ui.allocate_exact_size(vec2(width, TOOL), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    if hot {
        let edge = if resp.has_focus() {
            Stroke::new(1.5_f32, c.accent)
        } else {
            Stroke::NONE
        };
        let fill = c.fg.gamma_multiply(0.1);
        let inside = egui::StrokeKind::Inside;
        ui.painter().rect(r, TOOL / 2., fill, edge, inside);
    }
    let ink = if hot && ink == c.muted { c.fg } else { ink };
    let at = r.left_center() + vec2(TOOL / 2., 0.);
    icon.draw(ui.painter(), at, 15., ink);
    if let Some(caption) = caption {
        let at = r.left_center() + vec2(TOOL - 1., -0.5 * caption.size().y);
        ui.painter().galley(at, caption, c.fg);
    }
    art::named(resp, name)
}

/// A line that runs along the lower edge of the toolbar while a page loads.
fn progress(ui: &Ui, y: f32, across: egui::Rangef) {
    let ink = Stroke::new(2_f32, colors().accent);
    let Some(step) = dots::step(ui.ctx()) else {
        ui.painter().hline(across, y, ink);
        return;
    };
    let step = (step % 12) as f32 / 12.;
    let length = across.span() * 0.3;
    let from = across.min + (across.span() + length) * step - length;
    let from = from.max(across.min);
    let to = (across.min + (across.span() + length) * step).min(across.max);
    ui.painter().hline(from..=to, y, ink);
}

fn script(source: &str, request: Value) -> String {
    format!(
        "({})({},{})",
        include_str!("page.js"),
        json!(source),
        request
    )
}
fn unpack(data: Reply<String>) -> Reply<Value> {
    let raw = data?;
    if raw.len() > 256 * 1024 {
        return Err("Page response is too large.".into());
    }
    let value: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if let Some(e) = value["error"].as_str() {
        return Err(chrome::short(e, 300));
    }
    if value.is_object() {
        Ok(value)
    } else {
        Err("Page did not return a result.".into())
    }
}
#[test]
fn local_addresses_and_web_only_policy() {
    assert_eq!(url("localhost:8100").unwrap(), "http://localhost:8100/");
    assert_eq!(url("example.org").unwrap(), "https://example.org/");
    for bad in [
        "file:///C:/test",
        "javascript:alert(1)",
        "https://me:secret@example.com",
        "data:text/plain,x",
        "about:blank",
    ] {
        assert!(url(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_address_at_rest_names_the_site_it_belongs_to() {
    for (address, shown) in [
        (
            "https://www.example.org/cart?code=demo#total",
            "example.org",
        ),
        ("http://localhost:5173/", "localhost:5173"),
        ("https://example.org:443/", "example.org"),
        ("https://docs.example.org/", "docs.example.org"),
        // A Cyrillic letter in place of the first one.
        ("https://\u{435}xample.org/", "xn--xample-2of.org"),
        ("https://example.org.pay.test/", "example.org.pay.test"),
    ] {
        assert_eq!(site(address), shown);
    }
}

#[test]
fn a_focused_address_follows_the_page_until_it_is_edited() {
    let mut tab = Browser::new(String::new());
    tab.moved("https://example.org/".into(), false);
    // Clicking a link in the native view leaves egui's focus in the field.
    tab.moved("https://example.org/next".into(), true);
    assert_eq!(tab.address, "https://example.org/next");
    tab.address = "docs.rs".into();
    tab.moved("https://example.org/last".into(), true);
    assert_eq!(tab.address, "docs.rs");
}

/// An approved action. The page is searched for a password before it runs, and
/// again before anything that was read goes to the agent.
struct Running {
    seq: u64,
    request: Request,
    step: Step,
}
enum Step {
    Check(Instant),
    Act,
    CheckAgain(Instant, Reply<String>),
}
const CHECK: Duration = Duration::from_secs(1);
#[cfg(target_os = "macos")]
const CHOOSING: &str =
    "The user is choosing a login for this page. Do not retry until they say that it is done.";

/// Choosing a login from the list of macOS.
#[cfg(target_os = "macos")]
#[derive(Default)]
struct Fill {
    /// macOS has such a list.
    offered: bool,
    /// The page has the keyboard in a field for one.
    field: bool,
    /// The user is choosing now.
    choosing: bool,
}

pub(super) struct Browser {
    view: Option<WebView>,
    /// The address of the page on show. `source` may already name the next one.
    opened: String,
    page: Page,
    session_cookies: bool,
    preview: Option<preview::Page>,
    settings_open: bool,
    settings_reset: bool,
    address: String,
    source: String,
    copied_until: f64,
    title: String,
    focus: bool,
    ready: bool,
    loading: bool,
    error: String,
    area: Option<Rect>,
    #[cfg(target_os = "macos")]
    fill: Fill,
    /// How often an agent's action took the keyboard from the page.
    #[cfg(test)]
    taken: usize,
    /// How often the user went into the page with the keyboard.
    #[cfg(all(test, target_os = "macos"))]
    entered: usize,
    capture: Option<u64>,
    annotation: Option<Annotation>,
    picking: Option<u64>,
    pending: Option<Request>,
    running: Option<Running>,
    serial: u64,
}
impl Browser {
    pub(super) fn new(address: String) -> Self {
        Self {
            view: None,
            opened: String::new(),
            page: Page::Unknown,
            session_cookies: false,
            preview: None,
            settings_open: false,
            settings_reset: false,
            focus: address.is_empty(),
            address,
            source: String::new(),
            copied_until: 0.,
            title: String::new(),
            ready: false,
            loading: false,
            error: String::new(),
            area: None,
            #[cfg(target_os = "macos")]
            fill: Fill::default(),
            #[cfg(test)]
            taken: 0,
            #[cfg(all(test, target_os = "macos"))]
            entered: 0,
            capture: None,
            annotation: None,
            picking: None,
            pending: None,
            running: None,
            serial: 0,
        }
    }
    pub(super) fn preview(text: &str) -> std::io::Result<Self> {
        let page = preview::Page::start(text)?;
        let mut browser = Self::new(page.url.clone());
        browser.title = "HTML preview".into();
        browser.preview = Some(page);
        Ok(browser)
    }
    pub(super) fn title(&self) -> &str {
        if self.title.trim().is_empty() {
            "Browser"
        } else {
            &self.title
        }
    }
    pub(super) fn focus_address(&mut self) {
        if let Some(v) = &self.view {
            v.focus_parent();
        }
        self.settings_open = false;
        self.focus = true;
    }
    fn cancel(&mut self) {
        if let Some(req) = self.pending.take() {
            req.reply(Err("Browser context changed before approval.".into()));
        }
        if let Some(run) = self.running.take() {
            run.request.reply(Err(
                "Page changed during the action. Inspect before retrying.".into(),
            ));
        }
    }
    fn on_show(&self) -> &str {
        if self.opened.is_empty() {
            &self.source
        } else {
            &self.opened
        }
    }
    fn site(&self) -> Option<Site> {
        Site::of(self.on_show())
    }
    /// Asked before an agent gets to see or touch anything here.
    fn may_touch(&self) -> Result<(), Refusal> {
        shared::may_touch(self.site().as_ref(), self.page)
    }
    /// A password was entered here or elsewhere on this site.
    fn closed(&self) -> Option<Refusal> {
        self.may_touch()
            .err()
            .filter(|r| !matches!(r, Refusal::Unknown | Refusal::Filled))
    }
    fn refuse(&mut self, reason: Refusal) {
        let waiting = self.pending.take();
        for request in waiting
            .into_iter()
            .chain(self.running.take().map(|r| r.request))
        {
            request.reply(Err(reason.to_string()));
        }
    }
    fn password_entered(&mut self) {
        self.page = Page::Password;
        self.capture = None;
        self.picking = None;
        self.refuse(Refusal::Password);
    }
    fn reset_page(&mut self) {
        self.copied_until = 0.;
        self.cancel();
        self.capture = None;
        self.annotation = None;
        self.picking = None;
    }
    /// Returns whether an agent that had access to this tab keeps it.
    pub(super) fn finish(&mut self, ctx: &Context, visible: bool, granted: bool) -> bool {
        let closed = self.closed();
        if let Some(reason) = closed {
            self.refuse(reason);
            if granted && let Some(site) = self.site() {
                let why = match reason {
                    Refusal::Unreadable => "",
                    _ => ", because a password was entered",
                };
                self.error =
                    format!("Agent access to {site} has ended{why}. See Browser settings.");
                ctx.request_repaint();
            }
        } else if !granted {
            self.cancel();
        }
        let area = self.area.take();
        if !visible {
            let _ = self.events(ctx, false);
        }
        if let Some(view) = &self.view {
            if ctx.input(|i| i.pointer.any_pressed()) {
                view.focus_parent();
            }
            view.bounds(webview::pixels(ctx, area.filter(|_| visible)));
        }
        granted && closed.is_none()
    }
    fn moved(&mut self, source: String, editing_address: bool) {
        self.reset_page();
        if !editing_address || self.address == self.source {
            self.address = source.clone();
        }
        self.source = source;
    }
    fn events(&mut self, ctx: &Context, editing_address: bool) -> Option<Action> {
        while let Some(event) = self.view.as_mut().and_then(WebView::poll) {
            if let Some(action) = self.event(ctx, event, editing_address) {
                return Some(action);
            }
        }
        None
    }
    fn event(&mut self, ctx: &Context, event: Event, editing_address: bool) -> Option<Action> {
        match event {
            Event::Ready => self.ready = true,
            Event::Opened(address) => {
                self.reset_page();
                self.opened = address;
                self.page = Page::Unknown;
            }
            Event::Watch { password: true } => self.password_entered(),
            // A frame may already have said more than the page itself.
            Event::Watch { password: false } => {
                if self.page == Page::Unknown {
                    self.page = Page::Clean;
                }
            }
            Event::Checked(seq, result) => self.checked(seq, result),
            #[cfg(target_os = "macos")]
            Event::Login(field) => self.fill.field = field,
            #[cfg(target_os = "macos")]
            Event::Choosing(on) => {
                self.fill.choosing = on;
                if on && let Some(run) = self.running.take() {
                    run.request.reply(Err(CHOOSING.into()));
                }
            }
            Event::Loading(start) => {
                self.loading = start;
                if start {
                    self.reset_page();
                    self.error.clear();
                }
            }
            Event::Title(s) => self.title = chrome::short(&s, 150),
            Event::Source(s) if s != self.source && s != "about:blank" => {
                self.moved(s, editing_address);
            }
            Event::Shortcut('l') => self.focus_address(),
            Event::Shortcut('w') => return Some(Action::Close),
            Event::Shortcut('t') => return Some(Action::Add),
            Event::Shortcut('b') => return Some(Action::Hide),
            Event::Error(e) => {
                self.loading = false;
                self.error = e;
            }
            Event::Screenshot(seq, result) if self.capture == Some(seq) => {
                self.capture = None;
                match result
                    .and_then(|png| Annotation::from_png(ctx, &png).map_err(|e| e.to_string()))
                {
                    Ok(mark) => self.annotation = Some(mark),
                    Err(e) => self.error = e,
                }
            }
            Event::Script(seq, result) if self.picking == Some(seq) => {
                self.picking = None;
                if let Ok(data) = unpack(result)
                    && let Some(mark) = &mut self.annotation
                {
                    mark.picked(&data);
                }
            }
            Event::Script(seq, result) => {
                self.acted(seq, unpack(result).map(|data| data.to_string()));
            }
            Event::Screenshot(seq, result) => {
                self.acted(
                    seq,
                    result.and_then(|png| {
                        if png.len() > 8 * 1024 * 1024 {
                            Err("Screenshot too large. Make the pane smaller.".into())
                        } else {
                            Ok(STANDARD.encode(png))
                        }
                    }),
                );
            }
            _ => {}
        }
        None
    }
    /// The user may be typing in the page, also a password. An action that can
    /// move the keyboard or change the page must not catch that.
    fn before_agent(&mut self) {
        #[cfg(test)]
        {
            self.taken += 1;
        }
        if let Some(view) = &self.view {
            view.before_agent();
        }
    }
    fn start(&mut self, request: Request, step: Step) {
        if matches!(step, Step::Act)
            && !matches!(
                request.action,
                // These only look, or move what is on show.
                Task::Inspect | Task::Screenshot | Task::Scroll { .. }
            )
        {
            self.before_agent();
        }
        self.serial += 1;
        let seq = self.serial;
        if let Some(view) = &self.view {
            match (&step, &request.action) {
                (Step::Check(_) | Step::CheckAgain(..), _) => view.check(seq),
                (Step::Act, Task::Screenshot) => view.screenshot(seq),
                (Step::Act, action) => view.execute(seq, &script(&self.source, json!(action))),
            }
        }
        self.running = Some(Running { seq, request, step });
    }
    fn checked(&mut self, seq: u64, result: Result<Seen, String>) {
        let Some(run) = self.running.take_if(|r| r.seq == seq) else {
            return;
        };
        let refusal = match result {
            Err(e) => Some(e),
            Ok(seen) if seen.password => {
                if let Some(site) = self.site() {
                    shared::lock(site, !self.session_cookies);
                }
                self.password_entered();
                Some(Refusal::Password.to_string())
            }
            Ok(seen) if seen.filled => {
                self.page = Page::Filled;
                self.may_touch().err().map(|r| r.to_string())
            }
            Ok(seen) => {
                // The page's own password may be gone without a new page.
                if self.page == Page::Filled {
                    self.page = Page::Clean;
                }
                self.may_touch().err().map(|r| r.to_string()).or_else(|| {
                    seen.refusal(&run.request.action, cfg!(windows))
                        .map(str::to_owned)
                })
            }
        };
        match (refusal, run.step) {
            (Some(reason), _) => run.request.reply(Err(reason)),
            (None, Step::Check(_)) => self.start(run.request, Step::Act),
            (None, Step::CheckAgain(_, result)) => run.request.reply(result),
            (None, Step::Act) => {}
        }
    }
    fn acted(&mut self, seq: u64, result: Reply<String>) {
        let Some(run) = self.running.take_if(|r| r.seq == seq) else {
            return;
        };
        if let Err(reason) = self.may_touch() {
            run.request.reply(Err(reason.to_string()));
        } else if matches!(run.request.action, Task::Inspect | Task::Screenshot) && result.is_ok() {
            self.start(run.request, Step::CheckAgain(Instant::now(), result));
        } else {
            run.request.reply(result);
        }
    }
    fn navigate(&mut self, destination: Reply<String>) {
        match destination {
            Ok(dest) => {
                self.reset_page();
                self.error.clear();
                self.address = dest;
                if let Some(view) = &self.view {
                    view.navigate(&self.address);
                }
            }
            Err(e) => self.error = e,
        }
    }
    fn allow(&mut self, req: Request) {
        if req.expired() {
            return;
        }
        if let Some(reason) = self.closed() {
            req.reply(Err(reason.to_string()));
            return;
        }
        // What the user chooses goes to the field with the keyboard. An agent
        // must not move that to another one.
        #[cfg(target_os = "macos")]
        if self.fill.choosing {
            req.reply(Err(CHOOSING.into()));
            return;
        }
        if self.annotation.is_some() || self.capture.is_some() {
            req.reply(Err("The user is annotating this page.".into()));
            return;
        }
        if let Task::Navigate { url: target } = &req.action {
            match url(target) {
                Ok(dest) => {
                    let site = Site::of(&dest);
                    if let Err(reason) = shared::may_touch(site.as_ref(), Page::Clean) {
                        req.reply(Err(reason.to_string()));
                        return;
                    }
                    self.before_agent();
                    self.navigate(Ok(dest));
                    req.reply(Ok(
                        "Navigation started. Inspect the page after it loads.".into()
                    ));
                }
                Err(e) => req.reply(Err(e)),
            }
            return;
        }
        if self.loading || url(&self.source).is_err() {
            req.reply(Err("Wait for a live web page to finish loading.".into()));
            return;
        }
        if let Err(reason) = self.may_touch()
            && reason != Refusal::Filled
        {
            req.reply(Err(reason.to_string()));
            return;
        }
        self.start(req, Step::Check(Instant::now()));
    }
    fn shared_page(&self) -> String {
        if self.source.is_empty() {
            "New tab".into()
        } else {
            page_name(&self.source)
        }
    }
    fn approvals(&mut self, ui: &mut Ui, g: &Grant) {
        if self.pending.as_ref().is_some_and(Request::expired) {
            self.pending = None;
        }
        if let Some(run) = self.running.take_if(|r| {
            r.request.expired()
                || matches!(r.step, Step::Check(at) | Step::CheckAgain(at, _) if at.elapsed() > CHECK)
        }) {
            run.request.reply(Err(
                "The page did not answer when it was checked for a password. Try again.".into(),
            ));
        }
        if self.running.is_some() {
            dots::line(ui, Sign::Work, label("Running approved browser action…"));
            ui.ctx().request_repaint_after(Duration::from_millis(250));
            return;
        }
        if self.pending.is_none() {
            self.pending = g.bridge.try_recv();
        }
        let Some(request) = &self.pending else {
            return;
        };
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        let action = match &request.action {
            Task::Navigate { url } => format!("Open {url}"),
            Task::Inspect => "Read page text and controls".to_string(),
            Task::Screenshot => "Share a screenshot of this viewport".to_string(),
            Task::Click { selector } => format!("Click {selector}"),
            Task::Type { selector, text } => format!("Fill {selector} with {}", json!(text)),
            Task::Scroll { x, y } => format!("Scroll by {x}, {y} px"),
        };
        let mut answer = None;
        Frame::new()
            .inner_margin(7)
            .fill(colors().bar)
            .stroke(Stroke::new(1_f32, colors().warn))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let site = self.shared_page();
                ui.add(egui::Label::new(label(&site)).truncate())
                    .on_hover_text(site);
                ui.label(label(
                    "Access ends when you switch tabs or hide this panel.",
                ));
                ScrollArea::vertical().max_height(66.).show(ui, |ui| {
                    ui.add(egui::Label::new(action).wrap());
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        label(format!("{} request", request.provider().name()))
                            .color(colors().warn),
                    );
                    if ui.button("Deny").clicked() {
                        answer = Some(false);
                    }
                    if ui.add(primary("Allow once")).clicked() {
                        answer = Some(true);
                    }
                });
            });
        if let Some(allow) = answer
            && let Some(req) = self.pending.take()
        {
            if allow {
                self.allow(req);
            } else {
                req.reply(Err("User declined.".into()));
            }
        }
    }
    /// Page controls in two pills with the address between them, so that the
    /// page keeps everything below.
    fn toolbar(
        &mut self,
        ui: &mut Ui,
        id: u64,
        active_pane: bool,
        engine: SearchEngine,
        granted: bool,
    ) {
        let c = colors();
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::hover());
        let line = Rect::from_center_size(row.center(), vec2(row.width() - 4., PILL));
        let side = |ui: &mut Ui, layout| {
            ui.new_child(egui::UiBuilder::new().max_rect(line).layout(layout))
        };
        let wide = row.width() >= 480.;
        let page = !self.source.is_empty();
        let mut left = side(ui, Layout::left_to_right(Align::Center));
        // In a narrow pane, an address being typed takes their place.
        let roomy = wide || !ui.memory(|m| m.has_focus(edit_id(id)));
        if roomy {
            pill(&mut left, |ui| self.travel(ui));
            if page {
                left.add_space(6.);
                pill(&mut left, |ui| self.annotate(ui, wide));
            }
            left.add_space(8.);
        }
        let mut right = side(ui, Layout::right_to_left(Align::Center));
        pill(&mut right, |ui| {
            let ink = if granted { c.good } else { c.muted };
            let hint = "Browser settings";
            if tool(ui, Icon::Adjustments, None, ink, hint)
                .on_hover_text("Search, cookies and agent access")
                .clicked()
            {
                self.settings_open = !self.settings_open;
                self.settings_reset = self.settings_open;
            }
            if page {
                self.copy_link(ui);
            }
            #[cfg(target_os = "macos")]
            self.key_button(ui);
        });
        let (from, to) = (left.min_rect().right(), right.min_rect().left() - 8.);
        let mut field = Rect::from_x_y_ranges(from..=to, line.y_range());
        // In the middle of the pane, as long as that leaves it wide enough.
        let middle = row.center().x;
        let half = (middle - field.left())
            .min(field.right() - middle)
            .min(300.);
        if roomy && half >= 110. {
            field = Rect::from_x_y_ranges(middle - half..=middle + half, line.y_range());
        }
        self.address(ui, field, id, active_pane, engine);
    }

    fn travel(&mut self, ui: &mut Ui) {
        let c = colors();
        let (back, forward) = self.view.as_ref().map_or((false, false), WebView::history);
        ui.add_enabled_ui(back, |ui| {
            if tool(ui, Icon::Back, None, c.muted, "Back").clicked()
                && let Some(view) = &self.view
            {
                view.back();
            }
        });
        ui.add_enabled_ui(forward, |ui| {
            if tool(ui, Icon::Right, None, c.muted, "Forward").clicked()
                && let Some(view) = &self.view
            {
                view.forward();
            }
        });
        let (icon, hint) = if self.loading {
            (Icon::Close, "Stop loading")
        } else {
            (Icon::Refresh, "Reload")
        };
        ui.add_enabled_ui(self.loading || !self.source.is_empty(), |ui| {
            if tool(ui, icon, None, c.muted, hint).clicked()
                && let Some(view) = &self.view
            {
                if self.loading {
                    view.stop();
                } else {
                    view.reload();
                }
            }
        });
    }

    fn address(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        id: u64,
        active_pane: bool,
        engine: SearchEngine,
    ) {
        let c = colors();
        let key = edit_id(id);
        let focused = ui.memory(|m| m.has_focus(key));
        let edge = if focused {
            Stroke::new(1_f32, c.accent)
        } else {
            pill_edge()
        };
        let inside = egui::StrokeKind::Inside;
        ui.painter().rect(area, PILL / 2., c.select, edge, inside);
        // At rest, only the site shows. The whole address is one click away.
        let rest = !focused && !self.source.is_empty() && self.address == self.source;
        let go = !self.address.trim().is_empty() && self.address != self.source;
        let hint = active_pane
            && hints::visible(ui.ctx())
            && (cfg!(target_os = "macos") || !terminal::focused(ui.ctx()));
        let mut line = area.shrink2(vec2(13., 0.));
        if go {
            line.max.x = area.right() - 31.;
        }
        if hint {
            line.max.x -= 23.;
        }
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let mut site = site(&self.source);
        let text = if rest { &mut site } else { &mut self.address };
        let edit = TextEdit::singleline(text)
            .id(key)
            .frame(false)
            .margin(egui::Margin::ZERO)
            .hint_text("Search or enter an address")
            .horizontal_align(if focused || go {
                Align::Min
            } else {
                Align::Center
            })
            .vertical_align(Align::Center)
            .font(FontId::proportional(13.));
        let edit = ui.put(line, edit);
        art::field_name(&edit, "Address");
        // The text on show is not the one to edit, so a click selects all of
        // the address instead of placing the cursor.
        let open = rest.then(|| {
            ui.interact(area, key.with("open"), Sense::CLICK | Sense::DRAG)
                .on_hover_cursor(egui::CursorIcon::Text)
                .on_hover_text(&self.source)
        });
        if open.is_some_and(|r| r.clicked()) || (rest && edit.gained_focus()) {
            self.focus = true;
            ui.ctx().request_repaint();
        }
        if hint {
            let at = egui::pos2(line.right() + 12., area.center().y);
            hints::badge(ui.ctx(), at, "L");
        }
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
            let mut state = TextEdit::load_state(ui.ctx(), edit.id).unwrap_or_default();
            use egui::text::{CCursor, CCursorRange};
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(self.address.chars().count()),
            )));
            state.store(ui.ctx(), edit.id);
        }
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut submit = enter;
        if go {
            let side =
                Rect::from_center_size(area.right_center() - vec2(PILL / 2., 0.), vec2(TOOL, TOOL));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(side));
            submit |= tool(&mut ui, Icon::Right, None, c.fg, "Go to address").clicked();
        }
        if submit {
            self.settings_open = false;
            if let Some(view) = &self.view {
                view.user_opens();
            }
            self.navigate(search::destination(&self.address, engine));
        }
    }

    /// The page is one more stop for Tab and VoiceOver. After an agent has acted
    /// it has no keyboard, and a click is not the only way back.
    #[cfg(target_os = "macos")]
    fn enter(&mut self, ui: &mut Ui, area: Rect, id: u64) {
        let page = ui.interact(area, edit_id(id).with("page"), Sense::click());
        page.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Web page"));
        if page.gained_focus() || page.clicked() {
            #[cfg(test)]
            {
                self.entered += 1;
            }
            if let Some(view) = &self.view {
                view.enter();
            }
        }
    }

    /// Whether a page is there to be copied, marked or shared.
    fn live(&self) -> bool {
        self.ready && !self.source.is_empty() && !self.loading && !self.settings_open
    }

    fn annotate(&mut self, ui: &mut Ui, caption: bool) {
        let can_mark = self.live()
            && self.page != Page::Password
            && self.annotation.is_none()
            && self.capture.is_none()
            && self.pending.is_none()
            && self.running.is_none();
        ui.add_enabled_ui(can_mark, |ui| {
            let caption = caption.then_some("Annotate");
            if tool(ui, Icon::Pen, caption, colors().muted, "Annotate")
                .on_hover_text("Select part of this page and add a comment")
                .clicked()
                && let Some(view) = &self.view
            {
                self.serial += 1;
                self.capture = Some(self.serial);
                view.screenshot(self.serial);
            }
        });
    }

    /// A shortcut to the Edit menu, there only while a login can be chosen.
    #[cfg(target_os = "macos")]
    fn key_button(&mut self, ui: &mut Ui) {
        if let Some(view) = &self.view {
            self.fill.offered = self.fill.field && view.offers_logins();
        }
        if !(self.fill.offered && self.fill.field && self.live()) {
            return;
        }
        let Some(site) = self.site() else { return };
        let button =
            tool(ui, Icon::Key, None, colors().accent, "Choose a login").on_hover_text(format!(
                "Opens the Edit menu. Choose AutoFill, then Passwords, and a login for {site}."
            ));
        if button.clicked()
            && let Some(view) = &self.view
            && let Some(at) = webview::pixels(ui.ctx(), Some(button.rect))
        {
            view.choose_login(at);
        }
    }

    fn copy_link(&mut self, ui: &mut Ui) {
        ui.add_enabled_ui(self.live(), |ui| {
            let (icon, ink, name) = if ui.input(|i| i.time) < self.copied_until {
                (Icon::Check, colors().good, "Copied")
            } else {
                (Icon::Link, colors().muted, "Copy link")
            };
            if tool(ui, icon, None, ink, name)
                .on_hover_text("The current page address, including query and fragment")
                .clicked()
            {
                // Both webviews send validated HTTP(S) sources. The editable
                // address may already contain the user's next destination.
                ui.ctx().copy_text(self.source.clone());
                self.copied_until = ui.input(|i| i.time) + 1.2;
                ui.ctx().request_repaint_after(Duration::from_millis(1200));
            }
        });
    }

    /// The switches for ads and trackers.
    fn shield(&mut self, ui: &mut Ui, app: &mut App) {
        let blocking = &mut app.desk.blocking;
        let mut changed =
            preferences::setting_switch(ui, &mut blocking.on, "Block ads and trackers").changed();
        ui.label(label(
            "In all tabs, from the next page. Local addresses are never blocked.",
        ));
        let cover = blocking.cover(self.on_show());
        let (true, Some(site), Cover::Blocked | Cover::Allowed) = (self.ready, self.site(), cover)
        else {
            if changed {
                app.changed(ui.ctx());
            }
            return;
        };
        let mut here = cover == Cover::Blocked;
        if preferences::setting_switch(ui, &mut here, "On this site").changed() {
            changed = true;
            if here {
                blocking.allowed.remove(&site.to_string());
            } else {
                blocking.allowed.insert(site.to_string());
            }
            if let Some(view) = &self.view {
                view.blocking(blocking, &app.store.dir.join(webview::PROFILE));
                view.reload();
            }
        }
        let note = match self.view.as_ref().map(WebView::shield) {
            Some(Shield::Late) => "The list was not ready for this page. Reload to block.",
            Some(Shield::Failed) => "The list could not be used for all of this page.",
            _ => {
                "Turn this off if the site does not work. The page reloads and initd remembers the site."
            }
        };
        ui.label(label(format!("{site} · {note}")));
        if changed {
            app.changed(ui.ctx());
        }
    }

    fn settings(&mut self, ui: &mut Ui, app: &mut App, granted: bool) -> bool {
        let mut enabled = granted;
        let mut settings = ScrollArea::vertical()
            .id_salt("browser settings")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.settings_reset) {
            settings = settings.vertical_scroll_offset(0.);
        }
        settings.show(ui, |ui| {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(title("Browser settings"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Icon::Close
                            .button(ui, 26., false, "Close browser settings")
                            .clicked()
                        {
                            self.settings_open = false;
                        }
                    });
                });
                ui.add_space(4.);
                let closed = self.closed();
                let can_share = self.ready && self.annotation.is_none() && closed.is_none();
                ui.add_enabled_ui(can_share, |ui| {
                    preferences::setting_switch(ui, &mut enabled, "Agent").on_hover_text(
                        "Finish existing background work before changing agent access.",
                    );
                });
                ui.label(label(
                    "Share this tab before sending. Approve each action separately.",
                ));
                if closed.is_none() && self.page == Page::Filled {
                    ui.add_space(4.);
                    ui.label(label(
                        "This page has filled in a password by itself. Agents cannot use this page. The rest of the site is open to them.",
                    ).color(colors().warn));
                }
                if let (Some(reason), Some(site)) = (closed, self.site()) {
                    let gone = reason != Refusal::Password;
                    ui.add_space(4.);
                    let why = match reason {
                        Refusal::Unreadable => format!(
                            "initd could not read which sites had a password. Agents have no access to {site} until you let them in."
                        ),
                        _ => format!(
                            "A password was entered on {site}. Agents have no access to it in any tab or session."
                        ),
                    };
                    ui.label(label(why).color(colors().warn));
                    if !gone {
                        ui.label(label(
                            "This page still holds the password. Open another page or reload first.",
                        ));
                    }
                    if ui
                        .add_enabled(gone, egui::Button::new("Let agents in again"))
                        .clicked()
                    {
                        shared::let_in_again(&site);
                    }
                }
                ui.add_space(6.);
                ui.separator();
                ui.add_space(4.);
                self.shield(ui, app);
                ui.add_space(6.);
                ui.separator();
                ui.add_space(4.);
                if preferences::setting_switch(
                    ui,
                    &mut app.desk.session_cookies,
                    "Session-only cookies",
                )
                .changed()
                {
                    app.changed(ui.ctx());
                }
                ui.label(label(
                    "New tabs only. Temporary data clears when the last session-only tab closes.",
                ));
                if self.view.is_some() {
                    ui.label(label(if self.session_cookies {
                        "This tab · Session only"
                    } else {
                        "This tab · Keep cookies"
                    }));
                }
                ui.add_space(4.);
                ui.separator();
                ui.add_space(4.);
                ui.label(RichText::new("Search engine").family(bold()));
                ui.label(label("Address bar searches in all tabs."));
                let system = SearchEngine::System.resolved();
                ui.spacing_mut().item_spacing.y = 1.;
                for engine in SearchEngine::CHOICES {
                    let name = if engine == SearchEngine::System {
                        format!("System default · {}", system.name())
                    } else {
                        engine.name().to_owned()
                    };
                    let selected = app.desk.search_engine == engine;
                    if chrome::menu_choice(ui, &name, selected).clicked() && !selected {
                        app.desk.search_engine = engine;
                        app.changed(ui.ctx());
                    }
                }
                #[cfg(target_os = "macos")]
                clear::show(ui);
            });
        });
        enabled != granted
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        id: u64,
        native_parent: isize,
        app: &mut App,
        grant: &mut Option<Grant>,
        active_pane: bool,
    ) -> Option<Action> {
        let ctx = ui.ctx().clone();
        if self.view.is_none() && self.error.is_empty() && native_parent != 0 {
            self.session_cookies = app.desk.session_cookies;
            match WebView::new(
                native_parent,
                &app.store.dir.join(webview::PROFILE),
                ctx.clone(),
                self.session_cookies,
            ) {
                Ok(view) => {
                    view.blocking(&app.desk.blocking, &app.store.dir.join(webview::PROFILE));
                    self.view = Some(view);
                    if !self.address.is_empty() {
                        self.navigate(url(&self.address));
                    }
                }
                Err(e) => self.error = format!("{e:#}"),
            }
        }
        if let Some(view) = &self.view {
            view.blocking(&app.desk.blocking, &app.store.dir.join(webview::PROFILE));
        }
        if let Some(a) = self.events(&ctx, ctx.memory(|m| m.has_focus(edit_id(id)))) {
            return Some(a);
        }
        let granted = grant.as_ref().is_some_and(|g| g.tab == id);
        self.toolbar(ui, id, active_pane, app.desk.search_engine, granted);
        let editing = self.annotation.is_some();
        // The line stays clear of the page, which a native view paints over.
        let across = ui.max_rect().x_range();
        let y = ui.min_rect().bottom();
        ui.painter()
            .hline(across, y, Stroke::new(1_f32, colors().edge));
        // An empty page has the dots.
        if self.loading && !self.source.is_empty() {
            progress(ui, y, across);
        }
        let mut page = ui.available_rect_before_wrap();
        page.min.y = y + 2.;
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(page));
        content.set_clip_rect(page.intersect(ui.clip_rect()));
        let ui = &mut content;
        if self.settings_open
            && active_pane
            && ui.is_enabled()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.settings_open = false;
        }
        if self.settings_open {
            if !self.settings(ui, app, granted) {
                return None;
            }
            self.settings_open = false;
            *grant = None;
            if !granted {
                let session = app.desk.session().id.clone();
                match Bridge::new(&session, ctx.clone()) {
                    Ok(bridge) => {
                        *grant = Some(Grant {
                            tab: id,
                            session,
                            bridge,
                        })
                    }
                    Err(e) => self.error = e.to_string(),
                }
            }
            ctx.request_repaint();
            return None;
        }
        if !self.error.is_empty() || granted {
            ScrollArea::vertical()
                .id_salt("browser notices")
                .min_scrolled_height(24.)
                .max_height(ui.available_height())
                .show(ui, |ui| {
                    if !self.error.is_empty() {
                        ui.horizontal(|ui| {
                            if ui
                                .button(if self.ready { "Dismiss" } else { "Retry" })
                                .clicked()
                            {
                                if !self.ready {
                                    self.view = None;
                                }
                                self.error.clear();
                            }
                            ui.add(
                                egui::Label::new(label(&self.error).color(colors().warn))
                                    .truncate(),
                            )
                            .on_hover_text(&self.error);
                        });
                    }
                    if let Some(g) = grant
                        .as_ref()
                        .filter(|g| g.tab == id && !editing && self.capture.is_none())
                    {
                        if self.pending.is_none() && self.running.is_none() {
                            let origin = self.shared_page();
                            ui.add(
                                egui::Label::new(label(&origin).color(colors().good)).truncate(),
                            )
                            .on_hover_text(origin);
                            ui.add(
                                egui::Label::new(label(
                                    "Main chat · approval required for each action",
                                ))
                                .truncate(),
                            );
                        }
                        self.approvals(ui, g);
                    }
                });
        }
        if let Some(mark) = &mut self.annotation {
            match mark.show(ui, id) {
                Edit::Continue => {}
                Edit::Cancel => {
                    self.annotation = None;
                    self.picking = None;
                }
                Edit::Add => match mark.attach(app, &ctx, &self.source) {
                    Ok(()) => {
                        self.annotation = None;
                        self.picking = None;
                    }
                    Err(e) => self.error = e.to_string(),
                },
                Edit::Pick(p) => {
                    if let Some(v) = &self.view {
                        self.serial += 1;
                        self.picking = Some(self.serial);
                        v.execute(
                            self.serial,
                            &script(&self.source, json!({"action":"pick","x":p.x,"y":p.y})),
                        );
                    }
                }
            }
        } else {
            let r = ui.available_rect_before_wrap().intersect(ui.clip_rect());
            if !r.is_positive() {
                return None;
            }
            if self.source.is_empty() {
                let center = r.center();
                Icon::Globe.draw(ui.painter(), center - vec2(0., 22.), 28., colors().muted);
                if self.loading || !self.ready {
                    let (id, at) = (ui.id().with("page"), center + vec2(0., 38.));
                    dots::late(ui.painter(), id, at, dots::SIZE, Sign::Load);
                }
                let text = if self.loading {
                    "Loading page…"
                } else if self.ready {
                    "Search or enter an address"
                } else {
                    "Starting browser…"
                };
                let line = egui::Rect::from_center_size(center, vec2(r.width(), 20.));
                let text = egui::Label::new(label(text).size(14.));
                ui.put(line.translate(vec2(0., 14.)), text);
            } else {
                self.area = Some(r);
                #[cfg(target_os = "macos")]
                self.enter(ui, r, id);
            }
        }
        None
    }
}

#[cfg(test)]
impl Dock {
    pub(in crate::ui) fn loaded_browser(&mut self, source: &str) {
        let mut browser = Browser::new(source.into());
        browser.ready = true;
        browser.source = source.into();
        browser.page = Page::Clean;
        self.open = true;
        self.add(0, None, Kind::Browser(Box::new(browser)));
    }
    /// As if macOS had its list of logins in the Edit menu.
    #[cfg(target_os = "macos")]
    pub(in crate::ui) fn offer_logins(&mut self) {
        let pane = &mut self.panes[self.selected];
        let browser = pane.tabs[pane.active].browser().expect("no browser");
        browser.fill.offered = true;
    }
    #[cfg(target_os = "macos")]
    pub(in crate::ui) fn entered_page(&mut self) -> usize {
        let pane = &mut self.panes[self.selected];
        pane.tabs[pane.active]
            .browser()
            .expect("no browser")
            .entered
    }
    /// What the web view of the tab on show would have sent.
    pub(in crate::ui) fn browser_event(&mut self, ctx: &Context, event: Event) {
        let pane = &mut self.panes[self.selected];
        let browser = pane.tabs[pane.active].browser().expect("no browser");
        assert!(browser.event(ctx, event, false).is_none());
    }

    pub(in crate::ui) fn loading_browser(&mut self, source: &str) {
        let mut browser = Browser::new(source.into());
        (browser.ready, browser.loading) = (true, true);
        browser.source = source.into();
        self.open = true;
        self.add(0, None, Kind::Browser(Box::new(browser)));
    }
}
