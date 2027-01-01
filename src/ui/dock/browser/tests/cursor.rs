//! The pointer of an agent: its way to a control, and what can stop it there.
use super::*;

const PAGE: Rect = Rect::from_min_max(egui::pos2(100., 80.), egui::pos2(900., 680.));

struct Aiming {
    tab: Tab,
    time: f64,
}
impl Aiming {
    fn on(address: &str, provider: Provider, mode: &'static str) -> Self {
        let mut tab = Tab::mode(address, provider, mode);
        tab.browser.points = true;
        let mut this = Self { tab, time: 1. };
        this.frame(0.);
        this
    }
    /// One frame, with the page on show unless the tab is hidden.
    fn frame(&mut self, later: f64) -> Option<native::Pointer> {
        self.time += later;
        let input = egui::RawInput {
            time: Some(self.time),
            ..Default::default()
        };
        let ctx = self.tab.ctx.clone();
        let _ = ctx.run(input, |_| {});
        self.tab.tend();
        let visible = self.tab.visible;
        self.tab.browser.area = visible.then_some(PAGE);
        self.tab.browser.finish(&ctx, visible, visible, true);
        self.tab.browser.pointed
    }
    /// The page says that the control is here.
    fn aim(&mut self, at: [f64; 2]) {
        assert_eq!(self.tab.step(), "aim");
        self.tab.script(json!({"label":"Save · Save all", "at":at}));
        assert_eq!(self.tab.step(), "glide");
    }
    /// Windows asks about every control, even in the most permissive mode.
    fn start(&mut self, action: Task) -> Asked {
        let before = self.tab.browser.taken;
        let asked = self.tab.ask(action);
        if cfg!(windows) {
            self.tab.look(json!({"kind":"button", "label":"Save"}));
            assert!(asked.waiting() && self.tab.questions.len() == 1);
            assert!(!self.tab.questions[0].session);
            assert_eq!(self.tab.browser.taken, before);
            self.tab.say(Said::Approve);
        }
        self.tab.check("0");
        asked
    }
    /// An action whose pointer is on its way.
    fn glides(&mut self, action: Task) -> Asked {
        let asked = self.start(action);
        self.aim([0.5, 0.5]);
        self.frame(0.05).expect("no pointer");
        asked
    }
}
fn click() -> Task {
    Task::Click {
        selector: "#save".into(),
    }
}
fn fill() -> Task {
    Task::Type {
        selector: "#name".into(),
        text: "hello".into(),
    }
}
const FREE: &str = "bypassPermissions";

#[test]
fn it_goes_to_the_control_and_everything_is_checked_again_there() {
    for (p, mode) in [
        (Provider::Claude, FREE),
        (Provider::Codex, "danger-full-access"),
    ] {
        let mut aiming = Aiming::on("https://cursor-way.test/", p, mode);
        let asked = aiming.start(click());
        assert!(aiming.tab.browser.pointed.is_none());
        aiming.aim([0.25, 0.75]);
        let mut before = 0.;
        for _ in 0..3 {
            let at = aiming.frame(0.05).unwrap();
            assert!(at.at[1] > before && at.at[1] < 0.75 && at.ring.is_none());
            assert_eq!(at.name, p.name());
            before = at.at[1];
            assert_eq!(aiming.tab.step(), "glide");
        }
        let did = |tab: &Tab| tab.browser.hold.as_ref().unwrap().did.clone();
        assert_eq!(did(&aiming.tab), "Pointing at “Save”");
        assert_eq!(aiming.tab.browser.taken, 0, "the keyboard waits too");
        let there = aiming.frame(0.1).unwrap();
        assert_eq!(there.at, [0.25, 0.75]);
        assert_eq!(aiming.tab.step(), "check");
        aiming.tab.check("0");
        assert_eq!((aiming.tab.step(), aiming.tab.browser.taken), ("act", 1));
        assert!(aiming.tab.browser.running.as_ref().unwrap().aimed);
        aiming
            .tab
            .script(json!({"clicked":true, "label":"Save · Save all"}));
        assert!(aiming.frame(0.1).unwrap().ring.is_some());
        assert_eq!(did(&aiming.tab), "Clicked “Save”");
        // It stays there until the agent goes on or lets go.
        let still = aiming.frame(1.).unwrap();
        assert!(still.at == there.at && still.ring.is_none());
        std::thread::sleep(SETTLE);
        aiming.frame(1.);
        assert!(asked.answer().is_ok());

        let _asked = aiming.glides(fill());
        aiming.frame(0.2);
        aiming.tab.check("0");
        aiming.tab.script(json!({"filled":true, "label":"Name"}));
        let there = aiming.frame(0.1).unwrap();
        assert!(there.at == [0.5, 0.5] && there.ring.is_none());
        aiming.tab.browser.let_go();
        assert!(aiming.frame(0.1).is_none());
    }
}

#[test]
fn what_happens_on_the_way_stops_the_click() {
    let address = "https://cursor-stops.test/";
    let new = || Aiming::on(address, Provider::Claude, FREE);
    for action in [click(), fill()] {
        // The user takes over, with the button or in the page, or stops it.
        for way in 0..3 {
            let mut aiming = new();
            let asked = aiming.glides(action.clone());
            match way {
                0 => aiming.tab.browser.take_over(),
                1 => aiming.tab.send(Event::Used),
                _ => aiming.tab.browser.dismiss(Provider::Claude, "stopped"),
            }
            assert!(asked.answer().is_err());
            assert!(aiming.frame(0.3).is_none() && aiming.tab.step() == "none");
            // Giving the tab back does not bring an old pointer with it.
            aiming.tab.browser.paused = false;
            assert!(aiming.frame(0.3).is_none());
        }
        // The tab goes behind another one, and comes back.
        let mut aiming = new();
        let asked = aiming.glides(action.clone());
        aiming.tab.visible = false;
        assert!(aiming.frame(0.01).is_none());
        assert!(asked.answer().is_err() && aiming.tab.step() == "none");

        // A password shows up, by itself or in the check after the way.
        for told in [true, false] {
            let mut aiming = new();
            let asked = aiming.glides(action.clone());
            if told {
                aiming.tab.send(PASSWORD);
            } else {
                aiming.frame(0.3);
                aiming.tab.check("1");
            }
            assert_eq!(asked.answer(), Err(Refusal::Password.to_string()));
            assert!(aiming.frame(0.3).is_none());
            shared::let_in_again(&site(address), true);
        }
        // The page opens a dialog, or another page.
        let mut aiming = new();
        let asked = aiming.glides(action.clone());
        aiming.tab.send(Event::Dialog(native::Dialog {
            id: 1,
            ask: Ask::Confirm,
            text: "Go on?".into(),
            from: "https://cursor-stops.test".into(),
            again: false,
        }));
        assert!(asked.answer().unwrap_err().contains("Nothing was done"));
        let mut aiming = new();
        let asked = aiming.glides(action.clone());
        aiming.tab.open("https://cursor-stops.test/next");
        assert!(asked.answer().is_err() && aiming.tab.step() == "none");

        // The user begins to mark the page.
        let mut aiming = new();
        let asked = aiming.glides(action.clone());
        aiming.tab.browser.annotate_now();
        aiming.frame(0.3);
        assert!(asked.answer().unwrap_err().contains("annotating"));
        assert_eq!((aiming.tab.step(), aiming.tab.browser.taken), ("none", 0));

        // The page sets out for another one, which is not there yet.
        let mut aiming = new();
        let asked = aiming.glides(action.clone());
        aiming.tab.send(Event::Loading(true));
        aiming.frame(0.3);
        assert!(asked.answer().is_err());
        assert_eq!((aiming.tab.step(), aiming.tab.browser.taken), ("none", 0));

        // A yes of the user is void in a mode that allows no such thing.
        let mut aiming = Aiming::on(address, Provider::Claude, "manual");
        let asked = aiming.tab.allow(action.clone());
        aiming.tab.check("0");
        aiming.aim([0.5, 0.5]);
        aiming.tab.modes[1] = "plan";
        aiming.frame(0.3);
        assert!(asked.answer().is_err());
        assert_eq!((aiming.tab.step(), aiming.tab.browser.taken), ("none", 0));

        // The mode gets stricter on the way, or while the last check runs.
        for late in [false, true] {
            let mut aiming = new();
            let asked = aiming.glides(action.clone());
            if late {
                aiming.frame(0.3);
                assert_eq!(aiming.tab.step(), "check");
            }
            aiming.tab.modes[1] = "manual";
            aiming.frame(0.3);
            if cfg!(windows) {
                // This one action already has the required approval.
                aiming.tab.check("0");
                assert!(asked.waiting() && aiming.tab.questions.is_empty());
                assert_eq!((aiming.tab.step(), aiming.tab.browser.taken), ("act", 1));
            } else {
                aiming.tab.look(json!({"kind":"button", "label":"Save"}));
                assert!(asked.waiting() && aiming.tab.questions.len() == 1);
                assert_eq!(aiming.tab.browser.taken, 0);
            }
        }
    }
}

#[test]
fn read_only_during_the_final_check_cancels_even_an_approved_action() {
    for action in [click(), fill()] {
        let mut aiming = Aiming::on("https://cursor-recheck.test/", Provider::Claude, "manual");
        let asked = aiming.tab.allow(action);
        aiming.tab.check("0");
        aiming.aim([0.5, 0.5]);
        aiming.frame(0.3);
        assert_eq!(aiming.tab.step(), "check");
        aiming.tab.modes[1] = "plan";
        aiming.frame(0.01);
        aiming.tab.check("0");
        assert_eq!((aiming.tab.step(), aiming.tab.browser.taken), ("none", 0));
        assert!(asked.answer().unwrap_err().contains("only reads"));
    }
}

#[test]
fn a_question_comes_before_the_way() {
    let mut aiming = Aiming::on("https://cursor-asks.test/", Provider::Claude, "manual");
    let asked = aiming.tab.ask(click());
    aiming.tab.look(json!({"kind":"button", "label":"Save"}));
    assert!(aiming.frame(0.1).is_none());
    aiming.tab.say(Said::Approve);
    aiming.tab.check("0");
    aiming.aim([0.5, 0.5]);
    let yes = |tab: &Tab| tab.browser.running.as_ref().unwrap().approved.is_some();
    aiming.frame(0.3);
    assert!(yes(&aiming.tab));
    aiming.tab.check("0");
    assert!(aiming.tab.step() == "act" && yes(&aiming.tab) && asked.waiting());

    // A page that says nonsense about the place cannot send it outside.
    aiming.tab.browser.cancel();
    for (at, to) in [
        (json!([-3, 9]), [0., 1.]),
        (json!(["x", null]), [0.5, 0.5]),
        (json!(null), [0.5, 0.5]),
    ] {
        let _asked = aiming.tab.allow(click());
        aiming.tab.check("0");
        aiming.tab.script(json!({"at":at}));
        assert_eq!(aiming.frame(0.3).unwrap().at, to);
        aiming.tab.browser.cancel();
    }
    // A page that does not say anything.
    let asked = aiming.tab.allow(click());
    aiming.tab.check("0");
    let run = aiming.tab.browser.running.as_mut().unwrap();
    run.step = Step::Aim(Instant::now() - CHECK * 2);
    aiming.frame(0.1);
    assert!(asked.answer().unwrap_err().contains("nothing was done"));
}

#[test]
fn only_the_one_that_holds_the_tab_has_a_pointer() {
    let mut aiming = Aiming::on("https://cursor-one.test/", Provider::Claude, FREE);
    let _asked = aiming.glides(click());
    aiming.tab.browser.cancel();
    assert!(aiming.frame(0.3).is_some());
    aiming.tab.browser.let_go();
    aiming.tab.provider = Provider::Codex;
    aiming.tab.modes = ["danger-full-access"; 2];
    aiming.tab.browser.hold = None;
    let _asked = aiming.glides(click());
    let ink = |p| Icon::route(Route::Single(p)).1.to_array();
    let [r, g, b, _] = ink(Provider::Codex);
    let shown = aiming.frame(0.1).unwrap();
    assert!(shown.name == "Codex" && shown.ink == [r, g, b]);
    assert_ne!(ink(Provider::Claude), ink(Provider::Codex));
    // Reading, and a tab where nothing was clicked, have none.
    aiming.tab.browser.let_go();
    aiming.tab.browser.cancel();
    let _asked = aiming.tab.ask(Task::Inspect);
    aiming.tab.check("0");
    assert!(aiming.tab.step() == "act" && aiming.frame(0.1).is_none());
}
