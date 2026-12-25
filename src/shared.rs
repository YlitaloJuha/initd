//! What agents may touch in the shared browser. No UI and no web view here.
//!
//! Once a password is entered on a site, agents have no access to that site
//! until the user lets them in again. This holds in every tab and session, for
//! every agent and in every permission mode. An answer the user gave earlier
//! counts only after [`may_touch`] has said yes.
//!
//! A sign-in survives a restart, so the names of the closed sites do as well.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fmt, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use url::{Host, Url};

/// The addresses that a password closes together: all that share the last two
/// parts of the name, on every port. A local or numeric address stands for its
/// whole host. Endings such as `co.uk` close more than they need to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
    /// The saved list could not be read, so any site may have been closed.
    Unreadable,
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
            Self::Unreadable => {
                "initd could not read which sites are closed after a password, so this site is \
                 closed to agents. Do not retry. Only the user can let agents in again, in \
                 Browser settings."
            }
        })
    }
}

/// What is saved: names of sites and nothing else.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    closed: BTreeSet<Site>,
    /// Set once a list could not be read. Then only these sites are open.
    only_open: Option<BTreeSet<Site>>,
}

impl List {
    fn read(path: &Path) -> Result<Self> {
        let text = match fs::read(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            text => text?,
        };
        let list: Self = serde_json::from_slice(&text)?;
        for site in list.closed.iter().chain(list.only_open.iter().flatten()) {
            ensure!(
                Site::of(&format!("http://{site}/")).as_ref() == Some(site),
                "Not the name of a site"
            );
        }
        Ok(list)
    }
}

struct Locks {
    list: List,
    path: Option<PathBuf>,
    /// When to try again after a change that is not on disk.
    unsaved: Option<Instant>,
}

impl Locks {
    fn open(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let list = List::read(&path).unwrap_or_else(|_| List {
            only_open: Some(BTreeSet::new()),
            ..List::default()
        });
        Self {
            list,
            path: Some(path),
            unsaved: None,
        }
    }
    fn lock(&mut self, site: Site) {
        if self.list.closed.insert(site) {
            let _ = self.save();
        }
    }
    fn let_in_again(&mut self, site: &Site) {
        self.list.closed.remove(site);
        if let Some(open) = &mut self.list.only_open {
            open.insert(site.clone());
        }
        let _ = self.save();
    }
    fn save(&mut self) -> Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let write = || {
            let dir = path.parent().context("No folder")?;
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(&serde_json::to_vec(&self.list)?)?;
            file.as_file().sync_all()?;
            file.persist(path)?;
            Ok(())
        };
        let result: Result<()> = write();
        self.unsaved = result.is_err().then(Instant::now);
        result.context("Could not save which sites are closed to agents")
    }
    fn may_touch(&self, site: Option<&Site>, page: Page) -> Result<(), Refusal> {
        if page == Page::Password {
            Err(Refusal::Password)
        } else if site.is_some_and(|site| self.list.closed.contains(site)) {
            Err(Refusal::Locked)
        } else if let (Some(site), Some(open)) = (site, &self.list.only_open)
            && !open.contains(site)
        {
            Err(Refusal::Unreadable)
        } else if page == Page::Unknown {
            Err(Refusal::Unknown)
        } else {
            Ok(())
        }
    }
}

const FILE: &str = "closed-sites.json";
/// How long to wait before a failed save is tried again.
pub(crate) const RETRY: Duration = Duration::from_secs(5);

// Tabs of all sessions use the same sign-ins, so they share the locks as well.
// Until the saved list is open, every site is closed. Tests start without one.
static LOCKS: Mutex<Locks> = Mutex::new(Locks {
    list: List {
        closed: BTreeSet::new(),
        only_open: if cfg!(test) {
            None
        } else {
            Some(BTreeSet::new())
        },
    },
    path: None,
    unsaved: None,
});

fn locks() -> MutexGuard<'static, Locks> {
    // A panic elsewhere must not open a site.
    LOCKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads the saved list in the profile folder. Call it before a page can open.
pub(crate) fn open(dir: &Path) {
    *locks() = Locks::open(dir);
}

pub(crate) fn unsaved() -> bool {
    locks().unsaved.is_some()
}

/// Tries a failed save again. Without `now`, only once [`RETRY`] has passed.
pub(crate) fn save_again(now: bool) -> Result<()> {
    let mut locks = locks();
    match locks.unsaved {
        Some(failed) if now || failed.elapsed() >= RETRY => locks.save(),
        _ => Ok(()),
    }
}

/// Every way for an agent to see or touch a page asks this first. That includes
/// tabs in the background, console text and network data.
pub(crate) fn may_touch(site: Option<&Site>, page: Page) -> Result<(), Refusal> {
    locks().may_touch(site, page)
}

pub(crate) fn lock(site: Site) {
    locks().lock(site);
}

/// Only for the user's own click.
pub(crate) fn let_in_again(site: &Site) {
    locks().let_in_again(site);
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

    fn empty() -> Locks {
        Locks {
            list: List::default(),
            path: None,
            unsaved: None,
        }
    }

    #[test]
    fn a_password_closes_its_site_and_no_other_until_the_user_opens_it() {
        let mut locks = empty();
        let login = site("https://accounts.example.org/");
        let app = site("https://app.example.org/");
        let other = site("https://example.net/");
        assert_eq!(locks.may_touch(Some(&app), Page::Clean), Ok(()));
        locks.lock(login.clone());
        assert_eq!(
            locks.may_touch(Some(&app), Page::Clean),
            Err(Refusal::Locked)
        );
        assert_eq!(locks.may_touch(Some(&other), Page::Clean), Ok(()));
        locks.let_in_again(&login);
        assert_eq!(locks.may_touch(Some(&app), Page::Clean), Ok(()));
    }

    #[test]
    fn a_page_with_a_password_stays_closed_on_an_open_site() {
        let locks = empty();
        let app = site("https://app.example.org/");
        for site in [Some(&app), None] {
            assert_eq!(
                locks.may_touch(site, Page::Password),
                Err(Refusal::Password)
            );
            assert_eq!(locks.may_touch(site, Page::Unknown), Err(Refusal::Unknown));
        }
    }

    #[test]
    fn a_closed_site_is_still_closed_after_a_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let bank = site("https://login.bank.test/account?user=demo");
        let shop = site("http://localhost:3000/");
        let other = site("https://other.test/");
        let mut locks = Locks::open(dir.path());
        assert_eq!(locks.may_touch(Some(&bank), Page::Clean), Ok(()));
        locks.lock(bank.clone());
        locks.lock(shop.clone());
        // Only the names are saved.
        let text = fs::read_to_string(dir.path().join(FILE))?;
        assert_eq!(
            text,
            r#"{"closed":["bank.test","localhost"],"only_open":null}"#
        );

        let mut locks = Locks::open(dir.path());
        for site in [&bank, &shop] {
            assert_eq!(
                locks.may_touch(Some(site), Page::Clean),
                Err(Refusal::Locked)
            );
        }
        assert_eq!(locks.may_touch(Some(&other), Page::Clean), Ok(()));
        locks.let_in_again(&bank);

        let locks = Locks::open(dir.path());
        assert_eq!(locks.may_touch(Some(&bank), Page::Clean), Ok(()));
        assert_eq!(
            locks.may_touch(Some(&shop), Page::Clean),
            Err(Refusal::Locked)
        );
        Ok(())
    }

    #[test]
    fn a_list_that_cannot_be_read_closes_every_site() -> Result<()> {
        let [a, b] = ["https://a.test/", "https://b.test/"].map(site);
        for damaged in [
            Some(""),
            Some("{"),
            Some("[]"),
            Some("{}"),
            Some(r#"{"closed":["https://a.test/x"],"only_open":null}"#),
            Some(r#"{"closed":[],"only_open":null,"later":1}"#),
            // A folder in its place cannot be read or replaced.
            None,
        ] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join(FILE);
            match damaged {
                Some(text) => fs::write(&path, text)?,
                None => fs::create_dir(&path)?,
            }
            let mut locks = Locks::open(dir.path());
            for site in [&a, &b] {
                assert_eq!(
                    locks.may_touch(Some(site), Page::Clean),
                    Err(Refusal::Unreadable),
                    "{damaged:?}"
                );
            }
            // One press opens one site, also after the next restart.
            locks.let_in_again(&a);
            assert_eq!(locks.may_touch(Some(&a), Page::Clean), Ok(()));
            assert_eq!(locks.unsaved.is_some(), damaged.is_none());
            let mut locks = Locks::open(dir.path());
            assert_eq!(
                locks.may_touch(Some(&a), Page::Clean).is_ok(),
                damaged.is_some()
            );
            assert_eq!(
                locks.may_touch(Some(&b), Page::Clean),
                Err(Refusal::Unreadable)
            );
            locks.lock(a.clone());
            assert_eq!(locks.may_touch(Some(&a), Page::Clean), Err(Refusal::Locked));
        }
        Ok(())
    }

    #[test]
    fn a_failed_save_keeps_the_site_closed_and_is_tried_again() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let bank = site("https://bank.test/");
        let mut locks = Locks::open(dir.path());
        let path = dir.path().join(FILE);
        fs::create_dir(&path)?;
        locks.lock(bank.clone());
        assert!(locks.unsaved.is_some() && locks.save().is_err());
        assert_eq!(
            locks.may_touch(Some(&bank), Page::Clean),
            Err(Refusal::Locked)
        );
        fs::remove_dir(&path)?;
        locks.save()?;
        assert!(locks.unsaved.is_none());
        assert_eq!(
            Locks::open(dir.path()).may_touch(Some(&bank), Page::Clean),
            Err(Refusal::Locked)
        );
        Ok(())
    }
}
