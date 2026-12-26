//! An agent's action on a page and a site where a password was entered. There
//! is no web view here, so each test plays its part. Every test has its own
//! site, because all tabs share the locks.
use super::*;
use crate::browser_tools::Asked;

const CLEAN: Event = Event::Watch { password: false };
const PASSWORD: Event = Event::Watch { password: true };

fn every_action() -> Vec<Task> {
    let selector = || "#pay".to_owned();
    let all = vec![
        Task::Inspect,
        Task::Screenshot,
        Task::Navigate {
            url: "https://elsewhere.test/".into(),
        },
        Task::Click {
            selector: selector(),
        },
        Task::Type {
            selector: selector(),
            text: "hello".into(),
        },
        Task::Scroll { x: 0, y: 9 },
    ];
    // A new action has to be added above before this compiles again.
    for action in &all {
        match action {
            Task::Inspect
            | Task::Screenshot
            | Task::Navigate { .. }
            | Task::Click { .. }
            | Task::Type { .. }
            | Task::Scroll { .. } => {}
        }
    }
    all
}

struct Tab(Browser, Context);
impl Tab {
    fn on(address: &str) -> Self {
        let mut tab = Self(Browser::new(String::new()), Context::default());
        tab.0.ready = true;
        tab.open(address);
        tab.send(CLEAN);
        tab
    }
    fn open(&mut self, address: &str) {
        self.send(Event::Source(address.into()));
        self.send(Event::Opened(address.into()));
    }
    fn send(&mut self, event: Event) {
        assert!(self.0.event(&self.1, event, false).is_none());
    }
    fn allow(&mut self, action: Task) -> Asked {
        let (request, asked) = Asked::new(action);
        self.0.allow(request);
        asked
    }
    /// Answers the check that is under way.
    fn check(&mut self, bits: &str) {
        let seen = Seen::read(bits).unwrap();
        self.send(Event::Checked(self.0.serial, Ok(seen)));
    }
}

fn site(address: &str) -> Site {
    Site::of(address).unwrap()
}

#[test]
fn no_action_reaches_a_page_or_site_with_a_password() {
    let address = "https://every-action.test/pay";
    for action in every_action() {
        let mut tab = Tab::on(address);
        tab.send(PASSWORD);
        let asked = tab.allow(action.clone());
        assert_eq!(asked.answer(), Err(Refusal::Password.to_string()));
        assert!(tab.0.running.is_none(), "{action:?}");

        shared::lock(site(address), true);
        let mut other = Tab::on("https://app.every-action.test:8443/");
        let asked = other.allow(action.clone());
        assert_eq!(asked.answer(), Err(Refusal::Locked.to_string()));
        assert!(other.0.running.is_none(), "{action:?}");
        shared::let_in_again(&site(address));

        // Before the script has spoken, an agent may only go elsewhere.
        let mut early = Tab::on(address);
        early.open(address);
        let asked = early.allow(action.clone());
        if matches!(action, Task::Navigate { .. }) {
            assert!(asked.answer().is_ok());
        } else {
            assert_eq!(asked.answer(), Err(Refusal::Unknown.to_string()));
        }
    }
}

#[test]
fn an_agent_cannot_open_a_closed_site_from_another_one() {
    shared::lock(site("https://navigate-target.test/"), true);
    let mut tab = Tab::on("https://navigate-from.test/");
    let url = "https://login.navigate-target.test/".into();
    let asked = tab.allow(Task::Navigate { url });
    assert_eq!(asked.answer(), Err(Refusal::Locked.to_string()));
    assert_eq!(tab.0.source, "https://navigate-from.test/");
}

#[test]
fn what_was_read_is_checked_again_before_it_is_handed_over() {
    let mut tab = Tab::on("https://check-again.test/");
    let page = || Event::Script(2, Ok(json!({"text":"hello"}).to_string()));
    let asked = tab.allow(Task::Inspect);
    tab.check("2");
    // The Windows rule closes a page with an empty field at once.
    if cfg!(windows) {
        assert!(asked.answer().is_err());
        return;
    }
    tab.send(page());
    assert!(asked.waiting());
    tab.check("0");
    assert!(asked.answer().unwrap().contains("hello"));

    // A password typed while the picture was taken.
    let asked = tab.allow(Task::Screenshot);
    tab.check("0");
    tab.send(Event::Screenshot(tab.0.serial, Ok(vec![1, 2, 3])));
    assert!(asked.waiting());
    tab.check("1");
    assert_eq!(asked.answer(), Err(Refusal::Password.to_string()));
    let same_site = Some(site("https://www.check-again.test/"));
    assert_eq!(
        shared::may_touch(same_site.as_ref(), Page::Clean),
        Err(Refusal::Locked)
    );
}

#[test]
fn a_session_only_tab_does_not_leave_the_name_of_its_site() {
    for (address, private) in [
        ("https://private-tab.test/", true),
        ("https://ordinary-tab.test/", false),
    ] {
        let mut tab = Tab::on(address);
        tab.0.session_cookies = private;
        let _asked = tab.allow(Task::Screenshot);
        tab.check("1");
        assert_eq!(
            shared::may_touch(Some(&site(address)), Page::Clean),
            Err(Refusal::Locked)
        );
        assert_eq!(shared::kept(&site(address)), !private);
    }
}

#[test]
fn a_result_that_arrives_after_a_password_is_thrown_away() {
    for action in [Task::Screenshot, Task::Inspect] {
        let mut tab = Tab::on("https://late-result.test/");
        let asked = tab.allow(action);
        tab.check("0");
        let seq = tab.0.serial;
        tab.send(PASSWORD);
        assert_eq!(asked.answer(), Err(Refusal::Password.to_string()));
        tab.send(Event::Screenshot(seq, Ok(vec![1])));
        tab.send(Event::Script(seq, Ok("{}".into())));
        assert!(tab.0.running.is_none());
    }
}

#[test]
fn a_page_that_back_returns_to_is_closed_even_on_an_open_site() {
    let address = "https://back-again.test/login";
    let mut tab = Tab::on(address);
    tab.send(PASSWORD);
    // A change of the address inside the page is still the same page.
    tab.send(Event::Source("https://back-again.test/login#next".into()));
    assert_eq!(tab.0.closed(), Some(Refusal::Password));
    tab.open("https://back-again.test/home");
    tab.send(CLEAN);
    assert_eq!(tab.0.closed(), None);
    tab.open(address);
    assert_eq!(tab.0.may_touch(), Err(Refusal::Unknown));
    // A frame reports before the page around it.
    tab.send(PASSWORD);
    tab.send(CLEAN);
    shared::let_in_again(&site(address));
    let asked = tab.allow(Task::Screenshot);
    assert_eq!(asked.answer(), Err(Refusal::Password.to_string()));
}

#[test]
fn a_password_from_the_page_itself_closes_only_that_page() {
    let address = "https://demo-login.test/login";
    let mut tab = Tab::on(address);
    let asked = tab.allow(Task::Screenshot);
    tab.check("8");
    // The Windows rule has a reason of its own, and is not stricter here.
    assert_eq!(asked.answer(), Err(Refusal::Filled.to_string()));
    assert_eq!(tab.0.closed(), None);
    assert_eq!(shared::may_touch(Some(&site(address)), Page::Clean), Ok(()));
    for action in every_action() {
        let leaves = matches!(action, Task::Navigate { .. });
        let asked = tab.allow(action);
        if !leaves {
            // The password is still there.
            tab.check("8");
        }
        assert!(asked.answer().is_ok() == leaves);
    }
    // The user types over it.
    tab.send(PASSWORD);
    assert_eq!(tab.0.closed(), Some(Refusal::Password));
    tab.open("https://demo-login.test/home");
    tab.send(CLEAN);
    assert!(tab.allow(Task::Inspect).waiting());
}

#[test]
fn a_page_opens_again_once_its_own_password_is_gone() {
    let mut tab = Tab::on("https://demo-dashboard.test/login");
    let asked = tab.allow(Task::Scroll { x: 0, y: 9 });
    tab.check("8");
    assert_eq!(asked.answer(), Err(Refusal::Filled.to_string()));
    // It is still there, so nothing runs on the page.
    let asked = tab.allow(Task::Scroll { x: 0, y: 9 });
    tab.check("8");
    assert_eq!(asked.answer(), Err(Refusal::Filled.to_string()));
    let asked = tab.allow(Task::Scroll { x: 0, y: 9 });
    tab.check("0");
    assert!(
        asked.waiting()
            && matches!(
                tab.0.running,
                Some(Running {
                    step: Step::Act,
                    ..
                })
            )
    );
    // A page with an entered password never opens again.
    tab.send(PASSWORD);
    let asked = tab.allow(Task::Inspect);
    assert_eq!(asked.answer(), Err(Refusal::Password.to_string()));
}

#[test]
fn an_agent_cannot_press_show_password_before_anything_is_typed() {
    let mut tab = Tab::on("https://show-password.test/login");
    let click = || Task::Click {
        selector: "#show".into(),
    };
    let asked = tab.allow(click());
    tab.check("18");
    assert!(asked.answer().is_err() && tab.0.running.is_none());
    // A login box that nobody has opened does not get in the way on macOS.
    let asked = tab.allow(click());
    tab.check("2");
    assert_eq!(asked.waiting(), !cfg!(windows));
}

#[test]
fn an_action_that_moves_the_keyboard_or_the_page_takes_it_from_the_page_first() {
    for action in every_action() {
        let mut tab = Tab::on("https://takes-keyboard.test/");
        let quiet = matches!(
            action,
            Task::Inspect | Task::Screenshot | Task::Scroll { .. }
        );
        let leaves = matches!(action, Task::Navigate { .. });
        let _asked = tab.allow(action.clone());
        if !leaves {
            // Not for an action that the check may still refuse.
            assert_eq!(tab.0.taken, 0, "{action:?}");
            tab.check("0");
        }
        assert_eq!(tab.0.taken, usize::from(!quiet), "{action:?}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn agents_do_nothing_while_the_user_chooses_a_login() {
    let mut tab = Tab::on("https://choosing-login.test/");
    let running = tab.allow(Task::Type {
        selector: "#note".into(),
        text: "hello".into(),
    });
    tab.send(Event::Login(true));
    // A selected field alone changes nothing.
    assert!(running.waiting());
    tab.send(Event::Choosing(true));
    assert_eq!(running.answer(), Err(CHOOSING.into()));
    for action in every_action() {
        assert_eq!(tab.allow(action).answer(), Err(CHOOSING.into()));
    }
    assert!(tab.0.running.is_none() && tab.0.source.contains("choosing-login"));
    tab.send(Event::Choosing(false));
    assert!(tab.allow(Task::Inspect).waiting());
}

#[test]
fn a_page_still_loading_does_not_lend_its_name_to_the_one_on_show() {
    let mut tab = Tab::on("https://on-show.test/");
    // WebKit names the next page as soon as it starts to load.
    tab.send(Event::Source("https://coming-next.test/".into()));
    assert_eq!(tab.0.site(), Some(site("https://on-show.test/")));
}
