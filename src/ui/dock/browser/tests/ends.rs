//! What the user takes back while an action is under way: a site, a mode or the
//! setting for local pages. Each test does so at every step of the action.
use super::*;

/// What lets the action run in the first place.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Mode,
    Site,
    Once,
    Session,
}
/// What happens on the way.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Nothing,
    /// The site is removed in Browser settings.
    Removed,
    /// Another mode: one that asks, one that only reads or one that never asks.
    Asks,
    Reads,
    Never,
    /// The user fills in a card number.
    Card,
    /// A password is entered on the site, in this tab or another one.
    Closed,
}
const ENDS: [End; 6] = [
    End::Nothing,
    End::Removed,
    End::Asks,
    End::Reads,
    End::Never,
    End::Card,
];
/// The free mode of each provider, and one of each other kind.
const MODES: [(Provider, [&str; 4]); 2] = [
    (
        Provider::Claude,
        ["bypassPermissions", "manual", "plan", "dontAsk"],
    ),
    (
        Provider::Codex,
        ["danger-full-access", "on-request", "read-only", "never"],
    ),
];
const WORDS: &str = "words of the page";

fn reads(action: &Task) -> bool {
    matches!(action, Task::Inspect | Task::Screenshot)
}
fn uses(action: &Task) -> bool {
    matches!(action, Task::Click { .. } | Task::Type { .. })
}

struct Way {
    tab: Tab,
    modes: [&'static str; 4],
    address: &'static str,
    /// The page has a card number in it.
    card: bool,
    time: f64,
}
impl Way {
    fn on(address: &'static str, (provider, modes): (Provider, [&'static str; 4])) -> Self {
        Self {
            tab: Tab::mode(address, provider, modes[1]),
            modes,
            address,
            card: false,
            time: 1.,
        }
    }
    fn give(&self) {
        let place = Place::of(self.address).unwrap();
        access::allow(&self.tab.session, self.tab.provider, place);
    }
    fn begin(&mut self, action: &Task, by: By) -> Asked {
        match by {
            By::Mode => self.tab.modes = [self.modes[0]; 2],
            By::Site => self.give(),
            By::Once | By::Session => {}
        }
        let asked = self.tab.ask(action.clone());
        let answer = match by {
            By::Once => Said::Approve,
            By::Session => Said::ApproveSession,
            By::Mode | By::Site => return asked,
        };
        while self.tab.step() != "none" {
            self.go_on();
        }
        self.tab.say(answer);
        asked
    }
    fn end(&mut self, end: End) {
        match end {
            End::Nothing => {}
            End::Removed => access::end_session(&self.tab.session),
            End::Asks => self.tab.modes[1] = self.modes[1],
            End::Reads => self.tab.modes[1] = self.modes[2],
            End::Never => self.tab.modes[1] = self.modes[3],
            End::Card => self.card = true,
            End::Closed => shared::lock(site(self.address), false),
        }
        // The next frame, before the page says anything more.
        self.tab.tend();
    }
    /// The page answers what it was asked, and the next frame comes.
    fn go_on(&mut self) {
        let tab = &mut self.tab;
        // Long enough for a pointer to get there.
        self.time += 1.;
        let input = egui::RawInput {
            time: Some(self.time),
            ..Default::default()
        };
        let _ = tab.ctx.clone().run(input, |_| {});
        match tab.step() {
            "check" | "check again" => tab.check("0"),
            "probe" => tab.script(json!({"kind":"button", "label":"Pay", "link":true,
                "guarded":self.card})),
            "aim" => tab.script(json!({"label":"Pay", "at":[0.5, 0.5]})),
            "act" => {
                let picture = Event::Screenshot(tab.browser.serial, Ok(WORDS.into()));
                let run = tab.browser.running.as_ref().unwrap();
                if matches!(run.request.action, Task::Screenshot) {
                    tab.send(picture);
                } else {
                    tab.script(json!({"text":WORDS, "x":0, "y":9, "clicked":true, "filled":true}));
                }
            }
            "settle" => tab.settles(Instant::now() - SETTLE * 2),
            _ => {}
        }
        tab.tend();
    }
    fn run_out(&mut self) {
        for _ in 0..9 {
            self.go_on();
        }
        assert_eq!(self.tab.step(), "none");
    }
}
/// Whether an agent has got something of the page.
fn tells(answer: &str) -> bool {
    [WORDS, &STANDARD.encode(WORDS), "\"y\":"]
        .iter()
        .any(|part| answer.contains(part))
}

/// Whether the action may still run, and whether the user can be asked about it.
fn allowed(action: &Task, by: By, end: End, at: &str) -> (bool, bool) {
    if uses(action) {
        let asks = !matches!(end, End::Reads | End::Never);
        let free = by == By::Mode && end != End::Asks && !cfg!(windows);
        return (asks && (free || by == By::Once), asks);
    }
    let asks = end != End::Never;
    let free = by == By::Mode && matches!(end, End::Nothing | End::Removed | End::Card);
    // Access to the site does not cover a page with a card number, but it does
    // cover an address there and what is done.
    let scrolled = matches!(action, Task::Scroll { .. }) && at == "act";
    let covers = scrolled || matches!(action, Task::Navigate { .. });
    let site = by == By::Session || by == By::Site && (end != End::Card || covers);
    let once = by == By::Once && asks;
    (free || once || site && end != End::Removed, asks)
}
/// Everything that can let an action run, and all that can happen at each step.
fn cases() -> impl Iterator<Item = ((Provider, [&'static str; 4]), By, End, usize)> {
    let all = MODES.into_iter().flat_map(|provider| {
        let by = [By::Mode, By::Site, By::Once, By::Session];
        by.into_iter().map(move |by| (provider, by))
    });
    all.flat_map(|(provider, by)| {
        let ends = ENDS.into_iter();
        ends.flat_map(move |end| (0..9).map(move |step| (provider, by, end, step)))
    })
}

#[test]
fn what_the_user_takes_back_ends_an_action_at_every_step() {
    let address = "https://ends-midway.test/";
    let mut actions = every_action();
    for action in &mut actions {
        if let Task::Navigate { url } = action {
            *url = format!("{address}?q=1");
        }
    }
    let mut seen = BTreeSet::new();
    for ((provider, by, end, step), action) in cases().flat_map(|case| {
        let actions = actions.clone().into_iter();
        actions.map(move |action| (case, action))
    }) {
        for points in [false, true] {
            let used = usize::from(uses(&action));
            // The pointer is only for these, and no answer for the session is.
            if used == 0 && points || used == 1 && by == By::Session {
                continue;
            }
            let mut way = Way::on(address, provider);
            (way.tab.browser.points, way.tab.browser.seen) = (points, true);
            let asked = way.begin(&action, by);
            for _ in 0..step {
                way.go_on();
            }
            let at = way.tab.step();
            if at == "none" {
                continue;
            }
            let case = format!("{:?} {action:?} {by:?} {end:?} {step} {at}", provider.0);
            way.end(end);
            way.run_out();
            let (goes, asks) = allowed(&action, by, end, at);
            let done = !reads(&action) && matches!(at, "act" | "settle");
            let asks = asks && !goes && !done;
            seen.insert((at, goes, asks));
            let tab = &mut way.tab;
            assert_eq!(tab.questions.len(), usize::from(asks), "{case}");
            assert_eq!(tab.browser.asking.is_some(), asks, "{case}");
            if asks {
                // Another answer for the session helps where the first is gone.
                let given = by == By::Site && end != End::Removed;
                assert_eq!(tab.questions[0].session, used == 0 && !given, "{case}");
                assert_eq!(tab.browser.taken, 0, "{case}");
                tab.say(Said::Approve);
                way.run_out();
            }
            let tab = &way.tab;
            assert!(tab.questions.is_empty(), "asks twice: {case}");
            assert!(tab.browser.asking.is_none(), "{case}");
            let answer = asked.answer();
            let text = answer.clone().unwrap_or_else(|e| e);
            if goes || asks {
                assert!(answer.is_ok(), "{case}: {text}");
                let looks = matches!(action, Task::Scroll { .. }) || reads(&action);
                assert_eq!(tells(&text), looks, "{case}: {text}");
                assert!(used == 0 || tab.browser.taken == 1, "{case}");
            } else {
                // What is done is not done again.
                assert!(!tells(&text), "{case}: {text}");
                assert!(done || text.contains("Do not retry"), "{case}: {text}");
                let taken = usize::from(done) * used;
                assert_eq!(tab.browser.taken, taken, "{case}");
            }
            access::end_session(&tab.session);
        }
    }
    // Each step has gone on, asked and refused.
    for at in ["check", "probe", "aim", "glide", "act", "check again"] {
        let refused = [(at, false, false), (at, true, false)];
        assert!(refused.iter().all(|way| seen.contains(way)), "{at}");
        // The pointer sets out only for what the user has agreed to, or in a
        // mode where nobody is asked. On Windows that is not there for a click.
        let asks = !cfg!(windows) || !matches!(at, "aim" | "glide");
        assert_eq!(seen.contains(&(at, false, true)), asks, "{at}");
    }
}

/// The page asks something while it is read. The agent gets that instead.
#[test]
fn a_dialog_of_the_page_reaches_only_an_agent_that_may_still_read() {
    let address = "https://ends-in-dialog.test/";
    for (provider, by, end, step) in cases().filter(|(_, _, end, _)| *end != End::Card) {
        for action in [Task::Inspect, Task::Screenshot] {
            let mut way = Way::on(address, provider);
            let asked = way.begin(&action, by);
            for _ in 0..step {
                way.go_on();
            }
            let at = way.tab.step();
            if at == "none" {
                continue;
            }
            let case = format!("{:?} {action:?} {by:?} {end:?} {at}", provider.0);
            way.end(end);
            way.tab.send(Event::Dialog(native::Dialog {
                id: 1,
                ask: Ask::Confirm,
                text: WORDS.into(),
                from: address.into(),
                again: false,
            }));
            way.run_out();
            let (goes, asks) = allowed(&action, by, end, at);
            let questions = way.tab.questions.len();
            assert_eq!(questions, usize::from(asks && !goes), "{case}");
            if questions > 0 {
                way.tab.say(Said::Approve);
            }
            let answer = asked.answer();
            assert_eq!(answer.is_ok(), goes || asks, "{case}: {answer:?}");
            let text = answer.unwrap_or_else(|e| e);
            assert_eq!(text.contains(WORDS), goes || asks, "{case}: {text}");
            assert!(way.tab.questions.is_empty(), "{case}");
            access::end_session(&way.tab.session);
        }
    }
}

/// Where the page wanted to go after a click is the page's own text.
#[test]
fn an_agent_hears_only_that_a_click_is_done_once_it_may_not_click() {
    let click = every_action().remove(3);
    let ends = [End::Nothing, End::Asks, End::Reads, End::Never, End::Closed];
    let ways = MODES.into_iter().flat_map(|p| ends.map(|end| (p, end)));
    for ((provider, end), dialog) in ways.flat_map(|way| [(way, false), (way, true)]) {
        // All tabs share the list of closed sites, and it is closed only at the end.
        let mut way = Way::on("https://ends-after-click.test/", provider);
        shared::let_in_again(&site(way.address), false);
        let asked = way.begin(&click, By::Once);
        way.go_on();
        way.tab.script(json!({"clicked":true}));
        assert_eq!(way.tab.step(), "settle");
        let to = "https://ends-elsewhere.test/words";
        way.tab.send(Event::Stopped(to.into()));
        way.end(end);
        if dialog {
            way.tab.send(Event::Dialog(native::Dialog {
                id: 1,
                ask: Ask::Confirm,
                text: "Leave?".into(),
                from: "https://ends-after-click.test/".into(),
                again: false,
            }));
        }
        way.run_out();
        let answer = asked.answer().unwrap();
        assert!(answer.contains(if dialog { "Do not repeat" } else { "clicked" }));
        // Their yes to this click counts in a mode that asks.
        let allowed = matches!(end, End::Nothing | End::Asks);
        assert_eq!(answer.contains(to), allowed, "{end:?} {dialog}");
    }
}

/// Where a page wanted to go belongs to that page, and more so once its site is closed.
#[test]
fn an_agent_on_the_next_page_does_not_hear_where_the_last_one_wanted_to_go() {
    let to = "https://ends-elsewhere.test/?code=1";
    for (provider, closed) in MODES.into_iter().flat_map(|p| [(p, false), (p, true)]) {
        let mut way = Way::on("https://ends-with-a-stop.test/", provider);
        shared::let_in_again(&site(way.address), false);
        let look = |way: &mut Way| {
            let asked = way.begin(&Task::Inspect, By::Mode);
            way.run_out();
            asked.answer()
        };
        assert!(tells(&look(&mut way).unwrap()));
        way.tab.send(Event::Stopped(to.into()));
        if closed {
            way.end(End::Closed);
            assert!(look(&mut way).is_err());
        }
        way.tab.open("https://ends-after-a-stop.test/");
        way.tab.send(CLEAN);
        let answer = look(&mut way).unwrap();
        assert!(tells(&answer) && !answer.contains(to), "{answer}");
    }
}

/// The page goes on by itself right after the window that initd has stopped.
#[test]
fn a_click_tells_of_a_stopped_window_also_when_the_page_goes_on() {
    let to = "https://ends-login.test/?state=1";
    let click = every_action().remove(3);
    assert!(matches!(click, Task::Click { .. }));
    for (provider, reads) in MODES.into_iter().flat_map(|p| [(p, false), (p, true)]) {
        let mut way = Way::on("https://ends-with-a-login.test/", provider);
        shared::let_in_again(&site(way.address), false);
        let asked = way.begin(&click, By::Once);
        for _ in 0..9 {
            if way.tab.step() != "settle" {
                way.go_on();
            }
        }
        way.tab.send(Event::Stopped(to.into()));
        if reads {
            way.end(End::Reads);
        }
        way.tab.send(Event::Loading(true));
        // It worked in any case.
        let answer = asked.answer().unwrap();
        assert_eq!(answer.contains(to), !reads, "{answer}");
        way.tab.open("https://ends-with-a-login.test/next");
        way.tab.send(Event::Loading(false));
        way.tab.send(CLEAN);
        let look = way.begin(&Task::Inspect, By::Once);
        way.run_out();
        assert!(!look.answer().unwrap().contains(to));
    }
}

#[test]
fn local_pages_ask_again_once_the_setting_is_off() {
    for (provider, step) in MODES.into_iter().flat_map(|p| (0..5).map(move |n| (p, n))) {
        let mut way = Way::on("http://localhost:4173/", provider);
        way.tab.local = true;
        let asked = way.tab.ask(Task::Inspect);
        for _ in 0..step {
            way.go_on();
        }
        assert_ne!(way.tab.step(), "none");
        way.tab.local = false;
        way.run_out();
        assert!(way.tab.questions.len() == 1 && asked.waiting(), "{step}");
        way.tab.say(Said::Decline);
        assert!(!tells(&asked.answer().unwrap_err()));
    }
}

/// Nobody looks for a card number in the free modes, so that is made up for.
#[test]
fn a_page_with_a_card_number_asks_after_a_switch_from_a_free_mode() {
    for (provider, step) in MODES.into_iter().flat_map(|p| (0..3).map(move |n| (p, n))) {
        for action in [Task::Inspect, Task::Screenshot] {
            let mut way = Way::on("https://ends-with-card.test/", provider);
            way.give();
            way.card = true;
            let asked = way.begin(&action, By::Mode);
            for _ in 0..step {
                way.go_on();
            }
            assert_ne!(way.tab.step(), "none");
            way.end(End::Asks);
            way.run_out();
            assert_eq!(way.tab.questions.len(), 1, "{action:?} {step}");
            assert!(!way.tab.questions[0].session && asked.waiting());
            // Their yes to this one is not about the list of sites.
            way.tab.say(Said::Approve);
            way.end(End::Removed);
            way.run_out();
            assert!(way.tab.questions.is_empty() && tells(&asked.answer().unwrap()));
        }
    }
}

/// The last look for a card number, when the text or picture is there already.
#[test]
fn what_was_read_goes_nowhere_if_the_last_look_fails() {
    for (provider, typed) in MODES.into_iter().flat_map(|p| [(p, true), (p, false)]) {
        for action in [Task::Inspect, Task::Screenshot] {
            let mut way = Way::on("https://ends-last-look.test/", provider);
            let asked = way.begin(&action, By::Site);
            for _ in 0..4 {
                way.go_on();
            }
            assert!(way.tab.step() == "probe" && asked.waiting());
            if typed {
                way.tab.send(PASSWORD);
                assert_eq!(asked.answer(), Err(Refusal::Password.to_string()));
            } else {
                let run = way.tab.browser.running.as_mut().unwrap();
                run.step = Step::Probe(Instant::now() - CHECK * 2);
                way.tab.tend();
                assert!(asked.answer().unwrap_err().contains("did not answer"));
            }
            assert_eq!(way.tab.step(), "none");
        }
    }
}

/// The last look for a card number, with a site in a frame that ends meanwhile.
#[cfg(not(windows))]
#[test]
fn a_picture_goes_nowhere_if_a_frame_in_it_ends_during_the_last_look() {
    let other = "https://ends-last-frame.test/";
    for (provider, how) in MODES.into_iter().flat_map(|p| (0..3).map(move |n| (p, n))) {
        let mut way = Way::on("https://ends-around-last.test/", provider);
        let (session, provider) = (way.tab.session.clone(), way.tab.provider);
        access::allow(&session, provider, Place::of(other).unwrap());
        way.tab.send(Event::Framed(format!("{other}page")));
        let asked = way.begin(&Task::Screenshot, By::Site);
        for step in ["check", "probe", "act", "check again"] {
            assert_eq!(way.tab.step(), step);
            if step.starts_with("check") {
                way.tab.check("4");
                way.tab.tend();
            } else {
                way.go_on();
            }
        }
        assert!(way.tab.step() == "probe" && asked.waiting());
        match how {
            0 => {}
            1 => {
                let given = access::given(&session).into_iter();
                let place = Place::of(other);
                let frame = |a: &access::Answer| Some(&a.place) == place.as_ref();
                access::remove(&given.clone().find(frame).unwrap());
            }
            _ => shared::lock(site(other), false),
        }
        way.run_out();
        let answer = asked.answer();
        assert_eq!(answer.is_ok(), how == 0, "{how} {answer:?}");
        assert!(how == 0 || !tells(&answer.unwrap_err()));
        shared::let_in_again(&site(other), false);
        access::end_session(&session);
    }
}

#[cfg(not(windows))]
#[test]
fn a_picture_that_is_asked_about_again_names_the_frames_in_it() {
    let other = "https://ends-frame.test";
    for (provider, step) in MODES.into_iter().flat_map(|p| (0..3).map(move |n| (p, n))) {
        let mut way = Way::on("https://ends-around-frame.test/", provider);
        way.tab.send(Event::Framed(format!("{other}/page")));
        let asked = way.begin(&Task::Screenshot, By::Mode);
        for _ in 0..step {
            way.go_on();
        }
        way.end(End::Asks);
        if way.tab.step() == "act" {
            way.go_on();
        }
        way.tab.check("4");
        way.tab.tend();
        let question = &way.tab.questions[0];
        assert!(question.detail.contains(&format!("frames from {other}\n")));
        way.tab.say(Said::Decline);
        assert!(!tells(&asked.answer().unwrap_err()));
    }
}
