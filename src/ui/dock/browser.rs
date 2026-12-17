use super::annotation::{Annotation, Edit};
use super::*;
use crate::browser_tools::{Action as Task, Request};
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
        let host = v.split('/').next().unwrap_or("").to_ascii_lowercase();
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

pub(super) struct Browser {
    view: Option<WebView>,
    address: String,
    source: String,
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
            focus: address.is_empty(),
            address,
            source: String::new(),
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
                    self.reset_page();
                    if !editing_address {
                        self.address = s.clone();
                    }
                    self.source = s;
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
    fn navigate(&mut self) {
        match url(&self.address) {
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
                    self.address = dest;
                    self.navigate();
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
            .corner_radius(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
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
                let site = Url::parse(&self.source)
                    .map(|p| p.origin().ascii_serialization())
                    .unwrap_or("New tab".into());
                ui.add(egui::Label::new(label(site)).truncate());
                ScrollArea::vertical().max_height(66.).show(ui, |ui| {
                    ui.add(egui::Label::new(action).wrap());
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
            match WebView::new(native_parent, &app.store.dir.join(profile), ctx.clone()) {
                Ok(view) => {
                    self.view = Some(view);
                    if !self.address.is_empty() {
                        self.navigate();
                    }
                }
                Err(e) => self.error = format!("{e:#}"),
            }
        }
        if let Some(a) = self.events(&ctx, ctx.memory(|m| m.has_focus(edit_id(id)))) {
            return Some(a);
        }
        let granted = grant.as_ref().is_some_and(|g| g.tab == id);
        let editing = self.annotation.is_some();
        Frame::new().inner_margin(5).show(ui, |ui| {
            let toggle = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.;
                    if Icon::Back.button(ui, 23., false, "Back").clicked()
                        && let Some(view) = &self.view
                    {
                        view.back();
                    }
                    if Icon::Right.button(ui, 23., false, "Forward").clicked()
                        && let Some(view) = &self.view
                    {
                        view.forward();
                    }
                    if Icon::Refresh.button(ui, 23., false, "Reload").clicked()
                        && let Some(view) = &self.view
                    {
                        view.reload();
                    }
                    let room = ui.available_width();
                    let edit = ui.add_sized(
                        [(room - 122.).max(60.), 25.],
                        TextEdit::singleline(&mut self.address)
                            .id(edit_id(id))
                            .hint_text("Enter a URL")
                            .font(FontId::proportional(13.)),
                    );
                    if active_pane
                        && hints::visible(&ctx)
                        && (cfg!(target_os = "macos") || !terminal::focused(&ctx))
                    {
                        hints::badge(&ctx, edit.rect.right_center() - vec2(13., 0.), "L");
                    }
                    if self.focus {
                        self.focus = false;
                        edit.request_focus();
                        if let Some(mut state) = TextEdit::load_state(&ctx, edit.id) {
                            use egui::text::{CCursor, CCursorRange};
                            state.cursor.set_char_range(Some(CCursorRange::two(
                                CCursor::new(0),
                                CCursor::new(self.address.chars().count()),
                            )));
                            state.store(&ctx, edit.id);
                        }
                    }
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if Icon::Right
                        .button(ui, 23., false, "Go to address")
                        .clicked()
                        || enter
                    {
                        self.navigate();
                    }
                    let can_mark = self.ready
                        && !self.source.is_empty()
                        && !self.loading
                        && !editing
                        && self.capture.is_none()
                        && self.pending.is_none()
                        && self.running.is_none();
                    ui.add_enabled_ui(can_mark, |ui| {
                        if Icon::Pen
                            .button(ui, 25., editing, "Annotate page")
                            .clicked()
                            && let Some(view) = &self.view
                        {
                            self.serial += 1;
                            self.capture = Some(self.serial);
                            view.screenshot(self.serial);
                        }
                    });
                    let caption = if granted { "Agent on" } else { "Agent off" };
                    ui.add_enabled(
                        self.ready && !editing,
                        Button::new(caption).selected(granted),
                    )
                    .on_hover_text(concat!(
                        "Share this tab with the main chat. Approve each action separately.\n",
                        "Enable before sending a prompt. Finish existing background work first."
                    ))
                    .clicked()
                })
                .inner;
            if toggle {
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
            }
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
                        .small_button(if self.ready { "Dismiss" } else { "Retry" })
                        .clicked()
                    {
                        if !self.ready {
                            self.view = None;
                        }
                        self.error.clear();
                    }
                    ui.add(egui::Label::new(label(&self.error).color(colors().warn)).truncate())
                        .on_hover_text(&self.error);
                });
            }
            if let Some(g) = grant
                .as_ref()
                .filter(|g| g.tab == id && !editing && self.capture.is_none())
            {
                if self.pending.is_none() && self.running.is_none() {
                    let tip =
                        label("Main chat · approval required for each action").color(colors().good);
                    ui.add(egui::Label::new(tip).truncate());
                }
                self.approvals(ui, g);
            }
        });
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
            if self.source.is_empty() {
                let center = r.center();
                Icon::Globe.draw(ui.painter(), center - vec2(0., 22.), 28., colors().muted);
                ui.painter().text(
                    center + vec2(0., 14.),
                    egui::Align2::CENTER_CENTER,
                    if self.ready {
                        "Enter a website or localhost address"
                    } else {
                        "Starting browser…"
                    },
                    FontId::proportional(14.),
                    colors().muted,
                );
            }
            self.area = Some(r);
        }
        None
    }
}
