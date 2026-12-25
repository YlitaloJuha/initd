//! An agent's action on a page and a site where a password was entered. There
//! is no web view here, so each test plays its part. Every test has its own
//! site, because all tabs share the locks.
use super::*;
use crate::browser_tools::Asked;
use crate::shared::access::Rights;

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

/// A shared tab, with the chat where its questions appear.
struct Tab {
    browser: Browser,
    ctx: Context,
    bridge: Bridge,
    session: String,
    provider: Provider,
    /// The mode of the prompt, and the one selected now.
    modes: [&'static str; 2],
    visible: bool,
    local: bool,
    questions: Vec<interaction::Request>,
}
impl Tab {
    fn on(address: &str) -> Self {
        let session = uuid::Uuid::new_v4().to_string();
        let ctx = Context::default();
        let mut tab = Self {
            browser: Browser::new(String::new()),
            bridge: Bridge::new(&session, ctx.clone()).unwrap(),
            ctx,
            session,
            provider: Provider::Claude,
            modes: ["manual"; 2],
            visible: true,
            local: false,
            questions: vec![],
        };
        tab.browser.ready = true;
        tab.open(address);
        tab.send(CLEAN);
        tab
    }
    fn mode(address: &str, provider: Provider, mode: &'static str) -> Self {
        Self {
            provider,
            modes: [mode; 2],
            ..Self::on(address)
        }
    }
    fn open(&mut self, address: &str) {
        self.send(Event::Source(address.into()));
        self.send(Event::Opened(address.into()));
    }
    fn send(&mut self, event: Event) {
        assert!(self.browser.event(&self.ctx, event, false).is_none());
    }
    fn scene(&mut self, act: impl FnOnce(&mut Browser, &Context, &mut Scene)) {
        let questions = &mut self.questions;
        let modes = BOTH.map(|p| Rights::of(p, self.modes[1]));
        let mut scene = Scene {
            bridge: &self.bridge,
            session: &self.session,
            visible: self.visible,
            wait: false,
            modes,
            local: self.local,
            ask: &mut |_, question| {
                questions.push(question);
                true
            },
        };
        act(&mut self.browser, &self.ctx, &mut scene);
        self.questions.retain(|q| !q.withdrawn());
    }
    fn tend(&mut self) {
        self.scene(|browser, ctx, scene| browser.tend(ctx, scene));
    }
    fn ask(&mut self, action: Task) -> Asked {
        let (request, asked) = Asked::new(action, self.provider, self.modes[0]);
        self.scene(|browser, _, scene| browser.consider(request, scene, false));
        asked
    }
    /// An action that the user has said yes to.
    fn allow(&mut self, action: Task) -> Asked {
        let (request, asked) = Asked::new(action, self.provider, self.modes[0]);
        self.scene(|browser, _, scene| browser.consider(request, scene, true));
        asked
    }
    fn say(&mut self, answer: Said) {
        self.questions.remove(0).respond(answer);
        self.tend();
    }
    /// Answers the check that is under way.
    fn check(&mut self, bits: &str) {
        let seen = Seen::read(bits).unwrap();
        self.send(Event::Checked(self.browser.serial, Ok(seen)));
    }
    fn script(&mut self, data: Value) {
        self.send(Event::Script(self.browser.serial, Ok(data.to_string())));
    }
    /// The step that is under way.
    fn step(&self) -> &'static str {
        match self.browser.running.as_ref().map(|r| &r.step) {
            None => "none",
            Some(Step::Check(_)) => "check",
            Some(Step::Probe(_)) => "probe",
            Some(Step::Probed(_)) => "probed",
            Some(Step::Act) => "act",
            Some(Step::CheckAgain(..)) => "check again",
            Some(Step::Settle(..)) => "settle",
        }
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
        assert!(tab.browser.running.is_none(), "{action:?}");

        shared::lock(site(address), true);
        let mut other = Tab::on("https://app.every-action.test:8443/");
        let asked = other.allow(action.clone());
        assert_eq!(asked.answer(), Err(Refusal::Locked.to_string()));
        assert!(other.browser.running.is_none(), "{action:?}");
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
    assert_eq!(tab.browser.source, "https://navigate-from.test/");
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
    tab.send(Event::Screenshot(tab.browser.serial, Ok(vec![1, 2, 3])));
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
        tab.browser.session_cookies = private;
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
        let seq = tab.browser.serial;
        tab.send(PASSWORD);
        assert_eq!(asked.answer(), Err(Refusal::Password.to_string()));
        tab.send(Event::Screenshot(seq, Ok(vec![1])));
        tab.send(Event::Script(seq, Ok("{}".into())));
        assert!(tab.browser.running.is_none());
    }
}

#[test]
fn a_page_that_back_returns_to_is_closed_even_on_an_open_site() {
    let address = "https://back-again.test/login";
    let mut tab = Tab::on(address);
    tab.send(PASSWORD);
    // A change of the address inside the page is still the same page.
    tab.send(Event::Source("https://back-again.test/login#next".into()));
    assert_eq!(tab.browser.closed(), Some(Refusal::Password));
    tab.open("https://back-again.test/home");
    tab.send(CLEAN);
    assert_eq!(tab.browser.closed(), None);
    tab.open(address);
    assert_eq!(tab.browser.may_touch(), Err(Refusal::Unknown));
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
    assert_eq!(tab.browser.closed(), None);
    assert_eq!(shared::may_touch(Some(&site(address)), Page::Clean), Ok(()));
    for action in every_action() {
        let leaves = matches!(action, Task::Navigate { .. });
        let answer = tab.allow(action).answer();
        assert!(answer.is_ok() == leaves);
    }
    // The user types over it.
    tab.send(PASSWORD);
    assert_eq!(tab.browser.closed(), Some(Refusal::Password));
    tab.open("https://demo-login.test/home");
    tab.send(CLEAN);
    assert!(tab.allow(Task::Inspect).waiting());
}

#[test]
fn a_page_still_loading_does_not_lend_its_name_to_the_one_on_show() {
    let mut tab = Tab::on("https://on-show.test/");
    // WebKit names the next page as soon as it starts to load.
    tab.send(Event::Source("https://coming-next.test/".into()));
    assert_eq!(tab.browser.site(), Some(site("https://on-show.test/")));
}

#[test]
fn session_access_reads_until_it_is_removed_and_clicks_always_ask() {
    let address = "https://session-access.test/";
    let mut tab = Tab::on(address);
    let asked = tab.ask(Task::Inspect);
    let question = &tab.questions[0];
    assert!(question.session && question.detail.ends_with(address));
    assert!(question.note.as_ref().unwrap().contains("sign-ins"));
    tab.say(Said::ApproveSession);
    tab.check("0");
    assert_eq!(tab.step(), "act");
    tab.script(json!({"text":"hello\u{202e}", "title":"t", "url":address, "controls":[]}));
    tab.check("0");
    assert!(asked.answer().unwrap().contains("\"hello\""));

    let asked = tab.ask(Task::Screenshot);
    assert!(tab.questions.is_empty());
    tab.check("0");
    assert_eq!(tab.step(), "probe");
    tab.script(json!({"link":false, "guarded":false}));
    tab.tend();
    assert_eq!(tab.step(), "act");
    asked.cancel();
    tab.tend();
    assert_eq!(tab.step(), "none");

    // A card number on the page: this answer is not enough.
    for data in [json!({"link":false, "guarded":true}), json!({"error":"x"})] {
        let _asked = tab.ask(Task::Inspect);
        tab.check("0");
        tab.script(data);
        tab.tend();
        assert!(tab.questions[0].detail.starts_with("Read") && !tab.questions[0].session);
        tab.say(Said::Approve);
        tab.check("0");
        assert_eq!(tab.step(), "act");
        tab.browser.cancel();
    }
    for action in every_action() {
        if matches!(action, Task::Click { .. } | Task::Type { .. }) {
            for _ in 0..2 {
                let _asked = tab.ask(action.clone());
                assert!(!tab.questions[0].session, "{action:?}");
                tab.say(Said::Approve);
                assert_eq!(tab.step(), "check");
                tab.browser.cancel();
            }
        }
    }
    // The other agent and another session are asked for themselves.
    let _asked = tab.ask(Task::Inspect);
    assert_eq!(tab.step(), "check");
    tab.browser.cancel();
    tab.provider = Provider::Codex;
    tab.modes = ["on-request"; 2];
    let asked = tab.ask(Task::Inspect);
    tab.say(Said::Decline);
    assert!(asked.answer().unwrap_err().contains("declined"));
    let given = access::given(&tab.session);
    assert_eq!(given.len(), 1);
    access::remove(&given[0]);
    tab.provider = Provider::Claude;
    tab.modes = ["manual"; 2];
    let _asked = tab.ask(Task::Inspect);
    assert_eq!(tab.questions.len(), 1);
}

#[test]
fn full_access_asks_only_before_a_click_and_keeps_every_limit() {
    for (provider, mode) in [
        (Provider::Claude, "bypassPermissions"),
        (Provider::Codex, "danger-full-access"),
    ] {
        let address = "https://full-access.test/?page=1";
        for action in every_action() {
            let mut tab = Tab::mode(address, provider, mode);
            let asked = tab.ask(action.clone());
            match action {
                Task::Click { .. } | Task::Type { .. } => {
                    assert!(!tab.questions[0].session && tab.step() == "none");
                    continue;
                }
                Task::Navigate { .. } => assert!(asked.answer().is_ok()),
                _ => {
                    // Not even a card number on the page is asked about.
                    tab.check("0");
                    assert_eq!(tab.step(), "act", "{action:?}");
                }
            }
            assert!(tab.questions.is_empty());
        }
        for action in every_action() {
            let mut tab = Tab::mode(address, provider, mode);
            tab.visible = false;
            let asked = tab.ask(action.clone());
            assert!(asked.answer().unwrap_err().contains("does not see"));
            tab.visible = true;
            let elsewhere = matches!(action, Task::Navigate { .. });
            let locked = if elsewhere {
                "https://full-access-elsewhere.test/"
            } else {
                address
            };
            shared::lock(site(locked), false);
            let action = match action {
                Task::Navigate { .. } => Task::Navigate { url: locked.into() },
                action => action,
            };
            let asked = tab.ask(action);
            assert_eq!(asked.answer(), Err(Refusal::Locked.to_string()));
            assert!(tab.questions.is_empty());
            shared::let_in_again(&site(locked));
        }
    }
}

#[test]
fn modes_that_only_read_or_never_ask_refuse_without_a_question() {
    let address = "https://strict-modes.test/";
    for (provider, mode, reads) in [
        (Provider::Claude, "plan", true),
        (Provider::Codex, "read-only", true),
        (Provider::Claude, "dontAsk", false),
        (Provider::Codex, "never", false),
    ] {
        for action in every_action() {
            let mut tab = Tab::mode(address, provider, mode);
            let asked = tab.ask(action.clone());
            let uses = matches!(action, Task::Click { .. } | Task::Type { .. });
            if reads && !uses {
                assert_eq!(tab.questions.len(), 1, "{mode} {action:?}");
            } else {
                assert!(asked.answer().unwrap_err().contains("Do not retry"));
                assert!(tab.questions.is_empty());
            }
        }
        // What the user allowed earlier still counts.
        let mut tab = Tab::mode(address, provider, mode);
        access::allow(&tab.session, provider, Place::of(address).unwrap());
        let _asked = tab.ask(Task::Inspect);
        assert_eq!(tab.step(), "check");
        tab.browser.cancel();
        let url = format!("{address}?q=1");
        let asked = tab.ask(Task::Navigate { url });
        assert_eq!(tab.step(), "probe");
        tab.script(json!({"link":false, "guarded":false}));
        tab.tend();
        assert_eq!(tab.questions.len(), usize::from(reads));
        assert_eq!(asked.waiting(), reads);
    }
}

#[test]
fn a_stricter_mode_counts_for_the_next_action_of_a_running_reply() {
    let mut tab = Tab::mode(
        "https://stricter-now.test/",
        Provider::Claude,
        "bypassPermissions",
    );
    let _asked = tab.ask(Task::Inspect);
    assert_eq!(tab.step(), "check");
    tab.browser.cancel();
    tab.modes[1] = "manual";
    let _asked = tab.ask(Task::Inspect);
    assert_eq!(tab.questions.len(), 1);
    // The other way round it waits for the next prompt.
    let mut tab = Tab::on("https://stricter-now.test/");
    tab.modes[1] = "bypassPermissions";
    let _asked = tab.ask(Task::Inspect);
    assert_eq!(tab.questions.len(), 1);
}

#[test]
fn an_address_with_data_opens_only_from_a_link_or_with_a_yes() {
    let address = "https://carries-data.test/";
    let url = format!("{address}search?q=words");
    let open = || Task::Navigate { url: url.clone() };
    let mut tab = Tab::on(address);
    let asked = tab.ask(open());
    assert!(tab.questions[0].session && tab.questions[0].detail == format!("Open {url}"));
    // The page changes under a question about where to go.
    tab.open(address);
    tab.send(CLEAN);
    tab.say(Said::ApproveSession);
    assert!(asked.answer().is_ok());
    for (link, data) in [(true, json!({"link":true})), (false, json!({"link":false}))] {
        let asked = tab.ask(open());
        assert_eq!(tab.step(), "probe");
        tab.script(data);
        tab.tend();
        assert_eq!(tab.questions.len(), usize::from(!link));
        if !link {
            assert!(!tab.questions[0].session);
            tab.say(Said::Approve);
        }
        assert!(asked.answer().is_ok());
    }
    let plain = tab.ask(Task::Navigate {
        url: format!("{address}docs"),
    });
    assert!(plain.answer().is_ok());

    tab.local = true;
    let url = "http://localhost:5173/?q=1".to_owned();
    assert!(tab.ask(Task::Navigate { url }).answer().is_ok());
    assert!(tab.questions.is_empty());
}

#[test]
fn a_question_ends_with_its_page_its_call_and_its_turn() {
    let address = "https://question-ends.test/";
    let mut tab = Tab::on(address);
    let asked = tab.ask(Task::Inspect);
    tab.open("https://question-ends.test/next");
    tab.send(CLEAN);
    tab.tend();
    assert!(asked.answer().unwrap_err().contains("context changed"));
    assert!(tab.questions.is_empty());

    let asked = tab.ask(Task::Inspect);
    asked.cancel();
    tab.tend();
    assert!(tab.questions.is_empty() && tab.browser.asking.is_none());

    let asked = tab.ask(Task::Inspect);
    // The turn ends, and its questions with it.
    tab.questions.clear();
    tab.tend();
    assert!(asked.answer().unwrap_err().contains("turn has ended"));

    // The user looks elsewhere while the question is open.
    let asked = tab.ask(Task::Inspect);
    tab.browser.finish(&tab.ctx, false, false, true);
    tab.visible = false;
    tab.say(Said::ApproveSession);
    assert!(asked.answer().unwrap_err().contains("does not see"));
    tab.visible = true;
    let _asked = tab.ask(Task::Inspect);
    assert_eq!(tab.step(), "check");
    tab.browser.finish(&tab.ctx, true, true, false);
    assert_eq!(tab.step(), "none");
}

#[test]
fn an_agent_hears_that_its_click_was_kept_from_leaving() {
    let to = "https://click-leaves-to.test/?from=page";
    let mut tab = Tab::on("https://click-leaves.test/");
    let click = || Task::Click {
        selector: "#pay".into(),
    };
    let asked = tab.allow(click());
    tab.check("0");
    tab.script(json!({"clicked":true}));
    assert!(tab.step() == "settle" && asked.waiting());
    tab.send(Event::Stopped(to.into()));
    thread::sleep(SETTLE + Duration::from_millis(20));
    tab.tend();
    let answer = asked.answer().unwrap();
    assert!(answer.contains("clicked") && answer.contains(to));
    assert!(tab.browser.error.contains("click-leaves-to.test"));

    // Later it comes with the next action, once.
    tab.send(Event::Stopped(to.into()));
    let asked = tab.ask(Task::Inspect);
    assert!(asked.answer().unwrap_err().contains(to));
    let _asked = tab.ask(Task::Inspect);
    assert_eq!(tab.questions.len(), 1);

    // A click that opens the next page is not an error.
    let asked = tab.allow(click());
    tab.check("0");
    tab.script(json!({"clicked":true}));
    tab.send(Event::Loading(true));
    assert!(asked.answer().unwrap().contains("clicked"));
}
