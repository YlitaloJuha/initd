mod search;
use super::annotation::{Annotation, Edit};
use super::*;
use crate::browser_tools::{Action as Task, Request};
use crate::store::SearchEngine;
use crate::ui::webview::{Event, WebView};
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

pub(super) struct Browser {
    view: Option<WebView>,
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
    capture: Option<u64>,
    annotation: Option<Annotation>,
    picking: Option<u64>,
    pending: Option<Request>,
    running: Option<(u64, Request)>,
    serial: u64,
}
impl Browser {
    pub(super) fn new(address: String) -> Self {
        Self {
            view: None,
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
        if let Some((_, req)) = self.running.take() {
            req.reply(Err(
                "Page changed during the action. Inspect before retrying.".into(),
            ));
        }
    }
    fn reset_page(&mut self) {
        self.copied_until = 0.;
        self.cancel();
        self.capture = None;
        self.annotation = None;
        self.picking = None;
    }
    pub(super) fn finish(&mut self, ctx: &Context, visible: bool, granted: bool) {
        if !granted {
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
            match event {
                Event::Ready => self.ready = true,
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
                    self.respond(seq, unpack(result).map(|data| data.to_string()));
                }
                Event::Screenshot(seq, result) => {
                    self.respond(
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
        }
        None
    }
    fn respond(&mut self, seq: u64, result: Reply<String>) {
        if self.running.as_ref().is_some_and(|(id, _)| *id == seq)
            && let Some((_, req)) = self.running.take()
        {
            req.reply(result);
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
        if self.annotation.is_some() || self.capture.is_some() {
            req.reply(Err("The user is annotating this page.".into()));
            return;
        }
        let Some(view) = &self.view else {
            req.reply(Err("No browser".into()));
            return;
        };
        if let Task::Navigate { url: target } = &req.action {
            match url(target) {
                Ok(dest) => {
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
        self.serial += 1;
        if matches!(req.action, Task::Screenshot) {
            view.screenshot(self.serial);
        } else {
            view.execute(self.serial, &script(&self.source, json!(&req.action)));
        }
        self.running = Some((self.serial, req));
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
        if self.running.as_ref().is_some_and(|(_, r)| r.expired()) {
            self.running = None;
        }
        if self.running.is_some() {
            dots::line(ui, Sign::Work, label("Running approved browser action…"));
            ui.ctx().request_repaint_after(Duration::from_millis(500));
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
            self.navigate(search::destination(&self.address, engine));
        }
    }

    /// Whether a page is there to be copied, marked or shared.
    fn live(&self) -> bool {
        self.ready && !self.source.is_empty() && !self.loading && !self.settings_open
    }

    fn annotate(&mut self, ui: &mut Ui, caption: bool) {
        let can_mark = self.live()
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
                ui.add_enabled_ui(self.ready && self.annotation.is_none(), |ui| {
                    preferences::setting_switch(ui, &mut enabled, "Agent").on_hover_text(
                        "Finish existing background work before changing agent access.",
                    );
                });
                ui.label(label(
                    "Share this tab before sending. Approve each action separately.",
                ));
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
                    self.view = Some(view);
                    if !self.address.is_empty() {
                        self.navigate(url(&self.address));
                    }
                }
                Err(e) => self.error = format!("{e:#}"),
            }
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
        self.open = true;
        self.add(0, None, Kind::Browser(Box::new(browser)));
    }

    pub(in crate::ui) fn loading_browser(&mut self, source: &str) {
        let mut browser = Browser::new(source.into());
        (browser.ready, browser.loading) = (true, true);
        browser.source = source.into();
        self.open = true;
        self.add(0, None, Kind::Browser(Box::new(browser)));
    }
}
