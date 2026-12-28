//! What an agent may do without a question, and when initd asks. The password
//! lock comes first: none of this counts on a site that is closed to agents.
//!
//! Answers live only as long as initd runs.
use super::{Page, Site, may_touch};
use crate::model::Provider;
use std::{
    collections::BTreeSet,
    fmt,
    sync::{Mutex, MutexGuard, PoisonError},
};
use url::{Host, Url};

/// What one answer covers: an exact scheme, host and port, or all pages that
/// this computer serves to itself.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Place {
    Local,
    Web(String),
}

impl Place {
    pub(crate) fn of(address: &str) -> Option<Self> {
        let url = Url::parse(address).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let local = match url.host()? {
            Host::Domain(name) => name == "localhost" || name.ends_with(".localhost"),
            Host::Ipv4(ip) => ip.is_loopback(),
            Host::Ipv6(ip) => ip.is_loopback(),
        };
        Some(if local {
            Self::Local
        } else {
            Self::Web(url.origin().ascii_serialization())
        })
    }

    /// Whether a yes for this place also counts there. A page may go on from
    /// `http` to `https`, but never back.
    pub(crate) fn covers(&self, other: &Self) -> bool {
        self == other
            || matches!((self, other), (Self::Web(a), Self::Web(b))
            if a.strip_prefix("http://").is_some_and(|host| {
                !with_port(host) && b.strip_prefix("https://") == Some(host)
            }))
    }

    fn in_site(&self, site: &Site) -> bool {
        match self {
            Self::Local => Self::of(&format!("http://{site}/")) == Some(Self::Local),
            Self::Web(origin) => Site::of(origin).as_ref() == Some(site),
        }
    }
}

/// An origin leaves out the normal port of its scheme.
fn with_port(host: &str) -> bool {
    host.rsplit_once(':')
        .is_some_and(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Local => "local pages",
            Self::Web(origin) => origin,
        })
    }
}

/// What a permission mode of a CLI means for the browser. The CLIs do not hold
/// these tools back themselves, not even in a mode that denies or only reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rights {
    /// Reads and moves without a question.
    pub free: bool,
    /// The user can be asked.
    ask: bool,
    /// Pages can be clicked and filled in.
    act: bool,
}

impl Rights {
    pub(crate) fn of(provider: Provider, mode: &str) -> Self {
        let (free, ask, act) = match (provider, mode) {
            (Provider::Claude, "bypassPermissions") | (Provider::Codex, "danger-full-access") => {
                (true, true, true)
            }
            (Provider::Claude, "manual" | "acceptEdits" | "auto")
            | (Provider::Codex, "untrusted" | "on-request") => (false, true, true),
            (Provider::Claude, "plan") | (Provider::Codex, "read-only") => (false, true, false),
            // Deny prompts, and any mode that initd does not know.
            _ => (false, false, true),
        };
        Self { free, ask, act }
    }

    /// Whether clicking and typing need no question either. On Windows nobody
    /// has tried yet that an agent's action leaves the keyboard alone, so
    /// there they always ask.
    pub(crate) fn uses_freely(self, windows: bool) -> bool {
        self.free && self.act && !windows
    }

    /// Only what both modes allow.
    pub(crate) fn stricter(self, other: Self) -> Self {
        Self {
            free: self.free && other.free,
            ask: self.ask && other.ask,
            act: self.act && other.act,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    Read,
    /// Go to an address. It also needs the right to read there.
    Open,
    /// Click or type.
    Use,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Allow,
    /// The address says more than which page to open. It needs no question if
    /// the open page links to it.
    IfLinked,
    Ask {
        /// The answer can count for the rest of the session.
        session: bool,
    },
    Refuse(String),
}

/// Who asks, as things stand at this moment.
#[derive(Clone, Debug)]
pub(crate) struct Agent {
    pub session: String,
    pub provider: Provider,
    pub rights: Rights,
    /// The user lets agents read local pages without a question.
    pub local: bool,
}

impl Agent {
    /// `strict` is for one action that session access does not cover.
    pub(crate) fn decide(&self, need: Need, address: &str, strict: bool) -> Verdict {
        let Some(place) = Place::of(address) else {
            return Verdict::Refuse("Open a web page first.".into());
        };
        let Rights { free, ask, act } = self.rights;
        if need == Need::Use {
            return if !act {
                Verdict::Refuse(
                    "This session is in a mode that only reads, so agents cannot click or type. \
                     Do not retry. The user can choose another mode."
                        .into(),
                )
            } else if !ask {
                Verdict::Refuse(
                    "Clicking and typing need the user's approval, and this session is in a mode \
                     that never asks. Do not retry. The user can choose another mode."
                        .into(),
                )
            } else if self.rights.uses_freely(cfg!(windows)) {
                Verdict::Allow
            } else {
                Verdict::Ask { session: false }
            };
        }
        if free {
            return Verdict::Allow;
        }
        let given = self.may_read(&place);
        if given && !strict {
            let data = place != Place::Local && says_more(address);
            return if need == Need::Open && data {
                Verdict::IfLinked
            } else {
                Verdict::Allow
            };
        }
        if ask {
            return Verdict::Ask { session: !given };
        }
        Verdict::Refuse(format!(
            "You have no access to {place} for this, and this session is in a mode that never \
             asks. Do not retry. The user can choose another mode."
        ))
    }

    fn may_read(&self, place: &Place) -> bool {
        self.local && *place == Place::Local
            || answers().iter().any(|a| {
                a.session == self.session && a.provider == self.provider && a.place.covers(place)
            })
    }

    /// Whether the page `from` may take this agent to another address.
    pub(crate) fn may_follow(&self, from: &str, to: &str) -> bool {
        let Some(place) = Place::of(to) else {
            return false;
        };
        may_touch(Site::of(to).as_ref(), Page::Clean).is_ok()
            && (self.rights.free
                || Place::of(from).is_some_and(|from| from.covers(&place))
                || self.may_read(&place))
    }
}

/// Text in a query or after `#` can carry what the agent read elsewhere.
fn says_more(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| url.query().is_some() || url.fragment().is_some())
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Answer {
    session: String,
    pub provider: Provider,
    pub place: Place,
}

static ANSWERS: Mutex<BTreeSet<Answer>> = Mutex::new(BTreeSet::new());

fn answers() -> MutexGuard<'static, BTreeSet<Answer>> {
    ANSWERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Only for the user's own answer to a question.
pub(crate) fn allow(session: &str, provider: Provider, place: Place) {
    answers().insert(Answer {
        session: session.to_owned(),
        provider,
        place,
    });
}

pub(crate) fn given(session: &str) -> Vec<Answer> {
    answers()
        .iter()
        .filter(|a| a.session == session)
        .cloned()
        .collect()
}

pub(crate) fn remove(answer: &Answer) {
    answers().remove(answer);
}

pub(crate) fn end_session(session: &str) {
    answers().retain(|a| a.session != session);
}

/// The user has stopped this agent.
pub(crate) fn end_agent(session: &str, provider: Provider) {
    answers().retain(|a| a.session != session || a.provider != provider);
}

/// After a password no earlier answer counts, also once the user has let
/// agents in again.
pub(super) fn end_site(site: &Site) {
    answers().retain(|a| !a.place.in_site(site));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BOTH;

    fn agent(session: &str, provider: Provider, mode: &str) -> Agent {
        Agent {
            session: session.into(),
            provider,
            rights: Rights::of(provider, mode),
            local: false,
        }
    }
    fn place(address: &str) -> Place {
        Place::of(address).unwrap()
    }
    const ASK: Verdict = Verdict::Ask { session: true };
    const ASK_ONCE: Verdict = Verdict::Ask { session: false };

    #[test]
    fn every_mode_reads_moves_and_acts_as_the_manual_says() {
        let page = "https://modes.test/docs";
        for provider in BOTH {
            for (mode, name) in provider.modes() {
                let session = format!("modes {mode}");
                let agent = agent(&session, provider, mode);
                let refused = |verdict| matches!(verdict, Verdict::Refuse(_));
                let decide = |need, strict| agent.decide(need, page, strict);
                let free = matches!(*mode, "bypassPermissions" | "danger-full-access");
                let silent = matches!(*mode, "dontAsk" | "never");
                let reader = matches!(*mode, "plan" | "read-only");
                assert_eq!(agent.rights.uses_freely(false), free, "{name}");
                assert!(!agent.rights.uses_freely(true), "{name} on Windows");
                for given in [false, true] {
                    if given {
                        allow(&session, provider, place(page));
                    }
                    for need in [Need::Read, Need::Open] {
                        let verdict = decide(need, false);
                        if free || given {
                            assert_eq!(verdict, Verdict::Allow, "{name}");
                        } else if silent {
                            assert!(refused(verdict), "{name}");
                        } else {
                            assert_eq!(verdict, ASK, "{name}");
                        }
                        let verdict = decide(need, true);
                        if free {
                            assert_eq!(verdict, Verdict::Allow, "{name}");
                        } else if silent {
                            assert!(refused(verdict), "{name}");
                        } else {
                            assert_eq!(verdict, Verdict::Ask { session: !given }, "{name}");
                        }
                    }
                    // No answer lets an agent click or type without a question.
                    for address in [page, "http://localhost:5173/"] {
                        let verdict = agent.decide(Need::Use, address, false);
                        if silent || reader {
                            assert!(refused(verdict), "{name}");
                        } else if free && !cfg!(windows) {
                            assert_eq!(verdict, Verdict::Allow, "{name}");
                        } else {
                            assert_eq!(verdict, ASK_ONCE, "{name}");
                        }
                    }
                }
            }
        }
        assert!(matches!(
            agent("new", Provider::Claude, "later").decide(Need::Read, page, false),
            Verdict::Refuse(_)
        ));
    }

    #[test]
    fn an_answer_counts_for_one_agent_one_session_and_one_exact_site() {
        let (claude, codex) = (Provider::Claude, Provider::Codex);
        allow("exact", claude, place("https://example.test/"));
        let read = |agent: &Agent, address| agent.decide(Need::Read, address, false);
        let mine = agent("exact", claude, "manual");
        for same in ["https://example.test/a", "https://EXAMPLE.test:443/b"] {
            assert_eq!(read(&mine, same), Verdict::Allow, "{same}");
        }
        for other in [
            "http://example.test/",
            "https://example.test:8443/",
            "https://docs.example.test/",
            "https://example.test.evil.test/",
            "https://ex\u{430}mple.test/",
            "https://example.test./",
            "http://localhost/",
        ] {
            assert_eq!(read(&mine, other), ASK, "{other}");
        }
        let page = "https://example.test/";
        assert_eq!(read(&agent("exact", codex, "on-request"), page), ASK);
        assert_eq!(read(&agent("another", claude, "manual"), page), ASK);
        remove(&given("exact")[0]);
        assert_eq!(read(&mine, page), ASK);
        allow("exact", claude, place(page));
        end_session("exact");
        assert_eq!(read(&mine, page), ASK);
    }

    #[test]
    fn a_page_may_move_on_to_https_but_not_back() {
        let provider = Provider::Codex;
        let mine = agent("upgrade", provider, "on-request");
        let read = |address| mine.decide(Need::Read, address, false);
        allow("upgrade", provider, place("http://shop.test/"));
        assert_eq!(read("https://shop.test/"), Verdict::Allow);
        assert_eq!(read("https://shop.test:8443/"), ASK);
        allow("upgrade", provider, place("http://ports.test:8080/"));
        assert_eq!(read("https://ports.test:8080/"), ASK);
        allow("upgrade", provider, place("http://[2001:db8::1]/"));
        assert_eq!(read("https://[2001:db8::1]/"), Verdict::Allow);
        allow("upgrade", provider, place("https://bank.test/"));
        assert_eq!(read("http://bank.test/"), ASK);
        assert!(mine.may_follow("http://start.test/", "https://start.test/next"));
        assert!(!mine.may_follow("https://start.test/", "http://start.test/next"));
    }

    /// A password on a local page ends the answer for local pages in every
    /// session, so tests about that answer run one after the other.
    static LOCAL: Mutex<()> = Mutex::new(());

    #[test]
    fn one_answer_covers_all_local_pages_and_nothing_else() {
        let _alone = LOCAL.lock().unwrap_or_else(PoisonError::into_inner);
        let provider = Provider::Claude;
        let mut mine = agent("local", provider, "manual");
        let local = [
            "http://localhost:3000/",
            "https://localhost/",
            "http://app.localhost:8080/?q=1",
            "http://127.0.0.1/",
            "http://127.9.9.9:81/",
            "http://0x7f.1/",
            "http://[::1]:5173/",
        ];
        let others = [
            "http://192.168.1.20/",
            "http://0.0.0.0/",
            "http://10.0.0.1/",
            "http://localhost.evil.test/",
            "http://mylocalhost/",
            "http://127.0.0.1.evil.test/",
        ];
        for setting in [false, true] {
            mine.local = setting;
            if !setting {
                assert_eq!(mine.decide(Need::Open, local[0], false), ASK);
                allow("local", provider, place(local[0]));
            } else {
                end_session("local");
            }
            for address in local {
                assert_eq!(mine.decide(Need::Open, address, false), Verdict::Allow);
            }
            for address in others {
                assert_eq!(mine.decide(Need::Read, address, false), ASK, "{address}");
            }
        }
    }

    #[test]
    fn an_address_with_data_needs_a_link_or_a_question() {
        let mine = agent("data", Provider::Claude, "plan");
        let address = "https://data.test/search?q=secret";
        assert_eq!(mine.decide(Need::Open, address, false), ASK);
        allow("data", Provider::Claude, place(address));
        for address in [address, "https://data.test/#secret"] {
            let open = |strict| mine.decide(Need::Open, address, strict);
            assert_eq!(open(false), Verdict::IfLinked);
            assert_eq!(open(true), ASK_ONCE);
            // Reading a page that is open already sends nothing.
            assert_eq!(mine.decide(Need::Read, address, false), Verdict::Allow);
        }
        let bypass = agent("data", Provider::Claude, "bypassPermissions");
        assert_eq!(bypass.decide(Need::Open, address, false), Verdict::Allow);
    }

    #[test]
    fn the_stricter_of_two_modes_counts() {
        let of = |mode| Rights::of(Provider::Claude, mode);
        for (a, b, both) in [
            ("bypassPermissions", "manual", "manual"),
            ("bypassPermissions", "plan", "plan"),
            ("manual", "dontAsk", "dontAsk"),
            ("auto", "acceptEdits", "manual"),
        ] {
            assert_eq!(of(a).stricter(of(b)), of(both));
            assert_eq!(of(b).stricter(of(a)), of(both));
        }
        let neither = of("plan").stricter(of("dontAsk"));
        assert!(!neither.free && !neither.ask && !neither.act);
    }

    #[test]
    fn a_password_ends_every_answer_for_its_site() {
        let _alone = LOCAL.lock().unwrap_or_else(PoisonError::into_inner);
        for provider in BOTH {
            for address in [
                "https://accounts.ends-here.test/",
                "https://app.ends-here.test:8443/",
                "https://other-site.test/",
                "http://localhost:3000/",
            ] {
                allow("password", provider, place(address));
            }
        }
        let site = |address| Site::of(address).unwrap();
        super::super::lock(site("https://ends-here.test/"), false);
        // One that the user lets in again starts with a question.
        super::super::let_in_again(&site("https://ends-here.test/"), true);
        let left = || given("password").into_iter().map(|a| a.place);
        assert_eq!(left().count(), 4);
        assert!(!left().any(|p| p.in_site(&site("https://ends-here.test/"))));
        end_site(&site("http://127.0.0.1/"));
        assert_eq!(left().count(), BOTH.len());
        assert!(left().all(|p| p == place("https://other-site.test/")));
        end_session("password");
    }

    #[test]
    fn a_locked_site_is_closed_to_every_move() {
        let address = "https://locked-move.test/";
        super::super::lock(Site::of(address).unwrap(), false);
        for mode in ["bypassPermissions", "manual"] {
            let mine = agent("moves", Provider::Claude, mode);
            assert!(!mine.may_follow(address, "https://www.locked-move.test/"));
            assert!(!mine.may_follow("https://start.test/", address));
            assert_eq!(
                mine.may_follow("https://start.test/", "https://elsewhere.test/?q=1"),
                mode != "manual"
            );
            assert!(!mine.may_follow(address, "file:///etc/hosts"));
        }
    }
}
