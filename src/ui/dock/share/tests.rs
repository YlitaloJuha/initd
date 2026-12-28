//! Agents and the user in the tabs of one session. There is no web view here,
//! so each test plays its part. Every test has its own sites.
use super::*;
use crate::browser_tools::{Asked, Bridge};
use crate::shared::{self, Page, Site, access::Place};
use crate::store::Desk;
use crate::ui::webview::{Ask as Kindly, Dialog as Shown, Event};
use Provider::{Claude, Codex};

const FREE: [&str; 2] = ["bypassPermissions", "danger-full-access"];

struct Panel {
    dock: Dock,
    desk: Desk,
    ctx: Context,
    front: bool,
    busy: [bool; 2],
    dir: tempfile::TempDir,
    questions: Vec<(Provider, interaction::Request)>,
}
impl Panel {
    /// A panel with these pages, and the modes in which agents ask nothing.
    fn with(pages: &[&str]) -> Self {
        let ctx = Context::default();
        let mut desk = Desk::default();
        for (p, mode) in BOTH.into_iter().zip(FREE) {
            desk.sessions[0].order.profiles[p as usize].mode = mode.into();
        }
        let mut dock = Dock::for_session(0);
        for page in pages {
            dock.loaded_browser(page);
        }
        let session = desk.sessions[0].id.clone();
        let start = dock.panes[0].tabs[0].id;
        dock.grant = Some(Grant {
            bridge: Bridge::new(&session, ctx.clone()).unwrap(),
            session,
            share: Share::starting_in(start),
        });
        dock.panes[0].active = 0;
        Self {
            dock,
            desk,
            ctx,
            front: true,
            busy: [true; 2],
            dir: tempfile::tempdir().unwrap(),
            questions: vec![],
        }
    }
    fn frame(&mut self) {
        let busy = self.busy;
        let around = Around {
            ctx: &self.ctx,
            front: self.front,
            wait: false,
            desk: &self.desk,
            dir: self.dir.path(),
            busy: &|_, p| busy[p as usize],
        };
        let questions = &mut self.questions;
        self.dock.serve(&around, &mut |_, p, question| {
            questions.push((p, question));
            true
        });
        questions.retain(|(_, question)| !question.withdrawn());
    }
    fn ask(&mut self, p: Provider, action: Task) -> Asked {
        let (request, asked) = Asked::new(action, p, FREE[p as usize]);
        let share = &mut self.dock.grant.as_mut().unwrap().share;
        share.0[p as usize].waiting.push_back(request);
        self.frame();
        asked
    }

    /// Simulate a user who agrees to this particular action on the first tab.
    /// Windows requires this even in the two free modes. Refused actions never ask.
    fn agreed(&mut self, p: Provider, action: Task) -> Asked {
        let wording = match action {
            Task::Click { .. } => "Click on ",
            Task::Type { .. } => "Fill in a field on ",
            Task::AnswerDialog { .. } => "Answer a dialog on ",
            _ => return self.ask(p, action),
        };
        let control = !matches!(action, Task::AnswerDialog { .. });
        let asked = self.ask(p, action);
        if cfg!(windows) {
            if control {
                self.play(0, json!({"kind":"button", "label":"Save"}));
            }
            if let Some((which, question)) = self.questions.pop() {
                assert!(asked.waiting() && self.questions.is_empty());
                assert_eq!(which, p);
                assert!(question.detail.starts_with(wording) && !question.session);
                question.respond(interaction::Reply::Approve);
                self.frame();
            }
        }
        asked
    }
    fn tab(&mut self, n: usize) -> &mut Browser {
        self.dock.panes[0].tabs[n].browser().unwrap()
    }
    fn id(&self, n: usize) -> u64 {
        self.dock.panes[0].tabs[n].id
    }
    fn active(&self) -> usize {
        self.dock.panes[0].active
    }
    fn send(&mut self, n: usize, event: Event) {
        let ctx = self.ctx.clone();
        self.tab(n).send(&ctx, event);
    }
    /// Lets the action in a tab run to its end.
    fn play(&mut self, n: usize, data: serde_json::Value) {
        let ctx = self.ctx.clone();
        self.tab(n).play(&ctx, &data);
        self.frame();
    }
    fn list(&mut self, p: Provider) -> Vec<serde_json::Value> {
        let said = self.ask(p, Task::Tabs).answer().unwrap();
        let (list, note) = said.split_once('\n').unwrap();
        assert!(note.contains("page text"));
        let list: serde_json::Value = serde_json::from_str(list).unwrap();
        list["tabs"].as_array().unwrap().clone()
    }
}
fn click() -> Task {
    Task::Click {
        selector: "#go".into(),
    }
}
fn open(url: &str) -> Task {
    Task::OpenTab { url: url.into() }
}

#[test]
fn an_agent_opens_a_tab_of_its_own_and_the_user_sees_it() {
    let mut panel = Panel::with(&["https://my-own.test/"]);
    let asked = panel.ask(Claude, open("https://its-own.test/a"));
    let new = panel.id(1);
    assert!(asked.answer().unwrap().contains(&format!("Tab {new} ")));
    assert_eq!(panel.active(), 1);
    assert_eq!(panel.tab(1).held_by(), Some(Claude));
    assert_eq!(panel.tab(0).held_by(), None);
    // Its next actions go there, and those of the other agent do not.
    panel.dock.panes[0].active = 0;
    panel.frame();
    let asked = panel.agreed(Codex, click());
    assert!(asked.waiting());
    panel.play(0, json!({"clicked":true, "label":"Save · Save all"}));
    let hold = panel.tab(0).held_by();
    assert_eq!(hold, Some(Codex));
    let error = panel.ask(Claude, click()).answer().unwrap_err();
    assert!(error.contains("does not see"));
    // The other one works in the tab in front, so it is not taken away.
    let select = || Task::SelectTab { tab: new };
    assert!(
        panel
            .ask(Claude, select())
            .answer()
            .unwrap()
            .contains("behind")
    );
    assert_eq!(panel.active(), 0);
    panel.tab(0).let_go();
    assert!(
        panel
            .ask(Claude, select())
            .answer()
            .unwrap()
            .contains("sees it")
    );
    assert_eq!(panel.active(), 1);

    // Nothing comes to the front while the user types in the panel.
    panel.dock.panes[0].active = 0;
    let field = edit_id(panel.id(0));
    panel.ctx.memory_mut(|m| m.request_focus(field));
    assert!(panel.dock.writing(&panel.ctx));
    assert!(
        panel
            .ask(Claude, select())
            .answer()
            .unwrap()
            .contains("behind")
    );
    assert!(
        panel
            .ask(Claude, open("https://its-own.test/b"))
            .answer()
            .is_ok()
    );
    assert_eq!((panel.active(), panel.dock.panes[0].tabs.len()), (0, 3));
}

#[test]
fn no_tab_comes_while_the_user_answers_a_page() {
    let from = "https://asks-while-typing.test";
    let sign = || Kindly::SignIn {
        secure: true,
        again: false,
    };
    let prompt = || Kindly::Prompt {
        default: String::new(),
    };
    for (ask, field) in [(sign(), "Name"), (sign(), "Password"), (prompt(), "Answer")] {
        let mut panel = Panel::with(&[from]);
        let dialog = Shown {
            id: 1,
            ask,
            text: String::new(),
            from: from.into(),
            again: false,
        };
        panel.send(0, Event::Dialog(dialog));
        let field = egui::Id::new(("page dialog", 1_u64)).with(field);
        panel.ctx.memory_mut(|m| m.request_focus(field));
        assert!(
            panel
                .ask(Codex, open("https://comes.test/"))
                .answer()
                .is_ok()
        );
        assert_eq!((panel.active(), panel.dock.panes[0].tabs.len()), (0, 2));
        // It may come once the user is done.
        panel.ctx.memory_mut(|m| m.surrender_focus(field));
        let tab = panel.id(1);
        assert!(panel.ask(Codex, Task::SelectTab { tab }).answer().is_ok());
        assert_eq!(panel.active(), 1);
    }
}

/// The page asks whether it may be left. An agent may answer that too.
#[test]
fn staying_on_a_page_keeps_the_address_that_the_user_types() {
    let page = "https://stays.test/a";
    for typed in [None, Some("docs.rs")] {
        let mut panel = Panel::with(&[page]);
        let url = "https://stays.test/b".into();
        let go = panel.ask(Claude, Task::Navigate { url });
        assert!(go.answer().is_ok());
        let dialog = Shown {
            id: 1,
            ask: Kindly::Leave { closes: false },
            text: String::new(),
            from: page.into(),
            again: false,
        };
        panel.send(0, Event::Dialog(dialog));
        if let Some(words) = typed {
            panel.tab(0).type_address(words);
        }
        let stay = Task::AnswerDialog {
            dialog: 1,
            accept: false,
            text: None,
        };
        assert!(panel.agreed(Claude, stay).answer().is_ok());
        assert_eq!(panel.tab(0).in_address_field(), typed.unwrap_or(page));
    }
}

#[test]
fn no_tab_comes_while_the_user_marks_a_page() {
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbaImage::new(8, 8)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut panel = Panel::with(&["https://gets-marked.test/"]);
    panel.tab(0).annotate_now();
    assert!(
        panel
            .ask(Codex, open("https://comes.test/"))
            .answer()
            .is_ok()
    );
    assert_eq!(panel.active(), 0);
    panel.send(0, Event::Screenshot(0, Ok(png.into_inner())));
    let tab = panel.id(1);
    let select = panel.ask(Codex, Task::SelectTab { tab });
    assert!(select.answer().unwrap().contains("behind"));
    assert_eq!(panel.active(), 0);
}

#[test]
fn no_tab_comes_before_one_that_the_other_agent_asks_about() {
    let mut panel = Panel::with(&["https://asks-to-click.test/"]);
    panel.desk.sessions[0].order.profiles[0].mode = "manual".into();
    let asked = panel.ask(Claude, click());
    let codex = |panel: &mut Panel| {
        assert!(
            panel
                .ask(Codex, open("https://codex.test/"))
                .answer()
                .is_ok()
        );
        assert_eq!(panel.active(), 0);
        // Its own question does not hold an agent back.
        let tab = panel.id(1);
        assert!(panel.ask(Claude, Task::SelectTab { tab }).answer().is_ok());
        assert_eq!(panel.active(), 1);
        panel.dock.panes[0].active = 0;
        let tab = panel.id(0);
        assert!(panel.ask(Claude, Task::SelectTab { tab }).answer().is_ok());
    };
    // While initd looks at the control, and while the user reads the question.
    codex(&mut panel);
    panel.play(0, json!({"kind":"button", "label":"Save"}));
    let (_, question) = panel.questions.remove(0);
    codex(&mut panel);
    question.respond(interaction::Reply::Approve);
    panel.frame();
    panel.play(0, json!({"clicked":true, "label":"Save"}));
    assert!(asked.answer().unwrap().contains("true"));
    // A question about reading does not need the tab in front.
    panel.tab(0).let_go();
    let reads = panel.ask(Claude, Task::Inspect);
    let tab = panel.id(1);
    assert!(panel.ask(Codex, Task::SelectTab { tab }).answer().is_ok());
    assert_eq!(panel.active(), 1);
    assert!(reads.waiting());
}

#[test]
fn a_new_tab_goes_again_if_the_user_says_no() {
    let mut panel = Panel::with(&["https://stays-here.test/"]);
    for profile in &mut panel.desk.sessions[0].order.profiles {
        profile.mode = "manual".into();
    }
    let url = "https://asks-for-tab.test/";
    let asked = panel.ask(Claude, open(url));
    assert!(asked.waiting() && panel.dock.panes[0].tabs.len() == 2);
    // The user goes on in the tab in front meanwhile.
    assert_eq!(panel.active(), 0);
    let (_, question) = panel.questions.remove(0);
    assert_eq!(question.detail, format!("Open {url}\nIn a new tab"));
    question.respond(interaction::Reply::Decline);
    panel.frame();
    assert!(asked.answer().unwrap_err().contains("declined"));
    assert_eq!(panel.dock.panes[0].tabs.len(), 1);
    // Its actions go where they went before.
    let list = panel.list(Claude);
    assert!(list[0]["yours"] == true && list.len() == 1);

    shared::lock(Site::of(url).unwrap(), false);
    panel.desk.sessions[0].order.profiles[0].mode = FREE[0].into();
    assert!(panel.ask(Claude, open(url)).answer().is_err());
    assert_eq!(panel.dock.panes[0].tabs.len(), 1);
    shared::let_in_again(&Site::of(url).unwrap(), true);
    // Nobody would see it.
    for hidden in [true, false] {
        panel.front = !hidden;
        panel.dock.open = hidden;
        let error = panel.ask(Claude, open("https://hidden-panel.test/"));
        assert!(error.answer().unwrap_err().contains("does not see"));
    }
    panel.dock.open = true;
    for _ in 0..TABS {
        assert!(
            panel
                .ask(Claude, open("https://many-tabs.test/"))
                .answer()
                .is_ok()
        );
    }
    let list = panel.list(Claude);
    let yours = list.iter().filter(|tab| tab["yours"] == true);
    assert_eq!(yours.count(), 1);
    let error = panel.ask(Claude, open("https://many-tabs.test/")).answer();
    assert!(error.unwrap_err().contains("Close one"));
}

/// A local server may not run yet. Nothing loads, so there is nothing to wait for.
#[test]
fn an_agent_hears_that_the_address_of_its_new_tab_did_not_open() {
    let mut panel = Panel::with(&["https://beside-it.test/"]);
    let url = "http://localhost:3999/";
    assert!(panel.ask(Claude, open(url)).answer().is_ok());
    let hears = |panel: &mut Panel, words: &str| {
        for action in [Task::Inspect, Task::Screenshot, click()] {
            let error = panel.ask(Claude, action).answer().unwrap_err();
            assert!(error.contains(words), "{error}");
        }
    };
    hears(&mut panel, "to finish loading");
    panel.send(1, Event::Source(url.into()));
    panel.send(1, Event::Loading(true));
    hears(&mut panel, "to finish loading");
    panel.send(1, Event::Loading(false));
    // No error follows if the user has stopped it.
    hears(&mut panel, "did not open");
    panel.send(1, Event::Error("Could not connect".into()));
    hears(&mut panel, "did not open");
    // It tries again, and then the page is there.
    let again = panel.ask(Claude, Task::Navigate { url: url.into() });
    assert!(again.answer().is_ok());
    panel.send(1, Event::Loading(true));
    hears(&mut panel, "to finish loading");
    panel.send(1, Event::Opened(url.into()));
    panel.send(1, Event::Loading(false));
    hears(&mut panel, "not ready yet");
    panel.send(1, Event::Watch { password: false });
    assert!(panel.ask(Claude, Task::Inspect).waiting());
}

#[test]
fn after_a_no_an_agent_goes_on_where_it_was() {
    let mut panel = Panel::with(&["https://was-here.test/", "https://user-here.test/"]);
    let was = panel.id(0);
    let select = panel.ask(Claude, Task::SelectTab { tab: was });
    assert!(select.answer().is_ok());
    panel.dock.panes[0].active = 1;
    panel.desk.sessions[0].order.profiles[0].mode = "manual".into();
    let asked = panel.ask(Claude, open("https://not-there.test/"));
    let (_, question) = panel.questions.remove(0);
    question.respond(interaction::Reply::Decline);
    panel.frame();
    assert!(asked.answer().is_err());
    let _asked = panel.ask(Claude, Task::Inspect);
    let list = panel.list(Claude);
    assert!(list[0]["yours"] == true && list[1]["yours"] == false);
    // The other agent keeps its own.
    assert!(panel.list(Codex)[0]["yours"] == true);
}

#[test]
fn an_agent_closes_only_what_it_opened_and_nobody_uses() {
    let mut panel = Panel::with(&["https://closes-mine.test/"]);
    let mine = panel.id(0);
    let close = |tab| Task::CloseTab { tab };
    assert!(panel.ask(Claude, close(mine)).answer().is_err());
    for used in [false, true] {
        assert!(
            panel
                .ask(Claude, open("https://closes-its.test/"))
                .answer()
                .is_ok()
        );
        let its = panel.id(1);
        let error = panel.ask(Claude, close(mine)).answer().unwrap_err();
        assert!(error.contains("that you opened"));
        assert!(panel.ask(Codex, close(its)).answer().is_err());
        assert!(panel.ask(Codex, close(9_999_999)).answer().is_err());
        if used {
            panel.send(1, Event::Used);
        }
        assert_eq!(panel.ask(Claude, close(its)).answer().is_ok(), !used);
        assert_eq!(panel.dock.panes[0].tabs.len(), 1 + usize::from(used));
    }
    // Access would end with the last tab, and only the user ends it.
    panel.dock.close(0, 0);
    panel.tab(0).touched = false;
    panel.tab(0).let_go();
    let last = panel.id(0);
    let error = panel.ask(Claude, close(last)).answer().unwrap_err();
    assert!(error.contains("only browser tab"));
}

#[test]
fn an_agent_does_not_close_or_replace_what_the_user_is_typing_or_marking() {
    let from = "https://closes-under-user.test";
    let mut panel = Panel::with(&["https://stays.test/"]);
    let ctx = panel.ctx.clone();
    assert!(panel.ask(Claude, open(from)).answer().is_ok());
    let tab = panel.id(1);
    let answer = egui::Id::new(("page dialog", 1_u64)).with("Password");
    let closes = |panel: &mut Panel| panel.ask(Claude, Task::CloseTab { tab }).answer();
    let goes = |panel: &mut Panel| {
        let url = "https://goes-under-user.test/".into();
        panel.ask(Claude, Task::Navigate { url }).answer()
    };
    for field in [edit_id(tab), answer] {
        if field == answer {
            let ask = Kindly::SignIn {
                secure: true,
                again: false,
            };
            let dialog = Shown {
                id: 1,
                ask,
                text: String::new(),
                from: from.into(),
                again: false,
            };
            panel.send(1, Event::Dialog(dialog));
        } else {
            panel.tab(1).type_address("docs.r");
        }
        panel.ctx.memory_mut(|m| m.request_focus(field));
        assert!(closes(&mut panel).unwrap_err().contains("The user"));
        let error = goes(&mut panel).unwrap_err();
        assert!(error.contains("The user is typing"), "{error}");
        panel.ctx.memory_mut(|m| m.surrender_focus(field));
    }
    panel.send(1, Event::Answered(1));
    panel.send(1, Event::Source(from.into()));
    // The address is only selected, also while a page is on its way and after
    // the site sent it on to another one.
    panel.ctx.memory_mut(|m| m.request_focus(edit_id(tab)));
    for sent_on in [false, true, false] {
        if sent_on {
            let event = Event::Source("https://sent-on.test/".into());
            panel.tab(1).send_while_selected(&ctx, event);
        }
        let went = goes(&mut panel);
        assert!(went.is_ok(), "{went:?} {sent_on}");
    }
    // The user stays, so the address is the one of this page again.
    let leaves = Shown {
        id: 2,
        ask: Kindly::Leave { closes: false },
        text: String::new(),
        from: from.into(),
        again: false,
    };
    panel.send(1, Event::Dialog(leaves));
    let stays = Task::AnswerDialog {
        dialog: 2,
        accept: false,
        text: None,
    };
    assert!(panel.agreed(Claude, stays).answer().is_ok());
    let went = goes(&mut panel);
    assert!(went.is_ok(), "{went:?}");
    panel.ctx.memory_mut(|m| m.surrender_focus(edit_id(tab)));
    panel.tab(1).annotate_now();
    assert!(closes(&mut panel).unwrap_err().contains("The user"));
    panel.send(1, Event::Screenshot(0, Err("no picture".into())));
    // Nothing is lost now.
    assert!(closes(&mut panel).is_ok());
}

/// The address did not open, and the user corrects it.
#[test]
fn an_agent_does_not_replace_an_address_with_a_typo() {
    let mut panel = Panel::with(&["https://has-typo.test/"]);
    let tab = panel.id(0);
    panel.tab(0).type_address("wrnog.test");
    panel.tab(0).open_by_user("https://wrnog.test/");
    panel.tab(0).let_go();
    panel.send(0, Event::Loading(true));
    panel.send(0, Event::Loading(false));
    panel.send(0, Event::Error("No such host".into()));
    assert_eq!(panel.tab(0).in_address_field(), "wrnog.test");
    panel.ctx.memory_mut(|m| m.request_focus(edit_id(tab)));
    let url = "https://has-typo.test/next".into();
    let error = panel.ask(Claude, Task::Navigate { url }).answer();
    assert!(error.unwrap_err().contains("The user is typing"));
}

#[test]
fn the_list_says_nothing_of_pages_that_an_agent_may_not_read() {
    let names =
        ["open", "secret", "closed"].map(|n| format!("https://list-{n}.test/path?q=token#x"));
    let mut panel = Panel::with(&names.each_ref().map(String::as_str));
    for n in 0..3 {
        panel.send(n, Event::Title(format!("Title\u{202e} {n}")));
    }
    let from = "https://list-open.test".to_owned();
    let confirm = |from: &str| {
        Event::Dialog(Shown {
            id: 1,
            ask: Kindly::Confirm,
            text: "hello".into(),
            from: from.into(),
            again: false,
        })
    };
    panel.send(0, confirm(&from));
    panel.send(1, confirm("https://list-secret.test"));
    shared::lock(Site::of(&names[2]).unwrap(), false);
    panel.desk.sessions[0].order.profiles[0].mode = "manual".into();
    let session = panel.desk.sessions[0].id.clone();
    access::allow(&session, Claude, Place::of(&names[0]).unwrap());
    let list = panel.list(Claude);
    assert_eq!(list[0]["title"], "Title 0");
    assert_eq!(list[0]["url"], format!("{from}/path"));
    assert_eq!(list[0]["dialog"], true);
    assert!(list[1]["access"].is_string() && list[2]["closed"] == true);
    let rest = format!("{}{}", list[1], list[2]);
    for word in ["secret.test", "Title", "path", "dialog", "list-"] {
        assert!(!rest.contains(word), "{rest}");
    }
    // Full access reads all of them but the closed one.
    let list = panel.list(Codex);
    assert_eq!(list[1]["title"], "Title 1");
    assert!(list[2]["closed"] == true && list[2]["title"].is_null());
    assert!(panel.questions.is_empty());
    // A closed site that asks from inside an open page is not told of either.
    let mut panel = Panel::with(&[names[0].as_str()]);
    panel.send(0, confirm("https://list-closed.test"));
    assert_eq!(panel.list(Codex)[0]["dialog"], false);
    shared::let_in_again(&Site::of(&names[2]).unwrap(), true);
    // Nobody sees a tab while the panel or the session is out of sight.
    for (front, open) in [(true, true), (true, false), (false, true)] {
        (panel.front, panel.dock.open) = (front, open);
        assert_eq!(panel.list(Codex)[0]["visible"], front && open);
    }
}

#[test]
fn one_agent_holds_a_tab_while_the_other_may_still_read_it() {
    let mut panel = Panel::with(&["https://one-holds.test/"]);
    let asked = panel.agreed(Claude, click());
    // The other one waits for its turn, and then hears who is there.
    let second = panel.ask(Codex, click());
    assert!(asked.waiting() && second.waiting());
    panel.play(0, json!({"clicked":true}));
    assert!(asked.answer().is_ok());
    let error = second.answer().unwrap_err();
    assert!(error.contains("Claude is using this tab"), "{error}");
    let asked = panel.ask(Codex, Task::Inspect);
    panel.play(0, json!({"text":"hello"}));
    assert!(asked.answer().unwrap().contains("hello"));
    assert_eq!(panel.tab(0).held_by(), Some(Claude));
    assert_eq!(panel.list(Codex)[0]["used_by"], "the other agent");
    // A look of the one who holds it does not end that.
    let asked = panel.ask(Claude, Task::Inspect);
    panel.play(0, json!({"text":"hello"}));
    assert!(asked.answer().is_ok());
    let error = panel.ask(Codex, click()).answer().unwrap_err();
    assert!(error.contains("Claude is using this tab"), "{error}");

    // It ends some time after the last action, or with the turn.
    for turn in [false, true] {
        if turn {
            panel.busy[0] = false;
        } else {
            panel.tab(0).hold.as_mut().unwrap().at -= Duration::from_secs(59);
            panel.frame();
            assert_eq!(panel.tab(0).held_by(), Some(Claude));
            panel.tab(0).hold.as_mut().unwrap().at -= Duration::from_secs(2);
        }
        panel.frame();
        assert_eq!(panel.tab(0).held_by(), None);
        let asked = panel.agreed(Codex, click());
        assert!(asked.waiting());
        panel.play(0, json!({"clicked":true}));
        panel.tab(0).let_go();
        panel.busy[0] = true;
        let _asked = panel.ask(Claude, Task::Scroll { x: 0, y: 1 });
        panel.play(0, json!({"x":0, "y":1}));
        assert_eq!(panel.tab(0).held_by(), Some(Claude));
    }
    // Reading alone keeps nobody out.
    panel.tab(0).let_go();
    let _asked = panel.ask(Claude, Task::Inspect);
    panel.play(0, json!({"text":"hello"}));
    assert_eq!(panel.tab(0).held_by(), Some(Claude));
    assert!(panel.ask(Codex, click()).waiting());
    panel.send(0, Event::Used);
    for p in BOTH {
        assert_eq!(panel.list(p)[0]["used_by"], "the user");
    }
}

#[test]
fn a_page_with_something_unsaved_is_shown_before_its_tab_closes() {
    let mut panel = Panel::with(&["https://unsaved.test/", "https://in-front.test/"]);
    panel.dock.panes[0].active = 1;
    let mut dialog = Dialog::None;
    let front = panel.id(1);
    panel.tab(0).unsaved = true;
    panel.dock.request_close(0, 0, &mut dialog);
    assert_eq!((panel.active(), panel.dock.panes[0].tabs.len()), (0, 2));
    panel.tab(0).unsaved = false;
    panel.dock.request_close(0, 0, &mut dialog);
    assert_eq!((panel.id(0), panel.dock.panes[0].tabs.len()), (front, 1));
}

#[test]
fn a_hold_never_ends_under_an_action_that_still_runs() {
    let mut panel = Panel::with(&["https://holds-on.test/"]);
    let _asked = panel.agreed(Claude, click());
    panel.play(0, json!({"clicked":true}));
    let asked = panel.agreed(Claude, click());
    panel.tab(0).hold.as_mut().unwrap().at -= Duration::from_secs(120);
    for busy in [true, false] {
        panel.busy[0] = busy;
        panel.frame();
        assert!(asked.waiting());
        assert_eq!(panel.tab(0).held_by(), Some(Claude));
        let other = panel.ask(Codex, click());
        assert!(other.waiting());
        other.cancel();
    }
    panel.play(0, json!({"clicked":true}));
    panel.frame();
    assert!(asked.answer().is_ok());
    assert_eq!(panel.tab(0).held_by(), None);
}

#[test]
fn an_agent_goes_on_elsewhere_when_the_user_closes_its_tab() {
    let mut panel = Panel::with(&["https://stays-open.test/", "https://gets-closed.test/"]);
    let tab = panel.id(1);
    assert!(panel.ask(Claude, Task::SelectTab { tab }).answer().is_ok());
    assert_eq!(panel.active(), 1);
    let running = panel.ask(Claude, click());
    let waiting = panel.ask(Claude, Task::Inspect);
    panel.dock.close(0, 1);
    panel.frame();
    // The one that ran has nobody left to answer it, and the next one goes on.
    assert!(!running.waiting() && waiting.waiting());
    panel.play(0, json!({"text":"hello"}));
    assert!(waiting.answer().unwrap().contains("hello"));
    let list = panel.list(Claude);
    assert!(list.len() == 1 && list[0]["yours"] == true);
    let error = panel.ask(Claude, Task::SelectTab { tab }).answer();
    assert!(error.unwrap_err().contains("no such"));
}

#[test]
fn what_an_agent_wants_to_use_in_a_closed_tab_is_never_done_in_another() {
    let all = [
        click(),
        Task::Type {
            selector: "#go".into(),
            text: "hello".into(),
        },
        Task::Scroll { x: 0, y: 1 },
        Task::Navigate {
            url: "https://goes-on.test/".into(),
        },
    ];
    for mode in [FREE[0], "manual"] {
        for by_agent in [false, true] {
            let mut panel = Panel::with(&["https://of-the-user.test/"]);
            let opened = panel.ask(Claude, open("https://of-the-agent.test/"));
            assert!(opened.answer().is_ok());
            let tab = panel.id(1);
            panel.desk.sessions[0].order.profiles[0].mode = mode.into();
            if by_agent {
                let closed = panel.ask(Claude, Task::CloseTab { tab });
                assert!(closed.answer().is_ok());
            } else {
                panel.dock.close(0, 1);
            }
            // It hears nothing of the other tab here.
            assert!(panel.ask(Claude, Task::CloseTab { tab }).answer().is_err());
            // Also the second one, which it may have sent with the first.
            for action in all.iter().chain(&all) {
                let error = panel.ask(Claude, action.clone()).answer().unwrap_err();
                assert!(error.contains("Your tab is closed"), "{error}");
            }
            assert!(panel.tab(0).held_by().is_none() && panel.questions.is_empty());
            // The other agent was there all the time.
            assert!(panel.ask(Codex, click()).waiting());
            panel.tab(0).refuse_all("");
            // Once it has looked at the other tab, it knows where it is.
            let list = panel.list(Claude);
            assert!(list.len() == 1 && list[0]["yours"] == true);
            assert!(panel.ask(Claude, click()).waiting());
        }
    }
}

#[test]
fn an_agent_whose_tab_was_closed_looks_at_the_one_in_front_and_goes_on_there() {
    let mut panel = Panel::with(&["https://behind.test/", "https://seen.test/"]);
    panel.dock.panes[0].active = 1;
    let opened = panel.ask(Claude, open("https://goes-away.test/"));
    assert!(opened.answer().is_ok());
    panel.dock.close(0, 2);
    assert_eq!(panel.active(), 1);
    let look = panel.ask(Claude, Task::Inspect);
    panel.play(1, json!({"text":"hello"}));
    assert!(look.answer().unwrap().contains("hello"));
    assert!(panel.ask(Claude, click()).waiting());
    assert!(panel.tab(1).occupied(false) && !panel.tab(0).occupied(false));
}

#[test]
fn an_agent_whose_tab_was_closed_may_answer_the_page_in_front_once_it_has_heard_it() {
    let from = "https://asks-in-front.test";
    let mut panel = Panel::with(&[from]);
    let opened = panel.ask(Claude, open("https://goes-away.test/"));
    assert!(opened.answer().is_ok());
    panel.dock.close(0, 1);
    let dialog = Shown {
        id: 1,
        ask: Kindly::Confirm,
        text: "Go on?".into(),
        from: from.into(),
        again: false,
    };
    panel.send(0, Event::Dialog(dialog));
    let answer = || Task::AnswerDialog {
        dialog: 1,
        accept: true,
        text: None,
    };
    let error = panel.ask(Claude, answer()).answer().unwrap_err();
    assert!(error.contains("Your tab is closed"), "{error}");
    let look = panel.ask(Claude, Task::Inspect).answer().unwrap();
    assert!(look.contains("Go on?"));
    let answered = panel.agreed(Claude, answer()).answer();
    assert!(answered.unwrap().contains("is answered"));
    // It has not seen the page behind the question.
    panel.tab(0).open_by_user(from);
    panel.send(0, Event::Opened(from.into()));
    panel.send(0, Event::Watch { password: false });
    panel.tab(0).let_go();
    let error = panel.ask(Claude, click()).answer().unwrap_err();
    assert!(error.contains("not looked at the page"), "{error}");
}

#[test]
fn a_look_at_another_tab_does_not_lead_an_agent_to_the_one_in_front() {
    let pages = ["https://in-front.test/", "https://read.test/"];
    let mut panel = Panel::with(&pages);
    let read = panel.id(1);
    let select = panel.ask(Claude, Task::SelectTab { tab: read });
    assert!(select.answer().is_ok());
    let look = panel.ask(Claude, Task::Inspect);
    assert!(
        panel
            .ask(Claude, open("https://its.test/"))
            .answer()
            .is_ok()
    );
    panel.dock.close(0, 2);
    panel.dock.panes[0].active = 0;
    let goes = || Task::Navigate {
        url: "https://goes-on.test/".into(),
    };
    let error = panel.ask(Claude, goes()).answer().unwrap_err();
    assert!(error.contains("Your tab is closed"), "{error}");
    panel.play(1, json!({"text":"hello"}));
    assert!(look.answer().is_ok());
    let error = panel.ask(Claude, goes()).answer().unwrap_err();
    assert!(error.contains("Your tab is closed"), "{error}");
}

#[test]
fn an_agent_without_a_tab_gets_none_by_asking_in_vain() {
    let url = "https://asks-in-vain.test/";
    let gone = 9_999_999;
    for case in 0..8 {
        let mut panel = Panel::with(&["https://of-the-user.test/"]);
        // What it saw here before says nothing of what it wants now.
        let look = panel.ask(Claude, Task::Inspect);
        panel.play(0, json!({"text":"hello"}));
        assert!(look.answer().is_ok());
        panel.tab(0).let_go();
        assert!(panel.ask(Claude, open(url)).answer().is_ok());
        panel.dock.close(0, 1);
        match case {
            0 => {
                panel.desk.sessions[0].order.profiles[0].mode = "manual".into();
                let asked = panel.ask(Claude, open(url));
                let (_, question) = panel.questions.remove(0);
                question.respond(interaction::Reply::Decline);
                panel.frame();
                assert!(asked.answer().unwrap_err().contains("declined"));
                panel.desk.sessions[0].order.profiles[0].mode = FREE[0].into();
            }
            1 => assert!(panel.ask(Claude, open("file:///a")).answer().is_err()),
            2 => {
                let select = panel.ask(Claude, Task::SelectTab { tab: gone });
                assert!(select.answer().is_err());
            }
            3 => {
                // It took its call back before its turn came.
                let other = panel.ask(Codex, click());
                panel.ask(Claude, Task::Inspect).cancel();
                panel.tab(0).refuse_all("");
                assert!(other.answer().is_err());
                panel.tab(0).let_go();
            }
            // It asks for a look, and gets none.
            4 => {
                panel.desk.sessions[0].order.profiles[0].mode = "manual".into();
                let look = panel.ask(Claude, Task::Screenshot);
                let (_, question) = panel.questions.remove(0);
                question.respond(interaction::Reply::Decline);
                panel.frame();
                assert!(look.answer().unwrap_err().contains("declined"));
                panel.desk.sessions[0].order.profiles[0].mode = FREE[0].into();
            }
            5 => {
                panel.tab(0).annotate_now();
                let look = panel.ask(Claude, Task::Inspect);
                assert!(look.answer().unwrap_err().contains("annotating"));
                panel.send(0, Event::Screenshot(0, Err("no picture".into())));
            }
            6 => {
                let look = panel.ask(Claude, Task::Inspect);
                panel.play(0, json!({"error":"no page"}));
                assert!(look.answer().is_err());
                panel.tab(0).let_go();
            }
            _ => {
                let look = panel.ask(Claude, Task::Inspect);
                panel.tab(0).refuse_all("no answer");
                panel.frame();
                assert!(look.answer().is_err());
                panel.tab(0).let_go();
            }
        }
        for action in [
            click(),
            Task::Navigate {
                url: "https://goes-on.test/".into(),
            },
        ] {
            let error = panel.ask(Claude, action).answer().unwrap_err();
            assert!(error.contains("Your tab is closed"), "{case}: {error}");
        }
        // It gets on with a tab that it asks for.
        let tab = panel.id(0);
        let (way, n) = match case {
            0 | 1 => (open(url), 1),
            _ => (Task::SelectTab { tab }, 0),
        };
        assert!(panel.ask(Claude, way).answer().is_ok());
        let scroll = panel.ask(Claude, Task::Scroll { x: 0, y: 1 });
        if n == 0 {
            assert!(scroll.waiting());
        } else {
            assert!(!scroll.answer().unwrap_err().contains("is closed"));
        }
        assert_eq!(panel.tab(n).held_by().is_some(), n == 1);
    }
}

#[test]
fn the_user_takes_over_and_gives_back() {
    let mut panel = Panel::with(&["https://takes-over.test/"]);
    // A click of the user says nothing while no agent is there.
    panel.send(0, Event::Used);
    assert!(!panel.tab(0).paused);
    let asked = panel.agreed(Claude, click());
    panel.play(0, json!({"clicked":true}));
    assert!(asked.answer().is_ok());

    for by_hand in [false, true] {
        let running = panel.ask(Claude, click());
        assert!(running.waiting());
        if by_hand {
            panel.send(0, Event::Used);
        } else {
            panel.tab(0).take_over();
        }
        assert!(running.answer().unwrap_err().contains("taken over"));
        for p in BOTH {
            for action in [click(), Task::Scroll { x: 0, y: 1 }] {
                let error = panel.ask(p, action).answer().unwrap_err();
                assert!(error.contains("taken over"), "{error}");
            }
        }
        // It may still look, and time does not give the tab back.
        let asked = panel.ask(Claude, Task::Inspect);
        panel.play(0, json!({"text":"hello"}));
        assert!(asked.answer().is_ok());
        panel.tab(0).hold.as_mut().unwrap().at -= Duration::from_secs(600);
        panel.frame();
        assert!(panel.tab(0).paused);
        panel.tab(0).paused = false;
        assert!(panel.agreed(Claude, click()).waiting());
        panel.play(0, json!({"clicked":true}));
    }
    // The next turn starts anew.
    panel.tab(0).take_over();
    panel.busy = [false; 2];
    panel.frame();
    assert!(!panel.tab(0).paused && panel.tab(0).hold.is_none());
    // An address of the user takes the tab too.
    panel.busy = [true; 2];
    let _asked = panel.ask(Claude, Task::Scroll { x: 0, y: 1 });
    panel.play(0, json!({"x":0, "y":1}));
    panel.tab(0).open_by_user("https://takes-over.test/next");
    assert!(panel.tab(0).paused);
}

#[test]
fn stop_ends_everything_of_one_agent_only() {
    for in_sight in [true, false] {
        stops_one(in_sight);
    }
}
fn stops_one(in_sight: bool) {
    let mut panel = Panel::with(&["https://stops-one.test/", "https://stops-two.test/"]);
    let session = panel.desk.sessions[0].id.clone();
    for p in BOTH {
        access::allow(&session, p, Place::of("https://stops-one.test/").unwrap());
    }
    let running = panel.ask(Claude, click());
    let waiting = panel.ask(Claude, click());
    let second = panel.id(1);
    assert!(
        panel
            .ask(Codex, Task::SelectTab { tab: second })
            .answer()
            .is_ok()
    );
    let other = panel.ask(Codex, Task::Inspect);
    panel.dock.panes[0].active = usize::from(!in_sight);
    let grant = panel.dock.grant.as_mut().unwrap();
    grant.share.stop(&session, Claude);
    panel.frame();
    for asked in [running, waiting, panel.ask(Claude, Task::Tabs)] {
        assert_eq!(asked.answer(), Err(STOPPED.into()));
    }
    assert!(other.waiting());
    let given = access::given(&session);
    assert!(given.len() == 1 && given[0].provider == Codex);
    let grant = panel.dock.grant.as_mut().unwrap();
    grant.share.let_in(Claude);
    assert!(panel.ask(Claude, Task::Tabs).answer().is_ok());
    access::end_session(&session);
}

#[test]
fn a_page_behind_another_can_be_read_and_never_used() {
    let mut panel = Panel::with(&["https://in-front.test/", "https://in-back.test/"]);
    let back = panel.id(1);
    let select = panel.ask(Claude, Task::SelectTab { tab: back });
    assert!(select.answer().is_ok());
    for (front, open, active) in [(true, true, 0), (true, false, 1), (false, true, 1)] {
        (panel.front, panel.dock.open) = (front, open);
        panel.dock.panes[0].active = active;
        let asked = panel.ask(Claude, Task::Inspect);
        panel.play(1, json!({"text":"from behind"}));
        assert!(asked.answer().unwrap().contains("from behind"));
        let error = panel.ask(Claude, click()).answer().unwrap_err();
        assert!(error.contains("does not see"));
        // Nothing moves before the user is back.
        let other = panel.id(1 - active);
        if !(front && open) {
            let select = panel.ask(Claude, Task::SelectTab { tab: other });
            assert!(select.answer().unwrap().contains("behind"));
            assert_eq!(panel.active(), active);
            let select = panel.ask(Claude, Task::SelectTab { tab: back });
            assert!(select.answer().is_ok());
        }
    }
    // A closed site stays closed there too.
    let site = Site::of("https://in-back.test/").unwrap();
    shared::lock(site.clone(), false);
    assert!(panel.ask(Claude, Task::Inspect).answer().is_err());
    assert!(shared::may_touch(Some(&site), Page::Clean).is_err());
    shared::let_in_again(&site, true);
}

/// The user goes elsewhere in a tab that an agent knows, or the other agent does.
#[test]
fn an_agent_uses_only_a_page_that_it_has_looked_at_or_opened() {
    let (known, other) = ("https://known.test/a", "https://known.test/b");
    let on_page = || {
        let selector = String::from("#go");
        let text = "hello".into();
        let scroll = Task::Scroll { x: 0, y: 1 };
        [click(), Task::Type { selector, text }, scroll]
    };
    let comes = |panel: &mut Panel, source: &str| {
        panel.send(0, Event::Loading(true));
        panel.send(0, Event::Source(source.into()));
        panel.send(0, Event::Opened(source.into()));
        panel.send(0, Event::Watch { password: false });
        panel.send(0, Event::Loading(false));
    };
    let looks = |panel: &mut Panel, p| {
        let look = panel.ask(p, Task::Inspect);
        if let Some((_, question)) = panel.questions.pop() {
            question.respond(interaction::Reply::Approve);
            panel.frame();
        }
        panel.play(0, json!({"text":"hello"}));
        assert!(look.answer().is_ok());
    };
    let refused = |panel: &mut Panel, p, case: &str| {
        for action in on_page() {
            let error = panel.ask(p, action).answer().unwrap_err();
            assert!(error.contains("not looked at the page"), "{case}: {error}");
        }
        assert!(panel.questions.is_empty(), "{case}");
    };
    for (n, mode) in [(0, FREE[0]), (1, FREE[1]), (0, "manual")] {
        let p = BOTH[n];
        for case in [
            "address",
            "click",
            "later",
            "swipe",
            "in place",
            "the other",
            "shared again",
        ] {
            let mut panel = Panel::with(&[known]);
            panel.desk.sessions[0].order.profiles[n].mode = mode.into();
            looks(&mut panel, p);
            match case {
                "address" => panel.tab(0).open_by_user(other),
                "click" | "in place" => panel.send(0, Event::Used),
                "swipe" => {
                    #[cfg(target_os = "macos")]
                    panel.send(0, Event::History);
                    #[cfg(not(target_os = "macos"))]
                    panel.send(0, Event::Used);
                }
                "later" => {
                    panel.tab(0).let_go();
                    panel.send(0, Event::Used);
                }
                "the other" => {
                    panel.tab(0).let_go();
                    let q = BOTH[1 - n];
                    let click = panel.agreed(q, click());
                    panel.play(0, json!({"clicked":true}));
                    assert!(click.answer().is_ok());
                }
                _ => {
                    panel.dock.panes[0].tabs.clear();
                    panel.dock.unknown_browser(known);
                    let id = panel.id(0);
                    panel.dock.grant.as_mut().unwrap().share = Share::starting_in(id);
                }
            }
            // What the user did leaves the same page there.
            if !["address", "shared again"].contains(&case) {
                panel.tab(0).let_go();
                assert!(panel.ask(p, click()).waiting(), "{case}");
                panel.tab(0).refuse_all("");
                panel.questions.clear();
            }
            match case {
                "in place" => panel.send(0, Event::Source(other.into())),
                "shared again" => {}
                _ => comes(&mut panel, other),
            }
            panel.tab(0).let_go();
            refused(&mut panel, p, case);
            looks(&mut panel, p);
            assert!(panel.ask(p, click()).waiting(), "{case}");
        }
    }
    // A page that it opens is known once it is there, unless the user was faster.
    for by_user in [false, true] {
        let mut panel = Panel::with(&[known]);
        panel.tab(0).open_by_user(other);
        comes(&mut panel, other);
        refused(&mut panel, Claude, "before");
        let url = "https://known.test/d";
        let go = panel.ask(Claude, Task::Navigate { url: url.into() });
        assert!(go.answer().is_ok());
        // The user stays on the page before, or its site cannot be reached.
        refused(&mut panel, Claude, "on the way");
        if by_user {
            panel.send(0, Event::Used);
            panel.tab(0).let_go();
        }
        comes(&mut panel, url);
        if by_user {
            refused(&mut panel, Claude, "the user was there");
        } else {
            assert!(panel.ask(Claude, click()).waiting());
        }
    }
}

/// Neither the other agent nor a turn that is over makes a page known.
#[test]
fn a_page_of_the_other_agent_or_of_the_user_is_not_known() {
    let (page, next) = ("https://not-its-own.test/a", "https://not-its-own.test/b");
    let done = |panel: &mut Panel, p, action: Task| {
        let asked = panel.agreed(p, action);
        panel.play(0, json!({"text":"hello", "clicked":true}));
        panel.frame();
        asked.answer()
    };
    for (p, other) in [(Claude, Codex), (Codex, Claude)] {
        let mut panel = Panel::with(&[page]);
        panel.dock.panes[0].tabs.clear();
        panel.dock.unknown_browser(page);
        let id = panel.id(0);
        panel.dock.grant.as_mut().unwrap().share = Share::starting_in(id);
        assert!(done(&mut panel, p, Task::Inspect).is_ok());
        panel.tab(0).let_go();
        let error = done(&mut panel, other, click()).unwrap_err();
        assert!(error.contains("not looked at the page"), "{error}");

        // The turn ends after a click, and the user goes on in the page at once.
        assert!(done(&mut panel, p, click()).is_ok());
        panel.tab(0).let_go();
        panel.send(0, Event::Used);
        panel.send(0, Event::Loading(true));
        panel.send(0, Event::Source(next.into()));
        panel.send(0, Event::Opened(next.into()));
        panel.send(0, Event::Watch { password: false });
        panel.send(0, Event::Loading(false));
        let error = done(&mut panel, p, click()).unwrap_err();
        assert!(error.contains("not looked at the page"), "{error}");
    }
}

/// The page goes elsewhere by itself. What an agent brings there with a click
/// or an address is known, also through a page that sends it on.
#[test]
fn an_agent_looks_again_after_a_page_went_elsewhere_by_itself() {
    let at = |path: &str| format!("https://by-itself.test/{path}");
    let comes = |panel: &mut Panel, path: &str| {
        panel.send(0, Event::Loading(true));
        panel.send(0, Event::Source(at(path)));
        panel.send(0, Event::Opened(at(path)));
        panel.send(0, Event::Watch { password: false });
        panel.send(0, Event::Loading(false));
    };
    let done = |panel: &mut Panel, p, action: Task| {
        let asked = panel.agreed(p, action);
        panel.play(0, json!({"text":"hello", "clicked":true, "x":0, "y":1}));
        panel.frame();
        asked.answer().map(|_| ())
    };
    let scroll = || Task::Scroll { x: 0, y: 1 };
    let clicks = |panel: &mut Panel, p, case: &str| {
        assert_eq!(done(panel, p, click()), Ok(()), "{case}");
    };
    let looks_first = |panel: &mut Panel, p, case: &str| {
        for action in [click(), scroll()] {
            let error = panel.ask(p, action).answer().unwrap_err();
            assert!(error.contains("not looked at the page"), "{case}: {error}");
        }
        assert_eq!(done(panel, p, Task::Inspect), Ok(()), "{case}");
    };
    for p in BOTH {
        let mut panel = Panel::with(&[&at("a")]);
        comes(&mut panel, "a");
        looks_first(&mut panel, p, "nobody has looked");
        // One that loads itself again and again never shuts an agent out, and
        // neither does one that only changes its address.
        for _ in 0..3 {
            comes(&mut panel, "a");
        }
        panel.send(0, Event::Source(at("a#part")));
        assert_eq!(done(&mut panel, p, scroll()), Ok(()));
        // What it has seen is the place where the page is now, and not the one
        // where it began.
        panel.send(0, Event::Source(at("inside")));
        assert_eq!(done(&mut panel, p, Task::Inspect), Ok(()));
        comes(&mut panel, "a");
        looks_first(&mut panel, p, "back where the page began");
        panel.send(0, Event::Source(at("inside")));
        assert_eq!(done(&mut panel, p, Task::Inspect), Ok(()));
        comes(&mut panel, "inside");
        assert_eq!(done(&mut panel, p, scroll()), Ok(()));
        // A click is no look at the place that the page has moved to.
        panel.send(0, Event::Source(at("moved")));
        clicks(&mut panel, p, "the page is still there");
        panel.tab(0).long_ago();
        comes(&mut panel, "moved");
        looks_first(&mut panel, p, "it has only clicked there");
        comes(&mut panel, "b");
        looks_first(&mut panel, p, "after a look");

        clicks(&mut panel, p, "it has looked");
        for path in ["c", "d"] {
            comes(&mut panel, path);
        }
        clicks(&mut panel, p, "its click led there");
        // So do a text and an answer that it gives after a look.
        assert_eq!(done(&mut panel, p, Task::Inspect), Ok(()));
        let (selector, text) = ("#go".into(), "x".into());
        assert_eq!(done(&mut panel, p, Task::Type { selector, text }), Ok(()));
        comes(&mut panel, "typed");
        clicks(&mut panel, p, "its text led there");
        assert_eq!(done(&mut panel, p, Task::Inspect), Ok(()));
        let ask = Kindly::Confirm;
        let (text, from) = (String::new(), at("typed"));
        let (id, again) = (1, false);
        let asks = Shown {
            id,
            ask,
            text,
            from,
            again,
        };
        panel.send(0, Event::Dialog(asks));
        let (dialog, accept, text) = (1, true, None);
        let answers = Task::AnswerDialog {
            dialog,
            accept,
            text,
        };
        assert_eq!(done(&mut panel, p, answers), Ok(()));
        comes(&mut panel, "answered");
        clicks(&mut panel, p, "its answer led there");
        // Once the user has done something in the page, it can be from them.
        panel.send(0, Event::Used);
        panel.tab(0).let_go();
        clicks(&mut panel, p, "the user pressed something there");
        // It was a download or a place in the page.
        panel.send(0, Event::Loading(true));
        panel.send(0, Event::Loading(false));
        panel.tab(0).let_go();
        clicks(&mut panel, p, "the page is still the same");
        panel.send(0, Event::Used);
        panel.tab(0).let_go();
        comes(&mut panel, "of-the-user");
        looks_first(&mut panel, p, "a page after a press of the user");
        clicks(&mut panel, p, "it has looked at that one");
        let url = at("e");
        assert_eq!(done(&mut panel, p, Task::Navigate { url }), Ok(()));
        for path in ["e", "f"] {
            comes(&mut panel, path);
        }
        clicks(&mut panel, p, "its address led there");

        // Much later, the page does it alone.
        panel.tab(0).long_ago();
        clicks(&mut panel, p, "the page is still there");
        panel.tab(0).long_ago();
        comes(&mut panel, "f");
        clicks(&mut panel, p, "the page has loaded itself again");
        panel.tab(0).long_ago();
        comes(&mut panel, "g");
        looks_first(&mut panel, p, "long after a click");
        // So it does if the agent has looked since the click.
        clicks(&mut panel, p, "it has looked again");
        assert_eq!(done(&mut panel, p, Task::Inspect), Ok(()));
        comes(&mut panel, "h");
        looks_first(&mut panel, p, "a look after a click");

        // Its address brings no page, and then the page of the user goes on.
        for (case, to, stays, fails) in [
            ("an address that did not open", "gone", "i", true),
            ("the user stays", "away", "i", false),
            ("a place in the page", "i#part", "i#part", false),
        ] {
            panel.tab(0).open_by_user(&at("i"));
            comes(&mut panel, "i");
            panel.tab(0).let_go();
            let url = at(to);
            assert_eq!(done(&mut panel, p, Task::Navigate { url }), Ok(()));
            panel.send(0, Event::Source(at(to)));
            panel.send(0, Event::Loading(true));
            panel.send(0, Event::Source(at(stays)));
            panel.send(0, Event::Loading(false));
            if fails {
                panel.send(0, Event::Error("No such host".into()));
            }
            comes(&mut panel, "j");
            looks_first(&mut panel, p, case);
        }
        // One that does open sends it on at once.
        panel.tab(0).open_by_user(&at("k"));
        comes(&mut panel, "k");
        panel.tab(0).let_go();
        let url = at("l");
        assert_eq!(done(&mut panel, p, Task::Navigate { url }), Ok(()));
        for path in ["l", "m"] {
            comes(&mut panel, path);
        }
        clicks(&mut panel, p, "its first address here led there");
    }
}
