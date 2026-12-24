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
            let scale = ctx.pixels_per_point();
            let rect = area
                .filter(|r| visible && r.width() > 4. && r.height() > 4.)
                .map(|r| {
                    [r.left(), r.top(), r.right(), r.bottom()].map(|n| (n * scale).round() as i32)
                });
            view.bounds(rect);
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
        if self.loading || self.annotation.is_some() || url(&self.source).is_err() {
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
            ui.label(label("Running approved browser action…"));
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
    fn navigation(&mut self, ui: &mut Ui, id: u64, active_pane: bool, engine: SearchEngine) {
        let c = colors();
        ui.horizontal(|ui| {
            ui.set_height(42.);
            ui.spacing_mut().item_spacing.x = 1.;
            if Icon::Back.button(ui, 26., false, "Back").clicked()
                && let Some(view) = &self.view
            {
                view.back();
            }
            if Icon::Right.button(ui, 26., false, "Forward").clicked()
                && let Some(view) = &self.view
            {
                view.forward();
            }
            if Icon::Refresh.button(ui, 26., false, "Reload").clicked()
                && let Some(view) = &self.view
            {
                view.reload();
            }
            ui.add_space(4.);
            let go = !self.address.trim().is_empty() && self.address != self.source;
            let focused = ui.memory(|m| m.has_focus(edit_id(id)));
            Frame::new()
                .outer_margin(egui::Margin::symmetric(0, 5))
                .inner_margin(egui::Margin {
                    left: 10,
                    right: if go { 3 } else { 10 },
                    top: 2,
                    bottom: 2,
                })
                .corner_radius(6)
                .fill(c.bar)
                .stroke(Stroke::new(1_f32, if focused { c.accent } else { c.edge }))
                .show(ui, |ui| {
                    let hint = active_pane
                        && hints::visible(ui.ctx())
                        && (cfg!(target_os = "macos") || !terminal::focused(ui.ctx()));
                    let width = ui.available_width()
                        - if go { 27. } else { 0. }
                        - if hint { 23. } else { 0. };
                    let edit = ui.add(
                        TextEdit::singleline(&mut self.address)
                            .id(edit_id(id))
                            .frame(false)
                            .margin(egui::Margin::ZERO)
                            .desired_width(width)
                            .hint_text("Search or enter an address")
                            .font(FontId::proportional(13.)),
                    );
                    art::field_name(&edit, "Address");
                    if hint {
                        // Keep the Go button's widget ID stable when Cmd/Ctrl is released.
                        hints::badge(ui.ctx(), edit.rect.right_center() + vec2(12., 0.), "L");
                        ui.add_space(23.);
                    }
                    if std::mem::take(&mut self.focus) {
                        edit.request_focus();
                        if let Some(mut state) = TextEdit::load_state(ui.ctx(), edit.id) {
                            use egui::text::{CCursor, CCursorRange};
                            state.cursor.set_char_range(Some(CCursorRange::two(
                                CCursor::new(0),
                                CCursor::new(self.address.chars().count()),
                            )));
                            state.store(ui.ctx(), edit.id);
                        }
                    }
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if enter
                        || (go
                            && Icon::Right
                                .button(ui, 26., false, "Go to address")
                                .clicked())
                    {
                        self.settings_open = false;
                        self.navigate(search::destination(&self.address, engine));
                    }
                });
        });
    }

    fn page_actions(&mut self, ui: &mut Ui, granted: bool) {
        let c = colors();
        let editing = self.annotation.is_some();
        let live = self.ready && !self.source.is_empty() && !self.loading;
        let can_mark = !self.settings_open
            && live
            && !editing
            && self.capture.is_none()
            && self.pending.is_none()
            && self.running.is_none();
        let font = FontId::proportional(12.5);
        ui.add_enabled_ui(can_mark, |ui| {
            let annotate = chrome::tinted(
                ui,
                Some((Icon::Pen, c.muted)),
                "Annotate",
                c.fg,
                false,
                font.clone(),
            );
            if annotate
                .on_hover_text("Select part of this page and add a comment")
                .clicked()
                && let Some(view) = &self.view
            {
                self.serial += 1;
                self.capture = Some(self.serial);
                view.screenshot(self.serial);
            }
        });
        ui.add_enabled_ui(live && !self.settings_open, |ui| {
            let copied = ui.input(|i| i.time) < self.copied_until;
            let (icon, caption, ink) = if copied {
                (Icon::Check, "Copied", c.good)
            } else {
                (Icon::Link, "Copy link", c.muted)
            };
            if chrome::tinted_reserved(
                ui,
                Some((icon, ink)),
                caption,
                ink,
                false,
                font,
                "Copy link",
            )
            .on_hover_text("Copy the current page address, including query and fragment")
            .clicked()
            {
                // Both webviews send validated HTTP(S) sources. The editable
                // address may already contain the user's next destination.
                ui.ctx().copy_text(self.source.clone());
                self.copied_until = ui.input(|i| i.time) + 1.2;
                ui.ctx().request_repaint_after(Duration::from_millis(1200));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ink = if granted || self.settings_open {
                c.accent
            } else {
                c.muted
            };
            if chrome::tinted(
                ui,
                Some((Icon::Adjustments, ink)),
                "Settings",
                ink,
                false,
                FontId::proportional(12.5),
            )
            .on_hover_text("Browser settings · Search, cookies and agent access")
            .clicked()
            {
                self.settings_open = !self.settings_open;
                self.settings_reset = self.settings_open;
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
            let profile = if cfg!(target_os = "macos") {
                "WebKit"
            } else {
                "WebView2"
            };
            self.session_cookies = app.desk.session_cookies;
            match WebView::new(
                native_parent,
                &app.store.dir.join(profile),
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
        self.navigation(ui, id, active_pane, app.desk.search_engine);
        let editing = self.annotation.is_some();

        // A native child view paints over egui. Reserve the action row before
        // measuring the page, including in short split panes.
        let mut page = ui.available_rect_before_wrap();
        let mut footer = page;
        footer.min.y = (footer.max.y - 36.).max(page.min.y);
        page.max.y = (footer.min.y - 3.).max(page.min.y);
        let mut controls = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(footer.shrink2(vec2(3., 0.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        controls.set_clip_rect(footer.intersect(ui.clip_rect()));
        self.page_actions(&mut controls, granted);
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
        if self.loading || !self.error.is_empty() || granted {
            ScrollArea::vertical()
                .id_salt("browser notices")
                .min_scrolled_height(24.)
                .max_height(ui.available_height())
                .show(ui, |ui| {
                    if self.loading {
                        ui.add(
                            egui::ProgressBar::new(0.65)
                                .desired_height(2.)
                                .animate(true),
                        );
                    }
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
            ui.painter().rect_filled(r, 6., colors().bar);
            ui.painter().rect_stroke(
                r,
                6.,
                Stroke::new(1_f32, colors().edge),
                egui::StrokeKind::Inside,
            );
            if self.source.is_empty() {
                let center = r.center();
                Icon::Globe.draw(ui.painter(), center - vec2(0., 22.), 28., colors().muted);
                ui.painter().text(
                    center + vec2(0., 14.),
                    egui::Align2::CENTER_CENTER,
                    if self.loading {
                        "Loading page…"
                    } else if self.ready {
                        "Search or enter an address"
                    } else {
                        "Starting browser…"
                    },
                    FontId::proportional(14.),
                    colors().muted,
                );
            } else {
                self.area = Some(r.shrink(1.));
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
}
