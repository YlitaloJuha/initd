//! Both native engines expose the same events, navigation policy and accelerators.
use crate::shared::{
    self, Site,
    access::{Agent, Place},
};
use eframe::egui::{Context, Rect};
use std::{
    cell::{Cell, RefCell},
    sync::Weak,
    time::{Duration, Instant},
};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(target_os = "macos", debug_assertions))]
pub(crate) use macos::check::run as check_webview;
#[cfg(target_os = "macos")]
pub(crate) use macos::deliver_control_tab;
#[cfg(target_os = "macos")]
pub(super) use macos::{WebView, clear_website_data};
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(super) use win32::WebView;

/// Website data folder, shared by the Browser and previews in chat.
pub(super) const PROFILE: &str = if cfg!(windows) { "WebView2" } else { "WebKit" };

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
    Loading(bool),
    Source(String),
    Title(String),
    Error(String),
    Script(u64, Result<String, String>),
    Screenshot(u64, Result<Vec<u8>, String>),
    Shortcut(char),
    /// The page wanted to take an agent to this address, where it may not go.
    Stopped(String),
    /// A frame in the page is at this address, or on its way there.
    Framed(String),
}

/// How long an agent leads a page after its last action. Until then the page
/// may only go where the agent may.
const LEAD: Duration = Duration::from_secs(60);

/// The agent whose action the page is following. The web view asks it before
/// anything of another address is loaded.
#[derive(Default)]
pub(super) struct Lead {
    leader: RefCell<Option<Leader>>,
    /// An agent acted while the keyboard was elsewhere, so the page may not
    /// keep it until [`Self::hand_over`].
    borrowed: Cell<bool>,
}
struct Leader {
    agent: Agent,
    process: Weak<()>,
    /// The user allowed this address once.
    once: Option<Place>,
    since: Instant,
}
impl Lead {
    pub(super) fn take(&self, agent: Agent, process: Weak<()>, once: Option<&str>) {
        self.leader.replace(Some(Leader {
            agent,
            process,
            once: once.and_then(Place::of),
            since: Instant::now(),
        }));
    }
    /// The user acts on the page or the toolbar.
    pub(super) fn end(&self) {
        self.leader.take();
    }
    /// The user clicks in the page or opens an address, so the page may also
    /// have the keyboard. A toolbar button says nothing about that.
    pub(super) fn hand_over(&self) {
        self.end();
        self.borrowed.set(false);
    }
    /// A stricter mode or another setting counts at once.
    pub(super) fn update(&self, now: impl FnOnce(&Agent) -> Agent) {
        if let Some(leader) = &mut *self.leader.borrow_mut() {
            leader.agent = now(&leader.agent);
        }
    }
    fn stops(&self, from: &str, to: &str) -> bool {
        let mut leader = self.leader.borrow_mut();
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
        self.leader.borrow().as_ref().map(|l| l.since.elapsed())
    }
}

impl WebView {
    /// Opens an address for an agent. The new page may not take the keyboard
    /// from the chat, and may only go on to where the agent may go.
    pub(super) fn open_for(&self, agent: Agent, process: Weak<()>, address: &str) {
        self.lead().take(agent, process, Some(address));
        self.borrow_keyboard();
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
}
impl Seen {
    pub(super) fn read(answer: &str) -> Option<Self> {
        let bits: u8 = answer.trim_matches('"').parse().ok()?;
        (bits < 16).then_some(Self {
            password: bits & 1 != 0,
            field: bits & 2 != 0,
            foreign: bits & 4 != 0,
            filled: bits & 8 != 0,
        })
    }

    /// On Windows the script shares the page's own world and sees no field that
    /// a frame of another site holds. Until it has a better place, agents do
    /// nothing beside a password field, so none can press Show password first.
    pub(super) fn refusal(self, picture: bool, strict: bool) -> Option<&'static str> {
        if strict && self.field {
            Some("This page has a password field, so it is closed to agents on Windows.")
        } else if strict && picture && self.foreign {
            Some(
                "This page shows a frame of another site, so agents get no screenshot of it on Windows. Use inspect.",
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
    shared::let_in_again(&Site::of(there).unwrap());
    lead.take(agent("bypassPermissions"), Arc::downgrade(&process), None);
    assert!(!lead.stops(here, there));
    lead.update(|_| agent("manual"));
    assert!(lead.stops(here, there));
    lead.end();
    assert!(!lead.stops(here, there));
    lead.take(agent("manual"), Arc::downgrade(&process), None);
    drop(process);
    assert!(!lead.stops(here, there));
}

#[test]
fn only_windows_closes_a_page_for_an_empty_password_field() {
    let [clean, field, foreign] = ["0", "\"2\"", "4"].map(|s| Seen::read(s).unwrap());
    for picture in [false, true] {
        for seen in [clean, field, foreign] {
            assert_eq!(seen.refusal(picture, false), None);
        }
        assert_eq!(clean.refusal(picture, true), None);
        assert!(field.refusal(picture, true).is_some());
        assert_eq!(foreign.refusal(picture, true).is_some(), picture);
    }
    assert!(Seen::read("7").unwrap().password);
    assert!(Seen::read("10").unwrap().filled);
    for answer in ["", "null", "16", "-1", "{}"] {
        assert_eq!(Seen::read(answer), None, "{answer}");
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
