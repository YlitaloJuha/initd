//! What agents may touch in the shared browser. No UI and no web view here.
//!
//! Once a password is entered on a site, agents have no access to that site
//! until the user lets them in again. This holds in every tab and session, for
//! every agent and in every permission mode. An answer the user gave earlier
//! counts only after [`may_touch`] has said yes.
use std::{
    collections::BTreeSet,
    fmt,
    sync::{Mutex, MutexGuard, PoisonError},
};
use url::{Host, Url};

/// The addresses that a password closes together: all that share the last two
/// parts of the name, on every port. A local or numeric address stands for its
/// whole host. Endings such as `co.uk` close more than they need to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Site(String);

impl Site {
    pub(crate) fn of(address: &str) -> Option<Self> {
        let url = Url::parse(address).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let name = match url.host()? {
            Host::Domain(name) => name.trim_end_matches('.'),
            _ => return url.host_str().map(|host| Self(host.to_owned())),
        };
        if name.is_empty() {
            return None;
        }
        let local = name == "localhost" || name.ends_with(".localhost");
        let start = match name.rmatch_indices('.').nth(1) {
            Some((dot, _)) if !local => dot + 1,
            _ => 0,
        };
        Some(Self(name[start..].to_owned()))
    }
}

impl fmt::Display for Site {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What the watch script has said about the page in a tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    /// Nothing yet. Every page starts like this, also one that Back returns to.
    #[default]
    Unknown,
    Clean,
    /// A password was entered here. It stays true for as long as the page lives.
    Password,
}

/// Why an agent gets nothing. The text goes to the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Unknown,
    Password,
    Locked,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Unknown => "The page is not ready yet. Try again once it has loaded.",
            Self::Password => {
                "A password was entered on this page, so it is closed to agents. Do not retry. \
                 Only the user can let agents in again, in Browser settings."
            }
            Self::Locked => {
                "A password was entered on this site, so it is closed to agents in every tab. \
                 Do not retry. Only the user can let agents in again, in Browser settings."
            }
        })
    }
}

#[derive(Default)]
struct Locks(BTreeSet<Site>);

impl Locks {
    fn may_touch(&self, site: Option<&Site>, page: Page) -> Result<(), Refusal> {
        if page == Page::Password {
            Err(Refusal::Password)
        } else if site.is_some_and(|site| self.0.contains(site)) {
            Err(Refusal::Locked)
        } else if page == Page::Unknown {
            Err(Refusal::Unknown)
        } else {
            Ok(())
        }
    }
}

// Tabs of all sessions use the same sign-ins, so they share the locks as well.
// After a restart nothing is shared with an agent, so nothing is saved.
static LOCKS: Mutex<Locks> = Mutex::new(Locks(BTreeSet::new()));

fn locks() -> MutexGuard<'static, Locks> {
    // A panic elsewhere must not open a site.
    LOCKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every way for an agent to see or touch a page asks this first. That includes
/// tabs in the background, console text and network data.
pub(crate) fn may_touch(site: Option<&Site>, page: Page) -> Result<(), Refusal> {
    locks().may_touch(site, page)
}

pub(crate) fn lock(site: Site) {
    locks().0.insert(site);
}

/// Only for the user's own click.
pub(crate) fn let_in_again(site: &Site) {
    locks().0.remove(site);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(address: &str) -> Site {
        Site::of(address).unwrap()
    }

    #[test]
    fn a_site_is_the_last_two_parts_of_a_name_or_a_whole_local_host() {
        for (address, name) in [
            ("https://example.org/sign-in?next=/", "example.org"),
            ("https://accounts.example.org:8443/", "example.org"),
            ("http://A.B.Example.ORG./", "example.org"),
            ("https://intranet/", "intranet"),
            ("http://localhost:5173/", "localhost"),
            ("http://shop.demo.localhost:3000/", "shop.demo.localhost"),
            ("http://127.0.0.1:8080/", "127.0.0.1"),
            ("http://192.168.1.20/", "192.168.1.20"),
            ("http://[::1]:3000/", "[::1]"),
            ("https://\u{435}xample.org/", "xn--xample-2of.org"),
            ("https://example.org.pay.test/", "pay.test"),
        ] {
            assert_eq!(site(address).to_string(), name, "{address}");
        }
        for address in ["about:blank", "data:text/html,x", "file:///a", "", "null"] {
            assert_eq!(Site::of(address), None, "{address}");
        }
    }

    #[test]
    fn a_password_closes_its_site_and_no_other_until_the_user_opens_it() {
        let mut locks = Locks::default();
        let login = site("https://accounts.example.org/");
        let app = site("https://app.example.org/");
        let other = site("https://example.net/");
        assert_eq!(locks.may_touch(Some(&app), Page::Clean), Ok(()));
        locks.0.insert(login.clone());
        assert_eq!(
            locks.may_touch(Some(&app), Page::Clean),
            Err(Refusal::Locked)
        );
        assert_eq!(locks.may_touch(Some(&other), Page::Clean), Ok(()));
        locks.0.remove(&login);
        assert_eq!(locks.may_touch(Some(&app), Page::Clean), Ok(()));
    }

    #[test]
    fn a_page_with_a_password_stays_closed_on_an_open_site() {
        let locks = Locks::default();
        let app = site("https://app.example.org/");
        for site in [Some(&app), None] {
            assert_eq!(
                locks.may_touch(site, Page::Password),
                Err(Refusal::Password)
            );
            assert_eq!(locks.may_touch(site, Page::Unknown), Err(Refusal::Unknown));
        }
    }
}
