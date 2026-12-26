//! What agents may touch in the shared browser. No UI and no web view here.
//!
//! Once a password is entered on a site, agents have no access to that site
//! until the user lets them in again. This holds in every tab and session, for
//! every agent and in every permission mode. An answer the user gave earlier
//! counts only after [`may_touch`] has said yes. See [`access`] for those.
//!
//! A sign-in survives a restart, so the names of the closed sites do as well.
pub(crate) mod access;
mod endings;
pub(crate) mod outgoing;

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

/// The addresses that a password closes together: all below the same registered
/// name, on every port. A local or numeric address stands for its whole host.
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
        let site = if local { name } else { endings::site(name) };
        Some(Self(site.to_owned()))
    }
}

impl Site {
    /// The site that a saved name belongs to with the endings of this version.
    fn now(&self) -> Result<Self> {
        let address = format!("http://{self}/");
        let url = Url::parse(&address)?;
        ensure!(url.host_str() == Some(&self.0), "Not the name of a site");
        Self::of(&address).context("Not the name of a site")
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
    /// The page came with a password in it. The user did not enter one.
    Filled,
    /// A password was entered here. It stays true for as long as the page lives.
    Password,
}

/// Why an agent gets nothing. The text goes to the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Unknown,
    Filled,
    Password,
    Locked,
    /// The saved list could not be read, so any site may have been closed.
    Unreadable,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Unknown => "The page is not ready yet. Try again once it has loaded.",
            Self::Filled => {
                "This page has filled in a password by itself, so it is closed to agents. The \
                 rest of the site is open. Do not retry on this page."
            }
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
    /// Sites the user let agents into while something wider keeps them closed.
    opened: BTreeSet<Site>,
    /// An earlier list could not be read, so any site may have been in it.
    unreadable: bool,
}

impl List {
    fn read(path: &Path) -> Result<Self> {
        let text = match fs::read(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            text => text?,
        };
        let saved: Self = serde_json::from_slice(&text)?;
        // The endings change with each version of initd. A site may then have a
        // shorter name, which closes more but must not open more.
        let mut list = Self {
            unreadable: saved.unreadable,
            ..Self::default()
        };
        for site in saved.closed {
            list.closed.insert(site.now()?);
        }
        for site in saved.opened {
            if site.now()? == site {
                list.opened.insert(site);
            }
        }
        Ok(list)
    }
}

struct Locks {
    list: List,
    /// From tabs with session-only cookies. These names are never saved.
    passing: BTreeSet<Site>,
    /// What the user let agents into from such a tab. Not saved either.
    let_in: BTreeSet<Site>,
    path: Option<PathBuf>,
    /// When to try again after a change that is not on disk.
    unsaved: Option<Instant>,
}

impl Locks {
    fn open(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let list = List::read(&path).unwrap_or_else(|_| List {
            unreadable: true,
            ..List::default()
        });
        Self {
            list,
            passing: BTreeSet::new(),
            let_in: BTreeSet::new(),
            path: Some(path),
            unsaved: None,
        }
    }
    fn lock(&mut self, site: Site, keep: bool) {
        if !keep {
            self.passing.insert(site);
        } else if self.list.opened.remove(&site) | self.list.closed.insert(site) {
            let _ = self.save();
        }
    }
    fn let_in_again(&mut self, site: &Site, keep: bool) {
        self.passing.remove(site);
        self.let_in.remove(site);
        let mut changed = self.list.closed.remove(site);
        if self.refusal(site).is_some() {
            if keep {
                changed |= self.list.opened.insert(site.clone());
            } else {
                self.let_in.insert(site.clone());
            }
        }
        if changed {
            let _ = self.save();
        }
    }
    /// Without the saved sign-ins the saved names have no use. Tabs with
    /// session-only cookies keep theirs.
    #[cfg(any(test, target_os = "macos"))]
    fn forget(&mut self) -> Result<()> {
        self.list = List::default();
        self.save()
    }
    fn refusal(&self, site: &Site) -> Option<Refusal> {
        let closed = |site: &Site| self.passing.contains(site) || self.list.closed.contains(site);
        if closed(site) {
            return Some(Refusal::Locked);
        }
        if self.list.opened.contains(site) || self.let_in.contains(site) {
            return None;
        }
        // A name saved before initd knew that it is an ending with many owners.
        let mut rest = site.0.as_str();
        while let Some((_, above)) = rest.split_once('.') {
            if endings::is_ending(above) && closed(&Site(above.to_owned())) {
                return Some(Refusal::Locked);
            }
            rest = above;
        }
        self.list.unreadable.then_some(Refusal::Unreadable)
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
    fn save_again(&mut self, now: bool) -> Result<()> {
        match self.unsaved {
            Some(failed) if now || failed.elapsed() >= RETRY => self.save(),
            _ => Ok(()),
        }
    }
    fn may_touch(&self, site: Option<&Site>, page: Page) -> Result<(), Refusal> {
        let site = site.and_then(|site| self.refusal(site));
        match (page, site) {
            (Page::Password, _) => Err(Refusal::Password),
            (_, Some(reason)) => Err(reason),
            (Page::Filled, None) => Err(Refusal::Filled),
            (Page::Unknown, None) => Err(Refusal::Unknown),
            (Page::Clean, None) => Ok(()),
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
        opened: BTreeSet::new(),
        unreadable: !cfg!(test),
    },
    passing: BTreeSet::new(),
    let_in: BTreeSet::new(),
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
    locks().save_again(now)
}

/// Every way for an agent to see or touch a page asks this first. That includes
/// tabs in the background, console text and network data.
pub(crate) fn may_touch(site: Option<&Site>, page: Page) -> Result<(), Refusal> {
    locks().may_touch(site, page)
}

/// Without `keep` the lock ends with initd, as session-only cookies do.
pub(crate) fn lock(site: Site, keep: bool) {
    locks().lock(site.clone(), keep);
    access::end_site(&site);
}

/// Whether the name would be saved.
#[cfg(test)]
pub(crate) fn kept(site: &Site) -> bool {
    let list = &locks().list;
    list.closed.contains(site) || list.opened.contains(site)
}

/// Only for the user's own click. Without `keep` the name is not saved.
pub(crate) fn let_in_again(site: &Site, keep: bool) {
    locks().let_in_again(site, keep);
}

/// Whether [`forget`] would open a site.
#[cfg(target_os = "macos")]
pub(crate) fn remembered() -> bool {
    let locks = locks();
    locks.list.unreadable || !locks.list.closed.is_empty()
}

/// Only for the user's own click, together with the saved sign-ins.
#[cfg(target_os = "macos")]
pub(crate) fn forget() -> Result<()> {
    locks().forget()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(address: &str) -> Site {
        Site::of(address).unwrap()
    }

    #[test]
    fn a_site_is_a_registered_name_or_a_whole_local_host() {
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
            ("https://www.news.co.uk/", "news.co.uk"),
            ("https://bank.co.uk/", "bank.co.uk"),
            ("https://shop.example.com.au/", "example.com.au"),
            ("https://a.demo.github.io/", "demo.github.io"),
            ("https://github.io/", "github.io"),
            ("https://a.b.example.ck/", "b.example.ck"),
            ("https://www.ck/", "www.ck"),
            ("https://a.www.ck/", "www.ck"),
            ("https://a.city.kawasaki.jp/", "city.kawasaki.jp"),
            // Below an ending that is not in the list.
            ("https://a.b.unlisted/", "b.unlisted"),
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
            passing: BTreeSet::new(),
            let_in: BTreeSet::new(),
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
        locks.lock(login.clone(), true);
        assert_eq!(
            locks.may_touch(Some(&app), Page::Clean),
            Err(Refusal::Locked)
        );
        assert_eq!(locks.may_touch(Some(&other), Page::Clean), Ok(()));
        locks.let_in_again(&login, true);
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
            assert_eq!(locks.may_touch(site, Page::Filled), Err(Refusal::Filled));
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
        locks.lock(bank.clone(), true);
        locks.lock(shop.clone(), true);
        // Only the names are saved.
        let text = fs::read_to_string(dir.path().join(FILE))?;
        assert_eq!(
            text,
            r#"{"closed":["bank.test","localhost"],"opened":[],"unreadable":false}"#
        );

        let mut locks = Locks::open(dir.path());
        for site in [&bank, &shop] {
            assert_eq!(
                locks.may_touch(Some(site), Page::Clean),
                Err(Refusal::Locked)
            );
        }
        assert_eq!(locks.may_touch(Some(&other), Page::Clean), Ok(()));
        locks.let_in_again(&bank, true);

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
            Some(r#"{"closed":["https://a.test/x"],"opened":[],"unreadable":false}"#),
            Some(r#"{"closed":[],"opened":[],"unreadable":false,"later":1}"#),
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
            locks.let_in_again(&a, true);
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
            locks.lock(a.clone(), true);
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
        locks.lock(bank.clone(), true);
        assert!(locks.unsaved.is_some() && locks.save_again(true).is_err());
        assert_eq!(
            locks.may_touch(Some(&bank), Page::Clean),
            Err(Refusal::Locked)
        );
        fs::remove_dir(&path)?;
        // Not in every frame, and right away once initd quits.
        locks.unsaved = Some(Instant::now() + RETRY);
        locks.save_again(false)?;
        assert!(locks.unsaved.is_some() && !path.exists());
        locks.save_again(true)?;
        assert!(locks.unsaved.is_none());
        assert_eq!(
            Locks::open(dir.path()).may_touch(Some(&bank), Page::Clean),
            Err(Refusal::Locked)
        );
        Ok(())
    }

    #[test]
    fn letting_agents_in_opens_one_owner_and_no_other() -> Result<()> {
        let [news, bank, other] = [
            "https://news.co.uk/",
            "https://bank.co.uk/",
            "https://other.co.uk/",
        ]
        .map(site);
        let mut locks = empty();
        locks.lock(news.clone(), true);
        locks.lock(bank.clone(), true);
        locks.let_in_again(&news, true);
        assert_eq!(locks.refusal(&news), None);
        assert_eq!(locks.refusal(&bank), Some(Refusal::Locked));

        // A list from before an ending was known, and from before one was dropped.
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join(FILE),
            r#"{"closed":["a.shop.test","co.uk"],"opened":["b.shop.test"],"unreadable":false}"#,
        )?;
        for _ in 0..2 {
            let mut locks = Locks::open(dir.path());
            for site in [&bank, &other, &site("https://shop.test/")] {
                assert_eq!(locks.refusal(site), Some(Refusal::Locked), "{site}");
            }
            locks.let_in_again(&news, true);
            assert_eq!(locks.refusal(&news), None);
        }
        let mut locks = Locks::open(dir.path());
        assert_eq!(locks.refusal(&news), None);
        locks.lock(news.clone(), true);
        assert_eq!(
            Locks::open(dir.path()).refusal(&news),
            Some(Refusal::Locked)
        );
        Ok(())
    }

    #[test]
    fn a_name_from_a_session_only_tab_is_never_saved() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let [private, saved] = ["https://private.test/", "https://saved.test/"].map(site);
        let mut locks = Locks::open(dir.path());
        locks.lock(private.clone(), false);
        assert_eq!(locks.refusal(&private), Some(Refusal::Locked));
        assert!(!dir.path().join(FILE).exists());
        locks.lock(saved.clone(), true);
        assert!(!fs::read_to_string(dir.path().join(FILE))?.contains("private"));

        // Clearing the browser data leaves the cookies of session-only tabs.
        locks.forget()?;
        assert_eq!(locks.refusal(&saved), None);
        assert_eq!(locks.refusal(&private), Some(Refusal::Locked));
        assert_eq!(Locks::open(dir.path()).refusal(&saved), None);
        locks.let_in_again(&private, false);
        assert_eq!(locks.refusal(&private), None);
        assert!(!fs::read_to_string(dir.path().join(FILE))?.contains("private"));
        Ok(())
    }

    #[test]
    fn letting_agents_in_from_a_session_only_tab_does_not_save_the_name() -> Result<()> {
        let [private, saved] = ["https://private.co.uk/", "https://saved.co.uk/"].map(site);
        for (list, reason) in [
            ("{", Refusal::Unreadable),
            (
                r#"{"closed":["co.uk"],"opened":[],"unreadable":false}"#,
                Refusal::Locked,
            ),
        ] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join(FILE);
            fs::write(&path, list)?;
            let mut locks = Locks::open(dir.path());
            assert_eq!(locks.refusal(&private), Some(reason));
            locks.let_in_again(&private, false);
            assert_eq!(locks.refusal(&private), None);
            locks.let_in_again(&saved, true);
            assert_eq!(locks.refusal(&saved), None);
            let text = fs::read_to_string(&path)?;
            assert!(
                text.contains("saved") && !text.contains("private"),
                "{text}"
            );
            assert_eq!(Locks::open(dir.path()).refusal(&private), Some(reason));

            // The next password closes it again, whichever tab it is in.
            for keep in [false, true] {
                locks.lock(private.clone(), keep);
                assert_eq!(locks.refusal(&private), Some(Refusal::Locked));
                locks.let_in_again(&private, false);
                assert_eq!(locks.refusal(&private), None);
            }
            // From an ordinary tab it counts after a restart as well.
            locks.let_in_again(&private, true);
            assert_eq!(Locks::open(dir.path()).refusal(&private), None);
        }
        Ok(())
    }
}
