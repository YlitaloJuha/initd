//! Both native engines expose the same events, navigation policy and accelerators.
use crate::{
    blocklist::Cover,
    browser_tools::Action,
    shared::{
        self, Site,
        access::{Agent, Place},
    },
};
use eframe::egui::{Context, Rect};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::Weak,
    time::{Duration, Instant},
};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(target_os = "macos", debug_assertions))]
pub(crate) use macos::check::run as check_webview;
#[cfg(target_os = "macos")]
pub(super) use macos::{WebView, clear_website_data};
#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(unused_imports))]
pub(crate) use macos::{add_edit_menu, button_down, deliver_control_tab, window_moves};
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(super) use win32::WebView;

/// Website data folder, shared by the Browser and previews in chat.
pub(super) const PROFILE: &str = if cfg!(windows) { "WebView2" } else { "WebKit" };

/// Whether initd can show an agent's pointer above a page here.
#[cfg(not(test))]
pub(super) const CURSOR: bool = cfg!(target_os = "macos");
/// The pointer of an agent. See `cursor.rs`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(windows, allow(dead_code))]
pub(super) struct Pointer {
    /// A part of the page's width and height.
    pub at: [f32; 2],
    pub ink: [u8; 3],
    pub name: &'static str,
    /// How far the ring of a click has come.
    pub ring: Option<f32>,
}

/// What became of ads and trackers on the page on show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shield {
    /// As the settings say.
    Set(Cover),
    /// The page did not wait any longer for the list.
    #[cfg_attr(windows, expect(dead_code))]
    Late,
    /// This system could not use the list, or not for all of the page.
    Failed,
}

/// What a page or the browser wants to know from the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    Alert,
    Confirm,
    Prompt {
        default: String,
    },
    /// The page has something unsaved.
    Leave {
        /// The user closes its tab.
        closes: bool,
    },
    SignIn {
        /// Nobody on the way can read the password.
        secure: bool,
        /// The one before was wrong.
        again: bool,
    },
    #[cfg_attr(all(windows, not(test)), expect(dead_code))]
    Files {
        many: bool,
        folders: bool,
        /// The user's own click asked for it, not an agent's.
        by_user: bool,
    },
    Permission(&'static str),
}
impl Ask {
    /// One that the page's own code waits for. Nothing else runs there until
    /// it has an answer.
    pub(super) fn is_message(&self) -> bool {
        matches!(self, Self::Alert | Self::Confirm | Self::Prompt { .. })
    }
    /// Agents get this one in place of the page.
    pub(super) fn blocks(&self) -> bool {
        self.is_message() || matches!(self, Self::Leave { .. })
    }
}

#[derive(Clone, Debug)]
pub(super) struct Dialog {
    pub id: u64,
    pub ask: Ask,
    /// The page's own words.
    pub text: String,
    /// Where the page or frame that asks comes from.
    pub from: String,
    /// The page has shown one before.
    pub again: bool,
}

/// What the user says to a [`Dialog`]. It has no `Debug`, because it can hold
/// a password.
pub(super) enum Said {
    No,
    Yes,
    Text(String),
    SignIn {
        name: String,
        password: String,
    },
    #[cfg_attr(windows, expect(dead_code))]
    Files(Vec<PathBuf>),
}

/// How long the first page waits for the list.
#[cfg(target_os = "macos")]
const LIST_WAIT: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub(super) enum Event {
    Ready,
    /// Another page is there. A changed address inside a page is only a `Source`.
    Opened(String),
    /// The watch script has looked at the page, or a password was just entered.
    Watch {
        password: bool,
    },
    Checked(u64, Result<Seen, String>),
    /// A field for a login has the keyboard in the page, where one may be
    /// chosen from the list of macOS. Or it no longer has it.
    #[cfg(target_os = "macos")]
    Login(bool),
    /// The user is choosing a login, which goes to whatever has the keyboard.
    #[cfg(target_os = "macos")]
    Choosing(bool),
    Loading(bool),
    Source(String),
    Title(String),
    Error(String),
    Script(u64, Result<String, String>),
    Screenshot(u64, Result<Vec<u8>, String>),
    Shortcut(char),
    /// The page wanted to take an agent to this address, where it may not go.
    Stopped(String),
    /// A frame in the page is at this address, or on its way there. On macOS it
    /// is only the origin.
    Framed(String),
    Dialog(Dialog),
    /// This one is over, whoever answered it.
    Answered(u64),
    /// The user clicked or typed in the page while an agent used it.
    Used,
    /// The tab goes back or forward, maybe because the user swiped in the page.
    #[cfg(target_os = "macos")]
    History,
    /// The page agrees that its tab closes.
    #[cfg_attr(windows, expect(dead_code))]
    Close,
}

/// How long an agent leads a page after its last action. Until then the page
/// may only go where the agent may.
const LEAD: Duration = Duration::from_secs(60);

/// The agent whose action the page is following. The web view asks it before
/// anything of another address is loaded.
#[derive(Default)]
pub(super) struct Lead(RefCell<Option<Leader>>);
struct Leader {
    agent: Agent,
    process: Weak<()>,
    /// The user allowed this address once.
    once: Option<Place>,
    since: Instant,
}
impl Lead {
    pub(super) fn take(&self, agent: Agent, process: Weak<()>, once: Option<&str>) {
        self.0.replace(Some(Leader {
            agent,
            process,
            once: once.and_then(Place::of),
            since: Instant::now(),
        }));
    }
    /// The user acts on the page or the toolbar.
    pub(super) fn end(&self) {
        self.0.take();
    }
    /// A stricter mode or another setting counts at once.
    pub(super) fn update(&self, now: impl FnOnce(&Agent) -> Agent) {
        if let Some(leader) = &mut *self.0.borrow_mut() {
            leader.agent = now(&leader.agent);
        }
    }
    pub(super) fn stops(&self, from: &str, to: &str) -> bool {
        let mut leader = self.0.borrow_mut();
        leader.take_if(|l| l.since.elapsed() > LEAD || l.process.strong_count() == 0);
        leader.as_ref().is_some_and(|l| {
            let once = l.once.as_ref();
            let once = once.is_some_and(|o| Place::of(to).is_some_and(|to| o.covers(&to)));
            // A closed site stays closed, also to a page the user allowed once.
            !(l.agent.may_follow(from, to) || once && l.agent.may_follow(to, to))
        })
    }
    /// How long ago the agent did something, while it leads the page.
    #[cfg(windows)]
    fn since(&self) -> Option<Duration> {
        self.0.borrow().as_ref().map(|l| l.since.elapsed())
    }
}

impl WebView {
    /// Opens an address for an agent. The page may only go on to where the
    /// agent may go. `before_agent` comes first.
    pub(super) fn open_for(&self, agent: Agent, process: Weak<()>, address: &str) {
        self.lead().take(agent, process, Some(address));
        // The tab can be new, so nothing else has asked for this yet.
        self.tell_use();
        self.navigate(address);
    }
}

/// What the watch script finds in the page and its frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Seen {
    pub password: bool,
    /// The page has or had a password field, also an empty one.
    field: bool,
    /// A visible frame of another site, which the script cannot search.
    pub foreign: bool,
    /// The page itself filled in a password. The user did not enter it here.
    pub filled: bool,
    /// A password field is on show or was, also an empty one.
    shown: bool,
}
impl Seen {
    pub(super) fn read(answer: &str) -> Option<Self> {
        let bits: u8 = answer.trim_matches('"').parse().ok()?;
        (bits < 32).then_some(Self {
            password: bits & 1 != 0,
            field: bits & 2 != 0,
            foreign: bits & 4 != 0,
            filled: bits & 8 != 0,
            shown: bits & 16 != 0,
        })
    }

    /// An agent that presses Show password on an empty field could get a plain
    /// one, and nothing would tell what is typed there. No list of such buttons
    /// is complete, so agents click nothing once a password field is on show.
    /// They type nothing either: that moves the keyboard, and the password that
    /// the user is about to enter would land in the agent's field.
    ///
    /// On Windows the script shares the page's own world and sees no field that
    /// a frame of another site holds. Until it has a better place, agents do
    /// nothing at all on such a page, even while the field is hidden.
    pub(super) fn refusal(self, action: &Action, strict: bool) -> Option<&'static str> {
        if strict && self.field {
            Some("This page has a password field, so it is closed to agents on Windows.")
        } else if strict && self.foreign && matches!(action, Action::Screenshot) {
            Some(
                "This page shows a frame of another site, so agents get no screenshot of it on Windows. Use inspect.",
            )
        } else if self.shown && matches!(action, Action::Click { .. } | Action::Type { .. }) {
            Some(
                "This page shows or showed a password field, so agents cannot click or type on it. Do not retry. Ask the user to do it, or open another page.",
            )
        } else {
            None
        }
    }
}

/// The watch script. `say` passes its few words on to initd.
fn watch(say: &str) -> String {
    format!("({})({say})", include_str!("webview/watch.js"))
}

/// Closes the page's site to agents at once, and that of the frame it was in.
fn password_entered(page: &str, frame: &str, session_only: bool) {
    for address in [page, frame] {
        if let Some(site) = Site::of(address) {
            shared::lock(site, !session_only);
        }
    }
}

/// The chat field keeps the focus of egui while a page has the keyboard. Taking
/// the keyboard from the page must not send the rest of a password there.
fn forget_focus(ctx: &Context) {
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
}

/// Whether the key button may stand beside a page. A local page or one without
/// `https` may come from an agent, which could then read what is filled in. A
/// frame of another site would get a login while the address names this one.
#[cfg(target_os = "macos")]
fn may_fill(page: &str, frame: &str) -> bool {
    let site = Site::of(page);
    page.starts_with("https://")
        && frame.starts_with("https://")
        && !crate::blocklist::local(page)
        && site.is_some()
        && site == Site::of(frame)
}

/// Physical pixels for a native view, or nothing when it is hidden or squeezed out.
pub(super) fn pixels(ctx: &Context, area: Option<Rect>) -> Option<[i32; 4]> {
    let scale = ctx.pixels_per_point();
    area.filter(|r| r.width() > 4. && r.height() > 4.)
        .map(|r| [r.left(), r.top(), r.right(), r.bottom()].map(|n| (n * scale).round() as i32))
}

pub(super) fn allowed(url: &url::Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
}
fn web_url(url: &str) -> bool {
    !url.chars().any(char::is_control) && url::Url::parse(url).is_ok_and(|u| allowed(&u))
}

/// Whether WebKit refuses the port of this address. Before macOS 27 it can show
/// an empty page then and say nothing. These are the ports of the Fetch standard
/// and 0, as in `portAllowed` of WebKit's URL.cpp.
#[cfg(target_os = "macos")]
fn blocked_port(url: &str) -> bool {
    #[rustfmt::skip]
    const BLOCKED: [u16; 83] = [
        0, 1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95,
        101, 102, 103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179,
        389, 427, 465, 512, 513, 514, 515, 526, 530, 531, 532, 540, 548, 554, 556, 563, 587, 601,
        636, 989, 990, 993, 995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000, 6566,
        6665, 6666, 6667, 6668, 6669, 6679, 6697, 10080,
    ];
    let port = url::Url::parse(url).ok().and_then(|url| url.port());
    port.is_some_and(|port| BLOCKED.contains(&port))
}

fn browser_shortcut(key: char, shift: bool) -> bool {
    matches!((key, shift), ('t' | 'w' | 'l', false) | ('b', true))
}

#[test]
fn a_page_follows_an_agent_only_where_it_may_go() {
    use crate::{model::Provider, shared::access::Rights};
    use std::sync::Arc;
    let process = Arc::new(());
    let lead = Lead::default();
    let agent = |mode| Agent {
        session: "lead".into(),
        provider: Provider::Claude,
        rights: Rights::of(Provider::Claude, mode),
        local: false,
    };
    let (here, there) = ("https://lead-here.test/", "https://lead-there.test/?q=1");
    // The user's own page goes anywhere.
    assert!(!lead.stops(here, there));
    lead.take(agent("manual"), Arc::downgrade(&process), None);
    assert!(lead.stops(here, there) && !lead.stops(here, "https://lead-here.test/next"));
    lead.take(agent("manual"), Arc::downgrade(&process), Some(there));
    assert!(!lead.stops(here, there) && lead.stops(here, "https://www.lead-there.test/"));
    // One yes also covers the move to the secure address of the same host.
    let (plain, secure) = ("http://lead-once.test/", "https://lead-once.test/");
    lead.take(agent("manual"), Arc::downgrade(&process), Some(plain));
    assert!(!lead.stops(here, secure) && lead.stops(here, "https://lead-once.test:8443/"));
    lead.take(agent("manual"), Arc::downgrade(&process), Some(secure));
    assert!(lead.stops(here, plain));
    lead.take(agent("manual"), Arc::downgrade(&process), Some(there));
    shared::lock(Site::of(there).unwrap(), false);
    assert!(lead.stops(here, there));
    shared::let_in_again(&Site::of(there).unwrap(), true);
    lead.take(agent("bypassPermissions"), Arc::downgrade(&process), None);
    assert!(!lead.stops(here, there));
    lead.update(|_| agent("manual"));
    assert!(lead.stops(here, there));
    lead.end();
    assert!(!lead.stops(here, there));
    // It also ends by itself after a while, and not before.
    lead.take(agent("manual"), Arc::downgrade(&process), None);
    let ago = |secs| Instant::now().checked_sub(Duration::from_secs(secs));
    if let (Some(soon), Some(late)) = (ago(50), ago(61)) {
        for (since, stops) in [(soon, true), (late, false)] {
            lead.0.borrow_mut().as_mut().unwrap().since = since;
            assert_eq!(lead.stops(here, there), stops);
        }
    }
    lead.take(agent("manual"), Arc::downgrade(&process), None);
    drop(process);
    assert!(!lead.stops(here, there));
}

#[test]
fn agents_click_and_type_nothing_beside_a_password_field_and_do_nothing_there_on_windows() {
    let click = Action::Click {
        selector: "#show".into(),
    };
    let fill = Action::Type {
        selector: "#note".into(),
        text: "hello".into(),
    };
    let [clean, hidden, foreign, shown] = ["0", "\"2\"", "4", "18"].map(|s| Seen::read(s).unwrap());
    for action in [&Action::Screenshot, &Action::Inspect, &click, &fill] {
        let refused = |seen: Seen, strict| seen.refusal(action, strict).is_some();
        for strict in [false, true] {
            assert!(!refused(clean, strict));
            assert_eq!(refused(hidden, strict), strict);
            assert_eq!(
                refused(shown, strict),
                strict || [&click, &fill].contains(&action)
            );
        }
        assert!(!refused(foreign, false));
        assert_eq!(refused(foreign, true), *action == Action::Screenshot);
    }
    assert!(Seen::read("7").unwrap().password);
    assert!(Seen::read("10").unwrap().filled);
    for answer in ["", "null", "32", "-1", "{}"] {
        assert_eq!(Seen::read(answer), None, "{answer}");
    }
}

#[test]
fn a_taken_keyboard_does_not_go_on_in_the_chat_field() {
    let ctx = Context::default();
    let chat = eframe::egui::Id::new("chat field");
    ctx.memory_mut(|m| m.request_focus(chat));
    assert_eq!(ctx.memory(|m| m.focused()), Some(chat));
    forget_focus(&ctx);
    assert_eq!(ctx.memory(|m| m.focused()), None);
}

#[cfg(target_os = "macos")]
#[test]
fn a_login_is_offered_only_on_the_https_page_that_the_address_names() {
    let page = "https://login.shop.example/sign-in";
    for frame in ["https://login.shop.example", "https://id.shop.example"] {
        assert!(may_fill(page, frame), "{frame}");
    }
    for (page, frame) in [
        (page, "https://ads.example"),
        (page, "http://login.shop.example"),
        (page, "null://"),
        ("http://login.shop.example/", "http://login.shop.example"),
        ("https://localhost:8443/", "https://localhost"),
        ("https://app.localhost/", "https://app.localhost"),
        ("https://127.0.0.1/", "https://127.0.0.1"),
        ("https://192.168.1.4/", "https://192.168.1.4"),
        ("https://news.co.uk/", "https://bank.co.uk"),
        ("", ""),
    ] {
        assert!(!may_fill(page, frame), "{page} {frame}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn ports_that_webkit_refuses() {
    for port in [0, 1, 22, 6000, 10080] {
        assert!(blocked_port(&format!("http://127.0.0.1:{port}/")), "{port}");
    }
    for address in [
        "http://127.0.0.1/",
        "http://127.0.0.1:80/",
        "https://example.org:443/",
        "http://localhost:3000/",
        "http://localhost:8080/?at=127.0.0.1:1",
        "https://localhost:8443/",
    ] {
        assert!(!blocked_port(address), "{address}");
    }
}

#[test]
fn web_addresses_only() {
    assert!(web_url("http://127.0.0.1:8080/hello"));
    assert!(web_url("HTTPS://example.org?q=one"));
    for url in [
        "file:///C:/test.txt",
        "javascript:alert(1)",
        "mailto:user@example.org",
        "ms-settings:privacy",
        "data:text/html,test",
        "https://",
        "https://example.org/\0spoof",
        "https://name:password@example.org",
        "https://:password@example.org",
        "https://example.org/\nnext",
    ] {
        assert!(!web_url(url), "{url}");
    }
}
