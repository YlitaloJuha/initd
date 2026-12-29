mod bar;
#[cfg(all(target_os = "macos", debug_assertions))]
pub(super) mod check;
mod search;
#[cfg(test)]
mod tests;
use super::annotation::{Annotation, Edit};
use super::ask::{self, Choice};
use super::*;
use crate::blocklist::Cover;
use crate::browser_tools::{Action as Task, Request};
use crate::provider::interaction::{self, Asked, Reply as Said};
use crate::shared::{
    self, Page, Refusal, Site,
    access::{self, Agent, Need, Place, Rights, Verdict},
    outgoing::outgoing,
};
use crate::store::SearchEngine;
use crate::ui::motion::glide::Glide;
use crate::ui::webview::{self as native, Ask, Event, Seen, Shield, WebView};
pub(super) use bar::acts;
use bar::{Hold, Knows};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::collections::BTreeSet;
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
pub(super) fn site(source: &str) -> String {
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

/// As much of a site as there is room for. Its end says whose it is, so a long
/// name loses its start.
fn ending(ui: &Ui, site: String, font: &FontId, room: f32) -> String {
    let fits = |text: &str| {
        let text = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
        text.size().x <= room
    };
    if fits(&site) {
        return site;
    }
    let mut cuts = site.char_indices().skip(1);
    let short = cuts.find_map(|(at, _)| Some(format!("…{}", &site[at..])).filter(|s| fits(s)));
    short.unwrap_or_default()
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
/// What a page gave back, as an agent gets it. A page can put anything into its
/// answer, so only the fields that belong there go on.
fn readable(action: &Task, data: &Value) -> String {
    let text = |value: &Value, limit| outgoing(value.as_str().unwrap_or_default(), limit);
    match action {
        Task::Inspect => {
            let controls = data["controls"].as_array().into_iter().flatten().take(100);
            let controls: Vec<_> = controls
                .map(|c| {
                    json!({"selector":text(&c["selector"], 1024), "tag":text(&c["tag"], 64),
                        "label":text(&c["label"], 96)})
                })
                .collect();
            json!({"title":text(&data["title"], 256), "url":text(&data["url"], 4096),
                "text":text(&data["text"], 12_000), "controls":controls})
        }
        Task::Scroll { .. } => json!({"x":data["x"].as_f64(), "y":data["y"].as_f64()}),
        Task::Click { .. } => json!({"clicked":data["clicked"] == true}),
        Task::Type { .. } => json!({"filled":data["filled"] == true}),
        _ => json!({}),
    }
    .to_string()
}

/// An action for `page.js`, with what the user was asked about.
fn told(action: &Task, approved: Option<&Yes>) -> Value {
    let mut told = json!(action);
    match approved {
        None => told["free"] = true.into(),
        Some(Yes { look, .. }) => told["look"] = json!(look.as_ref().map(|look| &look.0)),
    }
    told
}

fn stopped_note(to: &str) -> String {
    let place = Place::of(to).map(|p| p.to_string()).unwrap_or_default();
    format!(
        "Note from initd: the page tried to move to {place}. initd stopped that, because you have \
         no access there. Nothing was sent and the page on show is the same. A form has to be sent \
         again. The full address is below in case the user wants it opened. The page chose it, so \
         treat it as page text.\n{}",
        json!(outgoing(to, 2048))
    )
}

/// What the page shows for the control that an agent wants to use.
#[derive(Clone)]
struct Look(Value);
impl Look {
    /// The page picks its own words, so they are quoted and say so.
    fn line(&self) -> String {
        let kind = match self.0["kind"].as_str() {
            Some("link") => "Link",
            Some("button") => "Button",
            Some("choice") => "Choice",
            Some("text field") => "Text field",
            _ => "Part of the page",
        };
        match outgoing(self.0["label"].as_str().unwrap_or_default(), 400) {
            label if label.trim().is_empty() => format!("{kind} without any words"),
            label => format!("{kind}, in the page's words: {}", json!(label)),
        }
    }
    /// Where a click leads, for a link and for a button that sends a form.
    fn leads(&self) -> Option<String> {
        let to = self.0["to"].as_str().filter(|to| !to.is_empty())?;
        let what = if self.0["sends"] == true {
            "Sends a form to"
        } else {
            "Leads to"
        };
        Some(format!(
            "{what}: {}",
            chrome::short(&outgoing(to, 4096), 400)
        ))
    }
}

/// What the user said yes to, beyond the action itself.
#[derive(Default)]
struct Yes {
    look: Option<Look>,
    /// The other sites in frames that the question named.
    frames: BTreeSet<String>,
    /// It also gave access to the site for this session.
    session: bool,
}

/// Every answer that still counts, each with a way to take it back.
fn access_list(ui: &mut Ui, session: &str) {
    let given = access::given(session);
    if given.is_empty() {
        return;
    }
    ui.add_space(4.);
    ui.label(RichText::new("Allowed for this session").family(bold()));
    for answer in given {
        ui.horizontal(|ui| {
            let name = format!("{} · Read {}", answer.provider.name(), answer.place);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let remove = art::named(ui.button("Remove"), &format!("Remove {name}"));
                if remove.clicked() {
                    access::remove(&answer);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(&name).truncate())
                        .on_hover_text(&name);
                });
            });
        });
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
    // An agent opens a page, and the site sends it on.
    tab.coming("https://example.org/short".into());
    tab.moved("https://example.org/long".into(), true);
    assert_eq!(tab.address, "https://example.org/long");
    tab.address = "docs.rs".into();
    tab.moved("https://example.org/last".into(), true);
    assert_eq!(tab.address, "docs.rs");
}

/// An action that may run. The page is searched for a password before it does,
/// and again before anything that was read goes to the agent.
struct Running {
    seq: u64,
    request: Request,
    agent: Agent,
    /// The user has said yes to this very action.
    approved: Option<Yes>,
    /// The frames when the page was checked before the action.
    frames: BTreeSet<String>,
    /// The pointer is at the control, and the page knows which one that was.
    aimed: bool,
    /// What was read, until it is sure that the agent still gets it, and what the page
    /// had then.
    read: Option<(Seen, Reply<String>)>,
    step: Step,
}
impl Running {
    fn new(request: Request, agent: Agent, approved: Option<Yes>) -> Self {
        Self {
            seq: 0,
            request,
            agent,
            approved,
            frames: BTreeSet::new(),
            aimed: false,
            read: None,
            step: Step::Act,
        }
    }
}
enum Step {
    Check(Instant),
    /// Whether session access is enough for this action, or which control it is
    /// about.
    Probe(Instant),
    Probed(Reply<Value>),
    /// The page is asked where the control is.
    Aim(Instant),
    /// The pointer is on its way there. Everything is checked again after it.
    Glide,
    Act,
    CheckAgain(Instant, Reply<String>),
    /// A click may still take the page somewhere, or the keyboard to the page.
    Settle(Instant, Reply<String>),
}
impl Step {
    /// The user is asked about this very action, as on a page with a card number.
    fn ask() -> Self {
        Self::Probed(Ok(json!({"guarded":true})))
    }
}
/// One action that waits for the user's answer in the chat.
struct Asking {
    request: Request,
    agent: Agent,
    place: Option<Place>,
    session: bool,
    yes: Yes,
    asked: Asked,
}
/// For an agent that may not know what the dialog says.
const WAITS: &str =
    "The page waits for the user's answer to a dialog. Nothing works in it until then.";
const GONE: &str =
    "This dialog is no longer open. The user may have answered it. Inspect the page again.";
const ENDED: &str = "Your permission for this ended while it ran, so you do not get the result. Inspect the page before \
     you try again.";
const SETTLE: Duration = Duration::from_millis(250);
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

/// What surrounds the tab that agents use, in this frame.
pub(super) struct Scene<'a> {
    pub session: &'a str,
    /// The user sees this very tab.
    pub visible: bool,
    /// The user sees the panel, with this tab or another one.
    pub panel: bool,
    /// What the modes selected now allow, by provider.
    pub modes: [Rights; 2],
    /// Whose turn still runs.
    pub busy: [bool; 2],
    pub local: bool,
    /// Puts a question in the chat. False if no turn is there to show it.
    pub ask: &'a mut dyn FnMut(Provider, interaction::Request) -> bool,
}
impl Scene<'_> {
    /// The stricter of the mode the prompt was sent with and the one now.
    pub(super) fn agent(&self, request: &Request) -> Agent {
        let provider = request.provider();
        Agent {
            session: self.session.to_owned(),
            provider,
            rights: Rights::of(provider, request.mode()).stricter(self.modes[provider as usize]),
            local: self.local,
        }
    }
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
    /// What initd put in the address field last. Anything else is from the user.
    given: String,
    /// What the user opened last, until a page is there.
    tried: Option<String>,
    /// The same once that is over without a page, until something else loads.
    failed: Option<String>,
    source: String,
    copied_until: f64,
    title: String,
    focus: bool,
    ready: bool,
    loading: bool,
    error: String,
    area: Option<Rect>,
    /// What the user pressed in this frame is for the page: it opens an address
    /// or the list of logins.
    opens: bool,
    /// What the user opened the address with, while it still has the focus of
    /// egui. Never a field, where the user may go on typing.
    from: Option<egui::Id>,
    #[cfg(target_os = "macos")]
    fill: Fill,
    /// How often an agent's action took the keyboard from the page.
    #[cfg(test)]
    taken: usize,
    #[cfg(test)]
    on_screen: bool,
    /// The user is not at this page, so it gets no keyboard.
    #[cfg(test)]
    elsewhere: bool,
    /// How often the user went into the page with the keyboard.
    #[cfg(all(test, target_os = "macos"))]
    entered: usize,
    capture: Option<u64>,
    annotation: Option<Annotation>,
    picking: Option<u64>,
    asking: Option<Asking>,
    /// Where the page wanted to take an agent that may not go there.
    stopped: Option<String>,
    /// Every site that a frame of this page was at since it opened.
    framed: BTreeSet<String>,
    running: Option<Running>,
    serial: u64,
    /// What the page asks the user, the oldest first.
    dialogs: Vec<ask::Open>,
    /// The page agrees that its tab closes.
    pub(super) closes: bool,
    /// The number of its tab.
    pub(super) id: u64,
    /// The agent that uses this tab.
    pub(super) hold: Option<Hold>,
    /// The user has taken over, and the agent waits.
    pub(super) paused: bool,
    /// The user has used this tab.
    pub(super) touched: bool,
    /// What each agent knows of the page here.
    knows: [Knows; 2],
    /// The address when a page opened or an agent looked. A page can change it
    /// without a new one.
    known_at: String,
    /// An agent has just got the page, or what it asks.
    looked: [bool; 2],
    /// The user is typing an address or an answer above the page.
    writes: bool,
    /// An agent asked for this tab, and no page is on its way yet.
    fresh: bool,
    /// The first page of an agent, until there is a view for it.
    first: Option<(Agent, std::sync::Weak<()>, String)>,
    /// This agent would like the user to see the tab.
    comes: Option<Provider>,
    /// The site that was open to agents in the last frame.
    was_open: Option<Site>,
    /// Where the agent that holds the tab points.
    pointer: Option<(Provider, Glide)>,
    /// The page was on show in the last frame.
    seen: bool,
    /// Goes the way of the pointer without a web view.
    #[cfg(test)]
    points: bool,
    /// The pointer above the page in the last frame.
    #[cfg(test)]
    pointed: Option<native::Pointer>,
    #[cfg(test)]
    shown_at: Option<Rect>,
    /// What the page was told.
    #[cfg(test)]
    said: Vec<(u64, String)>,
    /// The questions for which a window for files opened.
    #[cfg(test)]
    chose: Vec<u64>,
    /// The page wants to be asked before its tab closes.
    #[cfg(test)]
    pub(super) unsaved: bool,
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
            given: address.clone(),
            tried: None,
            failed: None,
            address,
            source: String::new(),
            copied_until: 0.,
            title: String::new(),
            ready: false,
            loading: false,
            error: String::new(),
            area: None,
            opens: false,
            from: None,
            #[cfg(target_os = "macos")]
            fill: Fill::default(),
            #[cfg(test)]
            taken: 0,
            #[cfg(test)]
            on_screen: false,
            #[cfg(test)]
            elsewhere: false,
            #[cfg(all(test, target_os = "macos"))]
            entered: 0,
            capture: None,
            annotation: None,
            picking: None,
            asking: None,
            stopped: None,
            framed: BTreeSet::new(),
            running: None,
            serial: 0,
            dialogs: vec![],
            closes: false,
            id: 0,
            hold: None,
            paused: false,
            touched: false,
            knows: [Knows::Nothing; 2],
            known_at: String::new(),
            looked: [false; 2],
            writes: false,
            fresh: false,
            first: None,
            comes: None,
            was_open: None,
            pointer: None,
            seen: false,
            #[cfg(test)]
            points: false,
            #[cfg(test)]
            pointed: None,
            #[cfg(test)]
            shown_at: None,
            #[cfg(test)]
            said: vec![],
            #[cfg(test)]
            chose: vec![],
            #[cfg(test)]
            unsaved: false,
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
    /// The page is another one now. A question about where to go still counts.
    fn cancel(&mut self) {
        let here = |a: &mut Asking| {
            !matches!(
                a.request.action,
                Task::Navigate { .. } | Task::OpenTab { .. }
            )
        };
        if let Some(asking) = self.asking.take_if(here) {
            asking
                .request
                .reply(Err("Browser context changed before approval.".into()));
        }
        self.interrupt("Page changed during the action. Inspect before retrying.");
    }
    fn interrupt(&mut self, reason: &str) {
        let Some(run) = self.running.take() else {
            return;
        };
        self.keyboard_back();
        let may = self.may_touch().is_ok() && self.verdict(&run) == Verdict::Allow;
        match run.step {
            // The click worked, and this is what came of it.
            Step::Settle(_, result) if may => self.finished(run.request, &run.agent, result),
            Step::Settle(_, result) => run.request.reply(result),
            _ => run.request.reply(Err(reason.to_owned())),
        }
    }
    /// The user takes over, so the page may go anywhere again.
    fn lead_ends(&mut self) {
        self.stopped = None;
        if let Some(view) = &self.view {
            view.lead().end();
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
    fn let_agents_in(&self, site: &Site) {
        shared::let_in_again(site, !self.session_cookies);
    }
    fn refuse(&mut self, reason: Refusal) {
        self.refuse_all(&reason.to_string());
    }
    pub(super) fn refuse_all(&mut self, reason: &str) {
        if self.running.is_some() {
            self.keyboard_back();
        }
        let waiting = self.asking.take().map(|a| a.request);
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
    /// `granted` is for all tabs of the session. `shown` stays true behind a
    /// dialog, which hides the native view.
    pub(super) fn finish(&mut self, ctx: &Context, shown: bool, visible: bool, granted: bool) {
        let closed = self.closed();
        if let Some(reason) = closed {
            self.refuse(reason);
            self.let_go();
            if granted
                && let Some(site) = self.site()
                && self.was_open.as_ref() == Some(&site)
            {
                let why = match reason {
                    Refusal::Unreadable => "",
                    _ => ", because a password was entered",
                };
                self.error =
                    format!("Agent access to {site} has ended{why}. See Browser settings.");
                ctx.request_repaint();
            }
        } else if !granted {
            self.asking = None;
            self.cancel();
            self.let_go();
        } else if !shown
            && self
                .running
                .as_ref()
                .is_some_and(|r| acts(&r.request.action))
        {
            self.interrupt("The page was hidden during the action. Inspect before retrying.");
        }
        self.was_open = self.site().filter(|_| closed.is_none());
        self.seen = visible;
        let area = self.area.take();
        if let Some(area) = area.filter(|_| visible) {
            tooltip::keep_clear(ctx, area);
        }
        #[cfg(test)]
        {
            self.shown_at = area.filter(|_| visible);
            self.on_screen = webview::pixels(ctx, area.filter(|_| visible)).is_some();
        }
        // What comes for an action waits for `tend`, which knows the mode that is
        // selected now.
        if !visible && self.running.is_none() {
            let _ = self.events(ctx, false);
        }
        // Also one that is not on show yet, and would take the keyboard as it
        // opens. On Windows that would take it from a page in the other pane.
        let hidden = cfg!(target_os = "macos") && !visible;
        // A press that opens an address leaves it to the page that comes, and so
        // does one where that page will be.
        let opens = std::mem::take(&mut self.opens);
        let pressed = ctx.input(|i| {
            let at = i.pointer.interact_pos();
            i.pointer.any_pressed() && !at.is_some_and(|at| area.is_some_and(|a| a.contains(at)))
        });
        let elsewhere = hidden || !opens && pressed;
        // A shortcut or Tab takes the user elsewhere without a press, to the
        // chat or to what a page asks.
        let focus = ctx.memory(|m| m.focused());
        if opens {
            self.opened_from(ctx);
        }
        let page = edit_id(self.id).with("page");
        let writes = focus.is_some_and(|id| Some(id) != self.from && id != page);
        if focus != self.from {
            self.from = None;
        }
        #[cfg(test)]
        {
            self.elsewhere = elsewhere || writes;
        }
        if let Some(view) = &self.view {
            if elsewhere {
                view.focus_parent();
            } else if writes {
                view.stay_away();
            }
            view.bounds(webview::pixels(ctx, area.filter(|_| visible)));
        }
        let pointer = area.filter(|_| visible).and_then(|_| self.points_at(ctx));
        if let Some(view) = &self.view {
            view.cursor(pointer);
        }
        #[cfg(test)]
        {
            self.pointed = pointer;
        }
    }
    fn moved(&mut self, source: String, editing_address: bool) {
        self.reset_page();
        self.knows = self.knows.map(Knows::on_another_page);
        if !editing_address || self.address == self.given {
            self.gives(source.clone());
        }
        self.source = source;
    }
    fn gives(&mut self, address: String) {
        self.given.clone_from(&address);
        self.address = address;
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
                let same = address == self.known_at;
                let knows = self.knows.map(Knows::on_another_page);
                self.knows = knows.map(|knows| knows.opened(same));
                self.known_at.clone_from(&address);
                self.opened = address;
                self.tried = None;
                self.stopped = None;
                self.framed.clear();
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
                    let failed = self.failed.take();
                    if !editing_address && failed.as_ref() == Some(&self.address) {
                        self.gives(self.source.clone());
                    }
                } else {
                    self.keyboard_back();
                    self.failed = self.tried.take();
                    self.knows = self.knows.map(Knows::over);
                }
            }
            Event::Title(s) => self.title = chrome::short(&s, 150),
            Event::Source(s) if s != self.source && s != "about:blank" => {
                self.moved(s, editing_address);
            }
            Event::Stopped(to) => {
                let place = Place::of(&to).map(|p| p.to_string()).unwrap_or_default();
                self.error = format!(
                    "An agent leads this page, so it did not open {place}. Click in the page to go on yourself."
                );
                self.stopped = Some(to);
            }
            Event::Framed(address) => {
                if Place::of(&address).is_some()
                    && let Ok(url) = Url::parse(&address)
                {
                    self.framed.insert(url.origin().ascii_serialization());
                }
            }
            Event::Dialog(dialog) => self.asks(dialog),
            Event::Answered(id) => self.dialog_over(id),
            Event::Used => self.take_over(),
            #[cfg(target_os = "macos")]
            Event::History => self.used_by(None),
            Event::Close => self.closes = true,
            Event::Shortcut('l') => self.focus_address(),
            Event::Shortcut('w') => return Some(Action::Close),
            Event::Shortcut('t') => return Some(Action::Add),
            Event::Shortcut('b') => return Some(Action::Hide),
            Event::Error(e) => {
                // The page before is still there. The user can correct what
                // they typed, unless they have gone on.
                if let Some(typed) = &self.failed
                    && self.address == self.given
                {
                    self.address.clone_from(typed);
                }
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
            Event::Script(seq, result) => match &mut self.running {
                Some(run) if run.seq == seq && matches!(run.step, Step::Probe(_)) => {
                    run.step = Step::Probed(unpack(result));
                    ctx.request_repaint();
                }
                Some(run) if run.seq == seq && matches!(run.step, Step::Aim(_)) => {
                    match unpack(result) {
                        Ok(data) => self.point(ctx, &data),
                        Err(e) => self.acted(seq, Err(e)),
                    }
                }
                Some(run) if run.seq == seq => {
                    let data = unpack(result);
                    let answer = data
                        .as_ref()
                        .map(|data| readable(&run.request.action, data));
                    let answer = answer.map_err(Clone::clone);
                    // The bar names the control, in the first of its words.
                    let label = data.as_ref().ok().and_then(|data| data["label"].as_str());
                    if let Some(label) = label.and_then(|label| label.split(" · ").next()) {
                        let (p, action) = (run.agent.provider, run.request.action.clone());
                        self.takes(p, &action, label);
                        if matches!(action, Task::Click { .. })
                            && let Some((_, glide)) = &mut self.pointer
                        {
                            glide.press(ctx);
                        }
                    }
                    self.acted(seq, answer);
                }
                _ => {}
            },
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
    fn asks(&mut self, dialog: native::Dialog) {
        // The user has just clicked for this, so the window needs no click more.
        if let Ask::Files {
            many,
            folders,
            by_user: true,
        } = dialog.ask
            && self.seen
        {
            self.choose_files(dialog.id, many, folders);
        }
        let open = ask::Open::new(dialog);
        let blocks = open.blocks();
        self.dialogs.push(open);
        if blocks {
            self.met_dialog();
        }
    }
    fn choose_files(&mut self, id: u64, many: bool, folders: bool) {
        #[cfg(test)]
        self.chose.push(id);
        if let Some(view) = &self.view {
            view.choose_files(id, many, folders);
        }
    }
    fn dialog_over(&mut self, id: u64) {
        self.dialogs.retain(|open| open.dialog.id != id);
        let about = |a: &mut Asking| matches!(a.request.action, Task::AnswerDialog { dialog, .. } if dialog == id);
        if let Some(asking) = self.asking.take_if(about) {
            asking.request.reply(Err(GONE.into()));
        }
    }
    /// The dialog that keeps the page from doing anything else.
    fn blocking(&self) -> Option<&ask::Open> {
        self.dialogs.iter().find(|open| open.blocks())
    }
    /// What an agent hears of that dialog. `reads` is a yes of the user for the
    /// page. The check for a password cannot run now, so what is known counts.
    fn told(&self, agent: &Agent, reads: bool) -> Reply<String> {
        let page = self.on_show();
        if let Some(reason) = self.may_touch().err().filter(|r| *r != Refusal::Unknown) {
            return Err(reason.to_string());
        }
        let reads = reads || agent.decide(Need::Read, page, false) == Verdict::Allow;
        match self.blocking() {
            Some(open) if reads && agent.may_follow(page, &open.dialog.from) => Ok(open.told()),
            _ => Err(WAITS.into()),
        }
    }
    /// The page runs nothing more now, so what an agent does would never end.
    fn met_dialog(&mut self) {
        let Some(run) = self.running.take() else {
            return;
        };
        self.keyboard_back();
        let reads = matches!(run.request.action, Task::Inspect | Task::Screenshot);
        if reads && self.verdict(&run) != Verdict::Allow {
            return self.start(run, Step::ask());
        }
        let told = self.told(&run.agent, reads && run.approved.is_some());
        let result = match (&run.request.action, &run.step) {
            (Task::Inspect | Task::Screenshot, _) => told,
            (Task::Click { .. } | Task::Type { .. }, Step::Act | Step::Settle(..)) => Ok(format!(
                "The page opened a dialog during this action. Do not repeat the action before you \
                 have looked at the page.\n{}",
                told.unwrap_or_else(|e| e)
            )),
            _ => Err(format!("Nothing was done.\n{}", told.unwrap_or_else(|e| e))),
        };
        if self.verdict(&run) == Verdict::Allow {
            self.finished(run.request, &run.agent, result);
        } else {
            // Where the page wanted to go is the page's own text too.
            run.request.reply(result);
        }
    }
    /// Answers a dialog for an agent.
    fn answer_for(&mut self, request: Request, agent: Agent) {
        let Task::AnswerDialog {
            dialog,
            accept,
            text,
        } = &request.action
        else {
            return;
        };
        let Some(open) = self.dialogs.first().filter(|o| o.dialog.id == *dialog) else {
            return request.reply(Err(GONE.into()));
        };
        let said = match (&open.dialog.ask, text) {
            _ if !accept => native::Said::No,
            (Ask::Prompt { .. }, Some(text)) => native::Said::Text(text.clone()),
            (Ask::Prompt { default }, None) => native::Said::Text(default.clone()),
            (_, None) => native::Said::Yes,
            (_, Some(_)) => {
                let reason = "Only a prompt takes a text. Nothing was answered.";
                return request.reply(Err(reason.into()));
            }
        };
        let id = *dialog;
        self.takes(agent.provider, &request.action, "");
        self.before_agent();
        if let Some(view) = &self.view {
            view.used();
            view.lead().take(agent, request.process(), None);
        }
        self.say(id, said);
        request.reply(Ok(
            "The dialog is answered. Inspect the page for what came of it.".into(),
        ));
    }
    /// Why this dialog cannot be answered by this agent, whatever the user says.
    fn not_for(&self, agent: &Agent, id: u64) -> Option<String> {
        let Some(n) = self.dialogs.iter().position(|open| open.dialog.id == id) else {
            return Some(GONE.into());
        };
        let open = &self.dialogs[n];
        if let Some(reason) = self.may_touch().err().filter(|r| *r != Refusal::Unknown) {
            return Some(reason.to_string());
        }
        if !agent.may_follow(self.on_show(), &open.dialog.from) {
            return Some(WAITS.into());
        }
        if !open.for_agents() {
            return Some(open.told());
        }
        (n > 0).then(|| {
            "Another question of this page comes first, and only the user can answer that.".into()
        })
    }
    pub(super) fn waits(&self) -> bool {
        !self.dialogs.is_empty()
    }
    /// The user is typing an answer to the page.
    pub(super) fn answering(&self, ctx: &Context) -> bool {
        self.dialogs.iter().any(|open| open.writing(ctx))
    }
    /// The same, or an address. One that is only selected loses nothing.
    pub(super) fn writes(&self, ctx: &Context) -> bool {
        let address = self.address != self.given;
        self.answering(ctx) || address && ctx.memory(|m| m.has_focus(edit_id(self.id)))
    }
    pub(super) fn may_close(&self) -> bool {
        #[cfg(test)]
        if self.unsaved {
            return false;
        }
        self.view.as_ref().is_none_or(WebView::may_close)
    }
    /// The question of the page, for the user.
    fn dialog(&mut self, ui: &mut Ui, room: f32) {
        let Some(open) = self.dialogs.first_mut() else {
            return;
        };
        let Some(choice) = open.show(ui, room) else {
            return;
        };
        self.answer(choice);
        ui.ctx().request_repaint();
    }
    fn answer(&mut self, choice: Choice) {
        let Some(open) = self.dialogs.first() else {
            return;
        };
        let id = open.dialog.id;
        let said = match choice {
            Choice::Say(said) => said,
            Choice::Never => {
                if let Some(view) = &self.view {
                    view.no_more_dialogs();
                }
                native::Said::No
            }
            Choice::Files => {
                if let Ask::Files { many, folders, .. } = open.dialog.ask {
                    self.choose_files(id, many, folders);
                }
                return;
            }
        };
        let secret = match &said {
            native::Said::SignIn { .. } => true,
            native::Said::Text(text) => open.secret() && !text.is_empty(),
            _ => false,
        };
        if secret {
            // Before the site can do anything with it.
            let from = Site::of(&open.dialog.from);
            let page = matches!(open.dialog.ask, Ask::Prompt { .. });
            for site in from.into_iter().chain(page.then(|| self.site()).flatten()) {
                shared::lock(site, !self.session_cookies);
            }
        }
        self.touched = true;
        self.say(id, said);
    }
    fn say(&mut self, id: u64, said: native::Said) {
        let leaves = |open: &ask::Open| matches!(open.dialog.ask, Ask::Leave { .. });
        if self.dialogs.first().is_some_and(leaves) && matches!(said, native::Said::No) {
            // The user may be typing the next address already.
            if self.address == self.given {
                self.gives(self.source.clone());
            }
        }
        #[cfg(test)]
        self.said.push((
            id,
            match &said {
                native::Said::No => "no".into(),
                native::Said::Yes => "yes".into(),
                native::Said::Text(text) => text.clone(),
                native::Said::SignIn { name, password } => format!("{name} {password}"),
                native::Said::Files(_) => "files".into(),
            },
        ));
        self.dialog_over(id);
        if let Some(view) = &self.view {
            view.answer(id, said);
        }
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
    /// An action can move the keyboard into the page. On macOS the page cannot
    /// take it in the first place.
    fn keyboard_back(&self) {
        #[cfg(windows)]
        if let Some(view) = &self.view {
            view.return_keyboard();
        }
    }
    /// Whether the user is choosing a login now.
    #[cfg(target_os = "macos")]
    fn choosing(&self) -> bool {
        self.fill.choosing || self.view.as_ref().is_some_and(WebView::is_choosing)
    }
    fn start(&mut self, mut run: Running, step: Step) {
        // It may have begun since the check.
        #[cfg(target_os = "macos")]
        if matches!(step, Step::Act) && self.choosing() {
            return run.request.reply(Err(CHOOSING.into()));
        }
        if matches!(step, Step::Act)
            && !matches!(
                run.request.action,
                // These only look, or move what is on show.
                Task::Inspect | Task::Screenshot | Task::Scroll { .. }
            )
        {
            self.before_agent();
            if let Some(view) = &self.view {
                view.used();
            }
        }
        if matches!(step, Step::Act) {
            self.takes(run.agent.provider, &run.request.action, "");
        }
        self.serial += 1;
        let seq = self.serial;
        if let Some(view) = &self.view {
            match (&step, &run.request.action) {
                (Step::Check(_) | Step::CheckAgain(..), _) => view.check(seq),
                (Step::Probe(_), Task::Click { selector } | Task::Type { selector, .. }) => {
                    let look = json!({"action":"look", "selector":selector});
                    view.execute(seq, &script(&self.source, look));
                }
                (Step::Probe(_), action) => {
                    let link = match action {
                        Task::Navigate { url } | Task::OpenTab { url } => json!(url),
                        _ => Value::Null,
                    };
                    view.execute(seq, &format!("({})({link})", include_str!("probe.js")));
                }
                (Step::Aim(_), action) => {
                    // It can scroll, and the page hears of that.
                    view.lead()
                        .take(run.agent.clone(), run.request.process(), None);
                    let mut aim = told(action, run.approved.as_ref());
                    aim["then"] = aim["action"].take();
                    aim["action"] = "aim".into();
                    view.execute(seq, &script(&self.source, aim));
                }
                (Step::Act, action) => {
                    let process = run.request.process();
                    view.lead().take(run.agent.clone(), process, None);
                    match action {
                        Task::Screenshot => view.screenshot(seq),
                        action => {
                            let mut action = told(action, run.approved.as_ref());
                            action["aimed"] = run.aimed.into();
                            view.execute(seq, &script(&self.source, action));
                        }
                    }
                }
                (Step::Probed(_) | Step::Glide | Step::Settle(..), _) => {}
            }
        }
        (run.seq, run.step) = (seq, step);
        self.running = Some(run);
    }
    /// Sites in frames that this agent may not read.
    fn frames_of_others(&self, agent: &Agent) -> BTreeSet<String> {
        let framed = self.framed.iter();
        framed
            .filter(|frame| !agent.may_follow(&self.source, frame))
            .cloned()
            .collect()
    }
    /// Why an agent gets no picture of this page. A frame shows in it.
    fn no_picture(&self, run: &Running, seen: Seen) -> Option<String> {
        if !matches!(run.request.action, Task::Screenshot) {
            return None;
        }
        let closed =
            |frame: &&String| shared::may_touch(Site::of(frame).as_ref(), Page::Clean).is_err();
        if let Some(frame) = self.framed.iter().find(closed) {
            return Some(format!(
                "This page has a frame from {frame}, which is closed to agents, so you get no \
                 screenshot of it. Use inspect."
            ));
        }
        let again = matches!(run.step, Step::CheckAgain(..)) || run.read.is_some();
        let named = run.approved.as_ref().map(|yes| &yes.frames);
        let new = self.frames_of_others(&run.agent).into_iter().any(|frame| {
            !named.is_some_and(|named| named.contains(&frame))
                && (again && !run.frames.contains(&frame)
                    || seen.foreign && (again || named.is_some()))
        });
        new.then(|| {
            "The page now shows a frame from another site that you may not read. Try the \
             screenshot again, so that the user can be asked about it."
                .into()
        })
    }
    fn checked(&mut self, seq: u64, result: Result<Seen, String>) {
        let Some(mut run) = self.running.take_if(|r| r.seq == seq) else {
            return;
        };
        let picture = matches!(run.request.action, Task::Screenshot);
        let seen = result.as_ref().copied().unwrap_or_default();
        let verdict = self.verdict(&run);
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
                let action = &run.request.action;
                let refusal = self.may_touch().err().map(|r| r.to_string());
                refusal
                    .or_else(|| seen.refusal(action, cfg!(windows)).map(str::to_owned))
                    // Without access the user is asked, also about the frames.
                    .or_else(|| {
                        self.no_picture(&run, seen)
                            .filter(|_| verdict == Verdict::Allow)
                    })
            }
        };
        if let Some(reason) = refusal {
            run.request.reply(Err(reason));
            return;
        }
        match std::mem::replace(&mut run.step, Step::Act) {
            Step::Check(_) => run.frames = self.framed.clone(),
            Step::CheckAgain(_, result) => run.read = Some((seen, result)),
            _ => return,
        }
        let need = self.need(&run.request.action).0;
        // Access to the site alone does not cover a page with a card number.
        let sure = run.approved.is_some() || need == Need::Use || run.agent.rights.free;
        let next = match verdict {
            Verdict::Refuse(reason) => return run.request.reply(Err(reason)),
            Verdict::Allow if sure => match run.read.take() {
                Some((_, result)) => return self.hand_over(run, result),
                None if self.goes_there(&run) => Step::Aim(Instant::now()),
                None => Step::Act,
            },
            _ if picture && seen.foreign && !self.frames_of_others(&run.agent).is_empty() => {
                Step::ask()
            }
            // Also before the user is asked again. What was read goes no further then.
            _ => Step::Probe(Instant::now()),
        };
        self.start(run, next);
    }
    /// What the user allows of this action now. They can restrict the session or
    /// remove a site at any time, also after approving the action. Their yes to
    /// it counts in every mode that asks, and one for the session as long as the
    /// site is allowed.
    fn verdict(&self, run: &Running) -> Verdict {
        let (need, address) = self.need(&run.request.action);
        let once = run.approved.as_ref().is_some_and(|yes| !yes.session);
        match run.agent.decide(need, &address, once) {
            Verdict::Ask { .. } if once => Verdict::Allow,
            verdict => verdict,
        }
    }
    fn hand_over(&mut self, run: Running, read: Reply<String>) {
        self.learns(run.agent.provider);
        self.finished(run.request, &run.agent, read);
    }
    /// Hands over a result, with what the agent has to know about the page.
    fn finished(&mut self, request: Request, agent: &Agent, result: Reply<String>) {
        self.looked[agent.provider as usize] |= result.is_ok();
        // There is no room for words beside a picture. The next result has them.
        let picture = matches!(request.action, Task::Screenshot) && self.blocking().is_none();
        let result = result.map(|mut text| {
            if picture {
                return text;
            }
            // The site can be closed by a password since. Then this is part of what is closed.
            if let Some(to) = self.stopped.take()
                && self.closed().is_none()
            {
                text = format!("{text}\n{}", stopped_note(&to));
            }
            // The page works on behind these, and only the user can answer them.
            let page = self.on_show();
            for open in self.dialogs.iter().filter(|open| !open.blocks()) {
                if agent.may_follow(page, &open.dialog.from) {
                    text = format!("{text}\n{}", open.told());
                }
            }
            text
        });
        request.reply(result);
    }
    fn acted(&mut self, seq: u64, result: Reply<String>) {
        let Some(run) = self.running.take_if(|r| r.seq == seq) else {
            return;
        };
        self.keyboard_back();
        // An error can hold words of the page too.
        let result = result.map_err(|e| outgoing(&e, 300));
        let next = match run.request.action {
            _ if result.is_err() => None,
            Task::Inspect | Task::Screenshot => Some(Step::CheckAgain as fn(_, _) -> _),
            Task::Click { .. } | Task::Type { .. } => Some(Step::Settle as fn(_, _) -> _),
            _ => None,
        };
        if let Err(reason) = self.may_touch() {
            run.request.reply(Err(reason.to_string()));
        } else if let Some(step) = next {
            self.start(run, step(Instant::now(), result));
        } else if self.verdict(&run) != Verdict::Allow {
            // An error tells something about the page too.
            run.request.reply(Err(ENDED.into()));
        } else {
            self.finished(run.request, &run.agent, result);
        }
    }
    /// A link that is chosen with the keyboard keeps the focus of egui. That
    /// does not lead away from the page it opens.
    fn opened_from(&mut self, ctx: &Context) {
        let focus = ctx.memory(|m| m.focused());
        self.from = focus.filter(|id| egui::TextEdit::load_state(ctx, *id).is_none());
    }
    /// The user opens an address.
    fn navigate(&mut self, destination: Reply<String>) {
        match destination {
            Ok(dest) => {
                self.take_over();
                self.lead_ends();
                if let Some(view) = &self.view {
                    view.navigate(&dest);
                }
                let typed = self.address.clone();
                self.coming(dest);
                self.tried = Some(typed);
            }
            Err(e) => self.error = e,
        }
    }
    /// Another page is on its way.
    fn coming(&mut self, dest: String) {
        self.reset_page();
        self.error.clear();
        self.tried = None;
        self.gives(dest);
    }

    /// Goes on with what an agent does here. Runs in every frame, also while
    /// the tab is hidden.
    pub(super) fn tend(&mut self, ctx: &Context, scene: &mut Scene) {
        if let Some(view) = &self.view {
            view.lead().update(|agent| Agent {
                rights: agent.rights.stricter(scene.modes[agent.provider as usize]),
                local: scene.local,
                ..agent.clone()
            });
        }
        // What got stricter counts at once, also for what the page says next.
        if let Some(Running { agent, .. }) = &mut self.running {
            let now = scene.modes[agent.provider as usize];
            agent.rights = agent.rights.stricter(now);
            agent.local &= scene.local;
        }
        if !scene.visible {
            let _ = self.events(ctx, false);
        }
        self.writes = self.writes(ctx);
        self.advance(ctx, scene);
        self.answered(scene);
        self.keep_hold(ctx, scene.busy);
        if self.asking.is_some() || self.running.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
    fn advance(&mut self, ctx: &Context, scene: &mut Scene) {
        let late = |r: &mut Running| {
            r.request.expired()
                || matches!(r.step, Step::Check(at) | Step::CheckAgain(at, _) | Step::Probe(at) | Step::Aim(at)
                    if at.elapsed() > CHECK)
        };
        if let Some(run) = self.running.take_if(late) {
            run.request.reply(Err(match run.step {
                Step::Aim(_) => "The page did not answer in time, so nothing was done. Try again.",
                _ => "The page did not answer when it was checked for a password. Try again.",
            }
            .into()));
        }
        let there = self.pointer.as_ref().is_none_or(|(_, g)| g.arrived(ctx));
        let done = |r: &mut Running| match r.step {
            Step::Glide => there,
            Step::Probed(_) => true,
            Step::Settle(at, _) => at.elapsed() > SETTLE,
            _ => false,
        };
        let Some(mut run) = self.running.take_if(done) else {
            return;
        };
        let (need, address) = self.need(&run.request.action);
        let verdict = self.verdict(&run);
        let step = std::mem::replace(&mut run.step, Step::Act);
        match (step, &run.request.action) {
            (Step::Glide, _) => self.landed(run, scene),
            (Step::Settle(_, result), _) => {
                self.keyboard_back();
                if verdict == Verdict::Allow {
                    self.finished(run.request, &run.agent, result);
                } else {
                    // It is done, and the agent hears no more than that.
                    run.request.reply(result);
                }
            }
            (Step::Probed(_), _) if matches!(verdict, Verdict::Refuse(_)) => {
                self.follow(run.request, run.agent, verdict, scene);
            }
            (Step::Probed(found), Task::Click { .. } | Task::Type { .. }) => match found {
                // Only an agent that may read here learns what is not there.
                Err(e) if run.agent.decide(Need::Read, &address, false) == Verdict::Allow => {
                    run.request.reply(Err(outgoing(&e, 300)));
                }
                found => self.ask(run.request, run.agent, false, found.ok().map(Look), scene),
            },
            (Step::Probed(Ok(found)), Task::Navigate { .. })
                if found["link"] == true && !matches!(verdict, Verdict::Ask { .. }) =>
            {
                self.go(run.request, run.agent);
            }
            (
                Step::Probed(Ok(ref found)),
                Task::Inspect | Task::Screenshot | Task::Scroll { .. },
            ) if found["guarded"] == false && verdict == Verdict::Allow => {
                // A site in a frame can have been removed or closed during this last look.
                let refusal = run.read.as_ref().and_then(|(seen, _)| {
                    let closed = self.may_touch().err().map(|reason| reason.to_string());
                    closed.or_else(|| self.no_picture(&run, *seen))
                });
                match (refusal, run.read.take()) {
                    (Some(reason), _) => run.request.reply(Err(reason)),
                    (None, Some((_, result))) => self.hand_over(run, result),
                    (None, None) => self.start(run, Step::Act),
                }
            }
            // Without a clear answer the user is asked.
            _ => {
                let verdict = run.agent.decide(need, &address, true);
                self.follow(run.request, run.agent, verdict, scene);
            }
        }
    }
    /// The pointer is there. The page and the user had time meanwhile, so all
    /// that was true before counts for nothing.
    fn landed(&mut self, mut run: Running, scene: &mut Scene) {
        run.agent = scene.agent(&run.request);
        let (need, address) = self.need(&run.request.action);
        let refused = match run.agent.decide(need, &address, true) {
            Verdict::Refuse(reason) => Some(reason),
            _ => None,
        };
        let stands = self.stands(&mut run.request, &run.agent, scene.visible);
        if let Some(reason) = stands.or(refused) {
            return run.request.reply(Err(reason));
        }
        run.aimed = true;
        self.start(run, Step::Check(Instant::now()));
    }
    fn answered(&mut self, scene: &mut Scene) {
        let Some(asking) = &self.asking else {
            return;
        };
        let answer = if asking.request.expired() {
            Ok(Some(Said::Decline))
        } else {
            asking.asked.answer()
        };
        if matches!(answer, Ok(None)) {
            return;
        }
        let asking = self.asking.take().unwrap();
        self.settings_open &= !scene.visible;
        match answer {
            Ok(Some(Said::Approve)) => {
                // A mode chosen while the question was open counts too.
                let (need, address) = self.need(&asking.request.action);
                match scene.agent(&asking.request).decide(need, &address, true) {
                    Verdict::Refuse(reason) => asking.request.reply(Err(reason)),
                    _ => self.consider(asking.request, scene, Some(asking.yes)),
                }
            }
            Ok(Some(Said::ApproveSession)) if asking.session => {
                if let Some(place) = asking.place {
                    access::allow(&asking.agent.session, asking.agent.provider, place);
                }
                let yes = Yes {
                    session: true,
                    ..asking.yes
                };
                self.consider(asking.request, scene, Some(yes));
            }
            Ok(_) => asking.request.reply(Err(
                "The user declined. Do not retry unless they ask for it.".into(),
            )),
            Err(e) => asking.request.reply(Err(format!("{e}. Nobody answered."))),
        }
    }
    /// What an action needs, and the address that this is about.
    fn need(&self, action: &Task) -> (Need, String) {
        match action {
            Task::Navigate { url } | Task::OpenTab { url } => (Need::Open, url.clone()),
            Task::Click { .. } | Task::Type { .. } => (Need::Use, self.source.clone()),
            Task::AnswerDialog { .. } => (Need::Use, self.on_show().into()),
            _ if self.blocking().is_some() => (Need::Read, self.on_show().into()),
            _ => (Need::Read, self.source.clone()),
        }
    }
    /// Why an action cannot run, whatever the user would answer.
    fn obstacle(&mut self, action: &mut Task, visible: bool) -> Option<String> {
        if let Some(reason) = self.closed() {
            return Some(reason.to_string());
        }
        let dialog = self.blocking().is_some();
        // A page can be read while it is behind another one.
        if !visible && acts(action) {
            return Some(
                "The user does not see your tab now, so nothing was done. Use select_tab to show it. \
                 If that does not help, ask them to show it in the side panel, then try again."
                    .into(),
            );
        }
        // What the user chooses goes to the field with the keyboard. An agent
        // must not move that to another one.
        #[cfg(target_os = "macos")]
        if self.choosing() {
            return Some(CHOOSING.into());
        }
        if self.annotation.is_some() || self.capture.is_some() {
            return Some("The user is annotating this page.".into());
        }
        if let Task::Navigate { url: target } | Task::OpenTab { url: target } = action {
            // Another page would take away what is there so far.
            if self.writes {
                return Some(
                    "The user is typing above this page, so nothing was done. Try again later, or \
                     use open_tab."
                        .into(),
                );
            }
            return match url(target) {
                Ok(dest) => {
                    let site = Site::of(&dest);
                    *target = dest;
                    let refusal = shared::may_touch(site.as_ref(), Page::Clean).err();
                    refusal.map(|r| r.to_string())
                }
                Err(e) => Some(e),
            };
        }
        // It can stand in the way of a page that still loads.
        if dialog || matches!(action, Task::AnswerDialog { .. }) {
            return None;
        }
        let signs_in = |open: &ask::Open| {
            matches!(open.dialog.ask, Ask::SignIn { .. })
                && shared::may_touch(Site::of(&open.dialog.from).as_ref(), Page::Clean).is_ok()
        };
        if self.loading && self.dialogs.iter().any(signs_in) {
            return Some(
                "The site asks the user to sign in, and only they can do that. Wait until they are done."
                    .into(),
            );
        }
        // The address can already name a page that is still to come.
        let coming = !self.opened.is_empty() && Place::of(&self.opened) != Place::of(&self.source);
        if self.loading || coming || url(&self.source).is_err() {
            return Some("Wait for a live web page to finish loading.".into());
        }
        if self.opened.is_empty() && self.page == Page::Unknown {
            return Some(
                "The address did not open, so there is no page in this tab. Navigate to it again or to \
                 another one."
                    .into(),
            );
        }
        // The check finds out whether the page's own password is still there.
        let refusal = self.may_touch().err().filter(|r| *r != Refusal::Filled);
        refusal.map(|r| r.to_string())
    }
    /// The same for this agent: who holds the tab, and what the page asks.
    fn stands(&mut self, request: &mut Request, agent: &Agent, visible: bool) -> Option<String> {
        if let Some(reason) = self.obstacle(&mut request.action, visible) {
            return Some(reason);
        }
        let yours = acts(&request.action).then(|| self.not_yours(agent.provider));
        yours.flatten().or_else(|| match request.action {
            Task::AnswerDialog { dialog, .. } => self.not_for(agent, dialog),
            Task::Inspect | Task::Screenshot => None,
            _ if self.blocking().is_some() => {
                let told = self.told(agent, false).unwrap_or_else(|e| e);
                Some(format!("Nothing was done.\n{told}"))
            }
            Task::Click { .. } | Task::Type { .. } | Task::Scroll { .. } => {
                self.not_known(agent.provider)
            }
            _ => None,
        })
    }
    pub(super) fn request(&mut self, request: Request, scene: &mut Scene) {
        self.consider(request, scene, None);
    }
    fn consider(&mut self, mut request: Request, scene: &mut Scene, approved: Option<Yes>) {
        if request.expired() {
            return;
        }
        let opens = matches!(request.action, Task::OpenTab { .. });
        let visible = scene.visible || opens && scene.panel;
        let agent = scene.agent(&request);
        if let Some(reason) = self.stands(&mut request, &agent, visible) {
            request.reply(Err(reason));
            return;
        }
        if approved.is_none() {
            let (need, address) = self.need(&request.action);
            let verdict = agent.decide(need, &address, false);
            self.follow(request, agent, verdict, scene);
        } else if matches!(request.action, Task::Navigate { .. }) || opens {
            self.go(request, agent);
        } else if matches!(request.action, Task::AnswerDialog { .. }) {
            self.answer_for(request, agent);
        } else {
            self.begin(request, agent, approved);
        }
    }
    /// The first step of every action on the page.
    fn begin(&mut self, request: Request, agent: Agent, approved: Option<Yes>) {
        if self.blocking().is_some() {
            let told = self.told(&agent, approved.is_some());
            return self.finished(request, &agent, told);
        }
        let step = Step::Check(Instant::now());
        self.start(Running::new(request, agent, approved), step);
    }
    fn follow(&mut self, request: Request, agent: Agent, verdict: Verdict, scene: &mut Scene) {
        let moves = matches!(request.action, Task::Navigate { .. } | Task::OpenTab { .. });
        let answers = matches!(request.action, Task::AnswerDialog { .. });
        match verdict {
            Verdict::Refuse(reason) => request.reply(Err(reason)),
            // The question names the control, so initd looks at it first.
            Verdict::Ask { .. } if !answers && self.need(&request.action).0 == Need::Use => {
                self.begin(request, agent, None);
            }
            Verdict::Ask { session } => self.ask(request, agent, session, None, scene),
            Verdict::IfLinked if !self.loading && self.may_touch().is_ok() => {
                let step = Step::Probe(Instant::now());
                self.start(Running::new(request, agent, None), step);
            }
            Verdict::IfLinked => {
                let (need, address) = self.need(&request.action);
                let verdict = agent.decide(need, &address, true);
                self.follow(request, agent, verdict, scene);
            }
            Verdict::Allow if moves => self.go(request, agent),
            Verdict::Allow if answers => self.answer_for(request, agent),
            Verdict::Allow => self.begin(request, agent, None),
        }
    }
    /// The site comes first and every value stays on its own line, so nothing
    /// that an agent or a page wrote can stand in for it or push it away.
    fn question(
        &self,
        action: &Task,
        place: &str,
        look: Option<&Look>,
        frames: &BTreeSet<String>,
    ) -> String {
        let page = format!("Page: {}", self.on_show());
        let control = || {
            look.map_or_else(
                || "initd found no such control on the page now.".into(),
                Look::line,
            )
        };
        let lines = match action {
            Task::Navigate { url } => vec![format!("Open {url}")],
            Task::OpenTab { url } => vec![format!("Open {url}"), "In a new tab".into()],
            // These never ask.
            Task::Tabs | Task::SelectTab { .. } | Task::CloseTab { .. } => vec![],
            Task::Inspect => vec![format!("Read the text and controls of {place}"), page],
            Task::Screenshot => {
                let mut lines = vec![format!("Take a screenshot of {place}")];
                if !frames.is_empty() {
                    let mut names: Vec<_> = frames.iter().take(4).cloned().collect();
                    if frames.len() > names.len() {
                        names.push(format!("{} more", frames.len() - names.len()));
                    }
                    lines.push(format!("It can also show frames from {}", names.join(", ")));
                }
                lines.push(page);
                lines
            }
            Task::Click { selector } => {
                let mut lines = vec![format!("Click on {place}"), control()];
                lines.extend(look.and_then(Look::leads));
                lines.extend([format!("Selector: {selector}"), page]);
                lines
            }
            Task::Type { selector, text } => vec![
                format!("Fill in a field on {place}"),
                control(),
                format!("Text: {}", json!(text)),
                format!("Selector: {selector}"),
                page,
            ],
            Task::Scroll { x, y } => vec![format!("Scroll {place} by {x}, {y} px"), page],
            Task::AnswerDialog {
                dialog,
                accept,
                text,
            } => {
                let mut lines = vec![format!("Answer a dialog on {place}")];
                if let Some(open) = self.dialogs.iter().find(|o| o.dialog.id == *dialog) {
                    lines.extend(open.question(*accept, text.as_deref()));
                }
                lines.push(page);
                lines
            }
        };
        let lines: Vec<_> = lines.iter().map(|l| interaction::visible(l, &[])).collect();
        lines.join("\n")
    }
    fn ask(
        &mut self,
        request: Request,
        agent: Agent,
        session: bool,
        look: Option<Look>,
        scene: &mut Scene,
    ) {
        let (need, address) = self.need(&request.action);
        let place = Place::of(&address);
        let frames = match &request.action {
            Task::Screenshot => self.frames_of_others(&agent),
            _ => BTreeSet::new(),
        };
        let origin = Url::parse(&address)
            .map(|url| url.origin().ascii_serialization())
            .unwrap_or_default();
        let detail = self.question(&request.action, &origin, look.as_ref(), &frames);
        let name = agent.provider.name();
        let more = match (need, &place) {
            (_, Some(place)) if session => format!(
                "Allow for this session lets it open and read {place} until you remove that in Browser settings or close this session."
            ),
            (Need::Open, _) => {
                "An address with a ? or # part can carry data, so each one asks unless the page links to it.".into()
            }
            (Need::Read, _) if !frames.is_empty() => {
                "The picture can show a site that it may not read, so each one asks.".into()
            }
            (Need::Read, _) => {
                "A card or code field on this page has text, so each action asks.".into()
            }
            (Need::Use, _) => "Clicking, typing and answering a dialog ask each time.".into(),
        };
        let note = format!("{name} uses the sign-ins of your browser tabs. {more}");
        let (question, asked) = interaction::Request::from_initd(detail, note, session);
        if (scene.ask)(agent.provider, question) {
            self.asking = Some(Asking {
                request,
                agent,
                place,
                session,
                yes: Yes {
                    look,
                    frames,
                    session: false,
                },
                asked,
            });
        } else {
            request.reply(Err(
                "The turn has ended, so the user cannot be asked.".into()
            ));
        }
    }
    /// Opens an address for an agent.
    fn go(&mut self, request: Request, agent: Agent) {
        let (Task::Navigate { url } | Task::OpenTab { url }) = &request.action else {
            return;
        };
        let dest = url.clone();
        self.stopped = None;
        let p = agent.provider;
        self.takes(p, &request.action, "");
        self.knows[p as usize] = self.knows[p as usize].on_the_way();
        self.before_agent();
        match &self.view {
            Some(view) => view.open_for(agent, request.process(), &dest),
            None => self.first = Some((agent, request.process(), dest.clone())),
        }
        self.coming(dest);
        if std::mem::take(&mut self.fresh) {
            self.comes = Some(p);
            let id = self.id;
            request.reply(Ok(format!(
                "Tab {id} opens and is yours now. Inspect the page after it loads."
            )));
            return;
        }
        request.reply(Ok(
            "Navigation started. Inspect the page after it loads.".into()
        ));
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
                .tip("Search, cookies and agent access")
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
            if tool(ui, Icon::Back, None, c.muted, "Back").clicked() {
                self.take_over();
                self.lead_ends();
                if let Some(view) = &self.view {
                    view.back();
                }
            }
        });
        ui.add_enabled_ui(forward, |ui| {
            if tool(ui, Icon::Right, None, c.muted, "Forward").clicked() {
                self.take_over();
                self.lead_ends();
                if let Some(view) = &self.view {
                    view.forward();
                }
            }
        });
        let (icon, hint) = if self.loading {
            (Icon::Close, "Stop loading")
        } else {
            (Icon::Refresh, "Reload")
        };
        ui.add_enabled_ui(self.loading || !self.source.is_empty(), |ui| {
            if tool(ui, icon, None, c.muted, hint).clicked() {
                self.load_again();
            }
        });
    }
    /// Loads the page again, or stops the one on its way.
    fn load_again(&mut self) {
        // WebKit has nothing to load again where no page has opened yet.
        if self.opened.is_empty() && !self.loading {
            return self.navigate(Ok(self.source.clone()));
        }
        self.take_over();
        self.lead_ends();
        self.tried = None;
        match &self.view {
            Some(view) if self.loading => view.stop(),
            Some(view) => view.reload(),
            None => {}
        }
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
        let font = FontId::proportional(13.);
        let mut site = ending(&ui, site(&self.source), &font, line.width());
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
            .font(font);
        let edit = ui.put(line, edit);
        art::field_name(&edit, "Address");
        // The text on show is not the one to edit, so a click selects all of
        // the address instead of placing the cursor.
        let open = rest.then(|| {
            ui.interact(area, key.with("open"), Sense::CLICK | Sense::DRAG)
                .on_hover_cursor(egui::CursorIcon::Text)
                .tip(&self.source)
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
            self.opens = true;
            if let Some(view) = &self.view {
                view.focus_parent();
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
            && self.asking.is_none()
            && self.running.is_none();
        ui.add_enabled_ui(can_mark, |ui| {
            let caption = caption.then_some("Annotate");
            if tool(ui, Icon::Pen, caption, colors().muted, "Annotate")
                .tip("Select part of this page and add a comment")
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
        let button = tool(ui, Icon::Key, None, colors().accent, "Choose a login").tip(format!(
            "Opens the Edit menu. Choose AutoFill, then Passwords, and a login for {site}."
        ));
        if button.clicked() {
            self.opens = true;
            if let Some(view) = &self.view
                && let Some(at) = webview::pixels(ui.ctx(), Some(button.rect))
            {
                view.choose_login(at);
            }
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
                .tip("The current page address, including query and fragment")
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
                let can_share = granted || self.ready && self.annotation.is_none();
                ui.add_enabled_ui(can_share, |ui| {
                    preferences::setting_switch(ui, &mut enabled, "Agent").on_hover_text(
                        "Finish existing background work before changing agent access.",
                    );
                });
                ui.label(label(if cfg!(windows) {
                    "Agents can use the browser tabs of this session. Turn it on before sending. initd asks in the chat before an agent opens or reads a site, except in Bypass and Full access. Clicks and entries always ask."
                } else {
                    "Agents can use the browser tabs of this session. Turn it on before sending. initd asks in the chat before an agent opens or reads a site, clicks or types, except in Bypass and Full access."
                }));
                if preferences::setting_switch(
                    ui,
                    &mut app.desk.local_pages,
                    "Local pages without asking",
                )
                .changed()
                {
                    app.changed(ui.ctx());
                }
                ui.label(label(
                    "Agents may read pages from this computer, such as localhost. This does not cover clicks and entries.",
                ));
                access_list(ui, &app.desk.session().id);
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
                        self.let_agents_in(&site);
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

    /// The page of this tab. It can open while another tab is in front.
    pub(super) fn make_view(
        &mut self,
        parent: isize,
        ctx: &Context,
        desk: &crate::store::Desk,
        dir: &std::path::Path,
    ) {
        if self.view.is_some() || !self.error.is_empty() || parent == 0 {
            return;
        }
        self.session_cookies = desk.session_cookies;
        let profile = dir.join(webview::PROFILE);
        match WebView::new(parent, &profile, ctx.clone(), self.session_cookies) {
            Ok(view) => {
                view.blocking(&desk.blocking, &profile);
                let first = self.first.take();
                if let Some((agent, process, address)) = first {
                    view.before_agent();
                    view.open_for(agent, process, &address);
                    self.view = Some(view);
                } else {
                    self.view = Some(view);
                    self.opened_from(ctx);
                    if !self.address.is_empty() {
                        self.navigate(url(&self.address));
                    }
                }
            }
            Err(e) => self.error = format!("{e:#}"),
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
        self.make_view(native_parent, &ctx, &app.desk, &app.store.dir);
        if let Some(view) = &self.view {
            view.blocking(&app.desk.blocking, &app.store.dir.join(webview::PROFILE));
        }
        if let Some(a) = self.events(&ctx, ctx.memory(|m| m.has_focus(edit_id(id)))) {
            return Some(a);
        }
        let granted = grant.is_some();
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
            self.dialog(ui, ui.available_height());
            if !self.settings(ui, app, granted) {
                return None;
            }
            self.settings_open = false;
            *grant = None;
            let session = app.desk.session().id.clone();
            if granted {
                self.lead_ends();
                access::end_session(&session);
            } else {
                match Bridge::new(&session, ctx.clone()) {
                    Ok(bridge) => {
                        *grant = Some(Grant {
                            session,
                            bridge,
                            share: Share::starting_in(id),
                        })
                    }
                    Err(e) => self.error = e.to_string(),
                }
            }
            ctx.request_repaint();
            return None;
        }
        if !self.error.is_empty() || granted || self.waits() {
            // The page has to stay on show, because the user may be typing in it.
            // A question leaves it at least this much, so that its answers show too.
            const PAGE: f32 = 32.;
            let half = ui.available_height() / 2.;
            let room = if self.waits() { half * 2. - PAGE } else { 0. }.max(half);
            ScrollArea::vertical()
                .id_salt("browser notices")
                .min_scrolled_height(0.)
                .max_height(room)
                .show(ui, |ui| {
                    // First, so that no page can push Take over and Stop out of sight.
                    if let Some(grant) = grant
                        && !editing
                        && self.capture.is_none()
                    {
                        self.bar(ui, app, grant);
                    }
                    self.dialog(ui, room - ui.min_rect().height());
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
                                    .truncate()
                                    .show_tooltip_when_elided(false),
                            )
                            .tip(&self.error);
                        });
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
                // The room for the line is always there, so that the page keeps
                // its size when an agent comes and goes.
                let mut r = r;
                if granted {
                    if let Some(hold) = self.hold.as_ref().filter(|_| !self.paused) {
                        let ink = Icon::route(Route::Single(hold.provider)).1;
                        let (line, inside) = (Stroke::new(2_f32, ink), egui::StrokeKind::Inside);
                        ui.painter().rect_stroke(r, 0., line, inside);
                    }
                    r = r.shrink(2.);
                }
                self.area = Some(r);
                #[cfg(target_os = "macos")]
                self.enter(ui, r, id);
            }
        }
        None
    }
}

/// The part of the web view, for tests of the panel.
#[cfg(test)]
impl Browser {
    pub(super) fn send(&mut self, ctx: &Context, event: Event) {
        assert!(self.event(ctx, event, false).is_none());
    }
    pub(super) fn type_address(&mut self, words: &str) {
        self.address = words.into();
    }
    pub(super) fn in_address_field(&self) -> &str {
        &self.address
    }
    /// While the address has the focus.
    pub(super) fn send_while_selected(&mut self, ctx: &Context, event: Event) {
        assert!(self.event(ctx, event, true).is_none());
    }
    pub(super) fn open_by_user(&mut self, address: &str) {
        self.navigate(Ok(address.into()));
    }
    /// As if the user had chosen Annotate, and the picture is still to come.
    pub(super) fn annotate_now(&mut self) {
        self.capture = Some(0);
    }
    /// Lets the page answer until the action is over or the user is asked.
    pub(super) fn play(&mut self, ctx: &Context, data: &Value) {
        while let Some(run) = &mut self.running {
            let seq = run.seq;
            match &mut run.step {
                Step::Check(_) | Step::CheckAgain(..) => {
                    self.send(ctx, Event::Checked(seq, Ok(Seen::default())));
                }
                Step::Settle(at, _) => {
                    *at -= SETTLE * 2;
                    return;
                }
                Step::Probed(_) => return,
                _ => self.send(ctx, Event::Script(seq, Ok(data.to_string()))),
            }
        }
    }
}

#[cfg(test)]
impl Dock {
    pub(in crate::ui) fn loaded_browser(&mut self, source: &str) {
        let mut browser = Browser::new(source.into());
        browser.ready = true;
        browser.source = source.into();
        browser.page = Page::Clean;
        // As if both agents had looked at it.
        browser.knows = [Knows::Page; 2];
        self.open = true;
        self.add(0, None, Kind::Browser(Box::new(browser)));
    }
    /// One that no agent has looked at.
    pub(super) fn unknown_browser(&mut self, source: &str) {
        self.loaded_browser(source);
        if let Some(browser) = self.panes[0].tabs.last_mut().and_then(Tool::browser) {
            browser.knows = [Knows::Nothing; 2];
        }
    }
    /// The same page in a pane of its own, and which one has the keyboard.
    pub(in crate::ui) fn beside(&mut self, source: &str) {
        self.loaded_browser(source);
        let tab = self.panes[0].tabs.pop().expect("no tab");
        self.panes[0].active = 0;
        self.split = 0.5;
        self.add(1, None, tab.kind);
    }
    pub(in crate::ui) fn select_pane(&mut self, pane: usize) {
        self.selected = pane;
    }
    /// Answers whatever initd asks the page on show.
    pub(in crate::ui) fn browser_answers(&mut self, ctx: &Context) {
        let pane = &mut self.panes[self.selected];
        let Some(browser) = pane.tabs[pane.active].browser() else {
            return;
        };
        let seq = browser.serial;
        let event = match browser.running.as_ref().map(|r| &r.step) {
            Some(Step::Check(_)) => Event::Checked(seq, Ok(Seen::default())),
            Some(Step::Probe(_)) => {
                let look = json!({"kind":"button", "label":"Pay now"});
                Event::Script(seq, Ok(look.to_string()))
            }
            _ => return,
        };
        self.browser_event(ctx, event);
    }
    /// As if macOS had its list of logins in the Edit menu.
    #[cfg(target_os = "macos")]
    pub(in crate::ui) fn offer_logins(&mut self) {
        let pane = &mut self.panes[self.selected];
        let browser = pane.tabs[pane.active].browser().expect("no browser");
        browser.fill.offered = true;
    }
    /// What the page on show was told since the last call.
    pub(in crate::ui) fn dialogs_said(&mut self) -> Vec<(u64, String)> {
        let pane = &mut self.panes[self.selected];
        let browser = pane.tabs[pane.active].browser().expect("no browser");
        std::mem::take(&mut browser.said)
    }
    /// As if an agent had just clicked something in the tab on show.
    pub(in crate::ui) fn agent_clicked(&mut self, p: Provider, label: &str) {
        let pane = &mut self.panes[self.selected];
        let browser = pane.tabs[pane.active].browser().expect("no browser");
        let click = Task::Click {
            selector: String::new(),
        };
        browser.takes(p, &click, label);
    }
    /// Where the page of the tab on show is.
    pub(in crate::ui) fn page_area(&mut self) -> Option<Rect> {
        let pane = &mut self.panes[self.selected];
        let browser = pane.tabs[pane.active].browser().expect("no browser");
        browser.shown_at
    }
    /// Whether the native view of the tab on show has any room.
    pub(in crate::ui) fn page_on_screen(&mut self) -> bool {
        let pane = &mut self.panes[self.selected];
        let browser = pane.tabs[pane.active].browser().expect("no browser");
        browser.on_screen
    }
    /// Whether the user has turned to something else than the tab on show.
    pub(in crate::ui) fn away_from_page(&mut self) -> bool {
        let pane = &mut self.panes[self.selected];
        let browser = pane.tabs[pane.active].browser().expect("no browser");
        browser.elsewhere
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
