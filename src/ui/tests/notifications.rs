use super::{
    alerts::{away, watch},
    background::{idle, send, stand_in, until},
    *,
};
use crate::store::{Appearance, Notify};
use notices::{Kind, News, Notice, Notices, System, Target, short, wanted};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Debug, PartialEq)]
enum Call {
    Show(Notice),
    Clear(String),
    Ask,
    Quit,
    Check,
    Settings,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Vec<Call>>>);

impl System for Fake {
    fn start(&self) {
        unreachable!("only the real window starts it")
    }
    fn ask(&self) {
        self.0.borrow_mut().push(Call::Ask);
    }
    fn check(&self) {
        self.0.borrow_mut().push(Call::Check);
    }
    fn settings(&self) {
        self.0.borrow_mut().push(Call::Settings);
    }
    fn quit(&self, _wait: Duration) {
        self.0.borrow_mut().push(Call::Quit);
    }
    fn show(&self, notice: Notice) {
        self.0.borrow_mut().push(Call::Show(notice));
    }
    fn clear(&self, key: String) {
        self.0.borrow_mut().push(Call::Clear(key));
    }
}

/// For the pictures of the settings, with or without the system in the way.
pub(super) fn attach(app: &mut App, blocked: bool) {
    Fake::attach(app);
    app.notices.reports.off(blocked);
}

impl Fake {
    fn attach(app: &mut App) -> Self {
        let fake = Self::default();
        app.notices.system = Some(Box::new(fake.clone()));
        let prefs = &mut app.desk.appearance;
        prefs.notify_done = Some(Notify::Away);
        prefs.notify_asks = Some(Notify::Away);
        fake
    }
    fn take(&self) -> Vec<Call> {
        let mut calls = self.0.borrow_mut().split_off(0);
        // It asks as often as it likes. The system's side does it once.
        calls.retain(|call| *call != Call::Ask);
        calls
    }
    // Titles, with a mark for those that come without a banner.
    fn said(&self) -> Vec<String> {
        let said = self.take().into_iter().map(|call| match call {
            Call::Show(n) if n.banner => n.title,
            Call::Show(n) => format!("({})", n.title),
            Call::Clear(_) => "cleared".into(),
            Call::Ask | Call::Check | Call::Settings => unreachable!(),
            Call::Quit => "quit".into(),
        });
        said.collect()
    }
}

fn asked(app: &App) -> bool {
    app.session_jobs(0).any(Job::waiting_on_user)
}

#[test]
fn a_chat_has_one_notification_until_it_is_seen() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        let fake = Fake::attach(&mut app);
        for text in ["First", "Second"] {
            send(&mut app, &ctx, p, text)?;
        }
        app.new_chat(&ctx, true);
        away(&mut app, &ctx, idle);
        let calls = fake.take();
        let id = &app.desk.sessions[0].id;
        let [Call::Show(notice)] = &calls[..] else {
            panic!("{calls:?}")
        };
        assert_eq!(notice.key, format!("chat-{id}"));
        assert_eq!(notice.title, format!("{} finished", p.name()));
        assert_eq!(notice.body, "Click to open the chat.");
        assert!(notice.banner && notice.sound);
        let key = notice.key.clone();

        // Looking at another chat, or closing the tab, leaves it alone.
        watch(&mut app, &ctx, true, |_| true);
        app.close_tab(&ctx, 0);
        away(&mut app, &ctx, |_| true);
        assert_eq!(fake.take(), []);
        app.activate(&ctx, 0);
        away(&mut app, &ctx, |_| true);
        assert_eq!(fake.take(), []);
        watch(&mut app, &ctx, true, |_| true);
        assert_eq!(fake.take(), [Call::Clear(key)]);

        // The chat in view needs none, and Stop is no news.
        send(&mut app, &ctx, p, "Seen")?;
        watch(&mut app, &ctx, true, idle);
        send(&mut app, &ctx, p, "native-stop")?;
        until(&mut app, &ctx, |a| a.jobs.contains_key(&0));
        app.jobs[&0].stop();
        away(&mut app, &ctx, idle);
        assert_eq!(fake.take(), []);
    }
    Ok(())
}

#[test]
fn a_request_says_what_kind_it_is_and_goes_with_its_answer() -> Result<()> {
    for p in BOTH {
        for (text, title) in [
            ("permission", "needs your approval"),
            ("question", "has a question"),
        ] {
            let (_f, _dir, mut app, ctx) = stand_in()?;
            let fake = Fake::attach(&mut app);
            send(&mut app, &ctx, p, text)?;
            app.new_chat(&ctx, true);
            away(&mut app, &ctx, asked);
            assert_eq!(fake.said(), [format!("{} {title}", p.name())]);
            // Stopping it ends the request too.
            app.jobs[&0].stop();
            away(&mut app, &ctx, idle);
            assert_eq!(fake.said(), ["cleared"]);
        }
    }
    Ok(())
}

#[test]
fn an_error_stays_until_the_chat_is_seen() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        let fake = Fake::attach(&mut app);
        send(&mut app, &ctx, p, "bg-parent-failed")?;
        app.new_chat(&ctx, true);
        away(&mut app, &ctx, idle);
        assert!(!app.desk.sessions[0].history.last().unwrap().failed);
        let error = format!("{} stopped with an error", p.name());
        assert_eq!(fake.said(), [error.clone(), format!("({error})")]);
        app.activate(&ctx, 0);
        watch(&mut app, &ctx, true, |_| true);
        assert_eq!(fake.said(), ["cleared"]);
        send(&mut app, &ctx, p, "Again")?;
        away(&mut app, &ctx, idle);
        assert_eq!(fake.said(), [format!("{} finished", p.name())]);
    }
    Ok(())
}

#[test]
fn the_settings_choose_which_news_is_told() -> Result<()> {
    use Kind::{Approval, Failed, Finished, Question};
    for (choice, front, back) in [
        (Notify::Never, false, false),
        (Notify::Away, false, true),
        (Notify::Others, true, true),
    ] {
        let mut prefs = Appearance {
            notify_done: Some(choice),
            notify_asks: None,
            ..Default::default()
        };
        for kind in [Finished, Failed] {
            assert_eq!(wanted(&prefs, kind, true), front);
            assert_eq!(wanted(&prefs, kind, false), back);
        }
        assert!(!wanted(&prefs, Approval, false));
        prefs.notify_done = None;
        prefs.notify_asks = Some(choice);
        for kind in [Approval, Question] {
            assert_eq!(wanted(&prefs, kind, true), front);
            assert_eq!(wanted(&prefs, kind, false), back);
        }
        assert!(!wanted(&prefs, Finished, false));
    }
    // Another chat finishes while initd is in front.
    for (choice, count) in [(Notify::Away, 0), (Notify::Others, 1)] {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        let fake = Fake::attach(&mut app);
        app.desk.appearance.notify_done = Some(choice);
        send(&mut app, &ctx, Provider::Claude, "Elsewhere")?;
        app.new_chat(&ctx, true);
        watch(&mut app, &ctx, true, idle);
        assert_eq!(fake.take().len(), count);
    }
    Ok(())
}

#[test]
fn nothing_private_is_in_a_notification() -> Result<()> {
    for names in [false, true] {
        let (f, _dir, mut app, ctx) = stand_in()?;
        let fake = Fake::attach(&mut app);
        app.desk.appearance.notify_names = names;
        send(&mut app, &ctx, Provider::Claude, "permission")?;
        app.desk.sessions[0].title = "Fix\nthe  cart\u{202e}".into();
        app.new_chat(&ctx, true);
        away(&mut app, &ctx, asked);
        let calls = fake.take();
        let [Call::Show(notice)] = &calls[..] else {
            panic!("{calls:?}")
        };
        assert_eq!(notice.title, "Claude needs your approval");
        let body = if names {
            "Fix the cart\\u{202e}"
        } else {
            "Click to open the chat."
        };
        assert_eq!(notice.body, body);
        let folder = f.root.file_name().unwrap().to_str().unwrap();
        assert!(!format!("{notice:?}").contains(folder));
    }

    // A request about a secret, and an error, with a marker in all they hold.
    let marker = "PRIVATE-MARKER";
    for names in [false, true] {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        let fake = Fake::attach(&mut app);
        app.desk.appearance.notify_names = names;
        app.new_chat(&ctx, true);
        app.activate(&ctx, 0);
        frame_away(&mut app, &ctx);
        let before = app.activity();
        send(&mut app, &ctx, Provider::Claude, "permission")?;
        app.activate(&ctx, 1);
        until(&mut app, &ctx, asked);
        let request = app.jobs.get_mut(&0).unwrap().sides[0].requests.back_mut();
        let request = request.unwrap();
        request.detail = marker.into();
        request.plan = Some(marker.into());
        request.reason = Some(marker.into());
        request.covers = Some(marker.into());
        let chat = &mut app.desk.sessions[0];
        chat.title = "Fix the cart".into();
        chat.draft.text = marker.into();
        chat.folders.push(marker.into());
        chat.history[0].body = marker.into();
        app.alert(&ctx, &before);

        let before = app.activity();
        app.jobs[&0].stop();
        until(&mut app, &ctx, idle);
        let end = app.desk.sessions[0].history.last_mut().unwrap();
        (end.failed, end.body) = (true, marker.into());
        app.alert(&ctx, &before);
        let calls = fake.take();
        let text = format!("{calls:?}");
        for title in ["Claude needs your approval", "Claude stopped with an error"] {
            assert!(text.contains(title), "{text}");
        }
        assert_eq!(text.contains("Fix the cart"), names);
        assert!(!text.contains(marker), "{text}");
    }
    assert_eq!(short(" \n "), None);
    let long = short(&"ä".repeat(80)).unwrap();
    assert_eq!(long, "ä".repeat(60) + "…");
    Ok(())
}

#[test]
fn the_settings_also_count_for_what_is_already_shown() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    let fake = Fake::attach(&mut app);
    app.desk.appearance.notify_names = true;
    send(&mut app, &ctx, Provider::Claude, "First")?;
    app.desk.sessions[0].title = "Fix the cart".into();
    app.new_chat(&ctx, true);
    away(&mut app, &ctx, idle);
    let shown = |fake: &Fake| match &fake.take()[..] {
        [Call::Show(n)] => n.clone(),
        calls => panic!("{calls:?}"),
    };
    let named = shown(&fake);
    assert_eq!(named.body, "Fix the cart");

    // The name goes at once and in silence, and only once.
    app.desk.appearance.notify_names = false;
    let frame = |app: &mut App| {
        watch(app, &ctx, true, |_| true);
    };
    frame(&mut app);
    let neutral = Notice {
        body: "Click to open the chat.".into(),
        banner: false,
        sound: false,
        ..named.clone()
    };
    assert_eq!(shown(&fake), neutral);
    app.desk.appearance.notify_names = true;
    frame(&mut app);
    assert_eq!(fake.take(), []);

    // Never for the other kind of news changes nothing here.
    app.desk.appearance.notify_asks = Some(Notify::Never);
    frame(&mut app);
    assert_eq!(fake.take(), []);
    app.desk.appearance.notify_done = Some(Notify::Never);
    frame(&mut app);
    assert_eq!(fake.take(), [Call::Clear(named.key)]);
    app.desk.appearance.notify_done = Some(Notify::Away);
    frame(&mut app);
    assert_eq!(fake.take(), []);

    // A request goes, and what the chat ended with before comes back.
    let mut b = Bench::new();
    b.news("a", Kind::Finished, true);
    b.news("a", Kind::Question, true);
    b.prefs.notify_asks = Some(Notify::Never);
    assert_eq!(b.flush(), ["(Claude finished)"]);
    assert_eq!(b.flush(), [""; 0]);
    Ok(())
}

// What is shown after some news, without any chat.
struct Bench {
    fake: Fake,
    notices: Notices,
    prefs: Appearance,
}

impl Bench {
    fn new() -> Self {
        let fake = Fake::default();
        let mut notices = Notices::default();
        notices.system = Some(Box::new(fake.clone()));
        Self {
            fake,
            notices,
            prefs: Appearance::default(),
        }
    }
    fn news(&mut self, chat: &str, kind: Kind, told: bool) -> Vec<String> {
        self.notices.add(
            News {
                target: Target::Chat(chat.into()),
                provider: Provider::Claude,
                kind,
            },
            told,
        );
        self.flush()
    }
    fn waits(&mut self, chat: &str, now: Option<(Provider, Kind)>) -> Vec<String> {
        let asks = |p| now.filter(|(who, _)| *who == p);
        self.notices.waits(&Target::Chat(chat.into()), asks);
        self.flush()
    }
    fn flush(&mut self) -> Vec<String> {
        self.notices.flush(&self.prefs, |_| None);
        self.fake.said()
    }
}

#[test]
fn a_request_comes_before_other_news_and_gives_it_back_quietly() {
    let mut b = Bench::new();
    assert_eq!(b.news("a", Kind::Finished, true), ["Claude finished"]);
    assert_eq!(b.news("a", Kind::Question, true), ["Claude has a question"]);
    // Its agents are done meanwhile, but the question still waits.
    assert_eq!(
        b.news("a", Kind::Finished, true),
        ["(Claude has a question)"]
    );
    let codex = Some((Provider::Codex, Kind::Approval));
    assert_eq!(b.waits("a", codex), ["(Codex needs your approval)"]);
    assert_eq!(b.waits("a", codex), [""; 0]);
    assert_eq!(b.waits("a", None), ["(Claude finished)"]);
    assert_eq!(b.waits("a", None), [""; 0]);

    // News that the settings held back does not come up later.
    assert_eq!(b.news("b", Kind::Finished, false), [""; 0]);
    assert_eq!(
        b.news("b", Kind::Approval, true),
        ["Claude needs your approval"]
    );
    assert_eq!(b.waits("b", None), ["cleared"]);
    // An error that was held back is still what the chat ended with.
    assert_eq!(b.news("c", Kind::Failed, false), [""; 0]);
    let error = "Claude stopped with an error";
    assert_eq!(b.news("c", Kind::Finished, true), [error]);
    assert_eq!(b.news("c", Kind::Failed, true), [error]);
    b.notices.seen(&Target::Chat("c".into()));
    b.notices.seen(&Target::Chat("c".into()));
    assert_eq!(b.fake.said(), ["cleared"]);
}

#[test]
fn chats_that_finish_together_ring_once() {
    let mut b = Bench::new();
    let rang = |b: &mut Bench, chat: &str| {
        b.notices.add(
            News {
                target: Target::Chat(chat.into()),
                provider: Provider::Codex,
                kind: Kind::Finished,
            },
            true,
        );
        b.notices.flush(&b.prefs, |_| None);
        let [Call::Show(n)] = &b.fake.take()[..] else {
            panic!("One notification for {chat}")
        };
        assert!(n.banner);
        n.sound
    };
    assert!(rang(&mut b, "a"));
    assert!(!rang(&mut b, "b"));
    b = Bench::new();
    b.prefs.notify_sound = false;
    assert!(!rang(&mut b, "a"));
}

fn commands(out: &egui::FullOutput) -> &[egui::ViewportCommand] {
    &out.viewport_output[&egui::ViewportId::ROOT].commands
}

fn frame_away(app: &mut App, ctx: &Context) -> egui::FullOutput {
    let input = egui::RawInput {
        focused: false,
        ..Default::default()
    };
    ctx.run(input, |ctx| app.render(ctx))
}

#[test]
fn a_click_brings_the_window_back_and_opens_its_chat() -> Result<()> {
    use egui::ViewportCommand::{Focus, Minimized};
    let (_dir, mut app, ctx) = app()?;
    let key = Target::Chat(app.desk.sessions[0].id.clone()).key();
    // The system may be faster than the window.
    app.notices.reports.click(key.clone());
    for _ in 0..2 {
        app.new_chat(&ctx, false);
    }
    app.close_tab(&ctx, 0);
    let out = frame_away(&mut app, &ctx);
    assert_eq!(app.desk.active, 0);
    assert!(app.desk.open_tabs.contains(&0));
    assert!(commands(&out).contains(&Minimized(false)));
    assert!(commands(&out).contains(&Focus));
    // It keeps asking until the window is there, but not for long.
    assert!(commands(&frame_away(&mut app, &ctx)).contains(&Focus));
    settled(&mut app, &ctx, [790, 570], 1.);
    assert!(!commands(&frame_away(&mut app, &ctx)).contains(&Focus));
    app.notices.reports.click(key.clone());
    frame_away(&mut app, &ctx);
    thread::sleep(Duration::from_millis(1100));
    frame_away(&mut app, &ctx);
    assert!(!commands(&frame_away(&mut app, &ctx)).contains(&Focus));

    // A dialog stays, and the chat opens after it.
    app.activate(&ctx, 1);
    app.dialog = Dialog::Help;
    app.notices.reports.click(key);
    let out = frame_away(&mut app, &ctx);
    assert!(commands(&out).contains(&Focus));
    assert_eq!((app.desk.active, app.dialog == Dialog::Help), (1, true));
    app.dialog = Dialog::None;
    frame_away(&mut app, &ctx);
    assert_eq!(app.desk.active, 0);

    for unknown in ["chat-gone", "something else", ""] {
        app.notices.reports.click(unknown.into());
        assert!(commands(&frame_away(&mut app, &ctx)).contains(&Focus));
        assert_eq!(app.desk.active, 0);
    }
    Ok(())
}

#[test]
fn permission_is_asked_during_work_in_view_and_quitting_clears_the_list() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    let fake = Fake::attach(&mut app);
    let asked = |fake: &Fake| fake.0.borrow().contains(&Call::Ask);
    watch(&mut app, &ctx, true, |_| true);
    send(&mut app, &ctx, Provider::Claude, "Away")?;
    away(&mut app, &ctx, idle);
    assert!(!asked(&fake));
    fake.take();
    for choice in [Notify::Never, Notify::Away] {
        app.desk.appearance.notify_done = Some(choice);
        app.desk.appearance.notify_asks = Some(choice);
        send(&mut app, &ctx, Provider::Claude, "In view")?;
        watch(&mut app, &ctx, true, idle);
        assert_eq!(asked(&fake), choice == Notify::Away);
    }
    fake.take();
    drop(app);
    assert_eq!(fake.take(), [Call::Quit]);

    // Without anything shown there is nothing to wait for.
    let (_dir, mut app, _) = super::app()?;
    let fake = Fake::attach(&mut app);
    drop(app);
    assert_eq!(fake.take(), []);
    Ok(())
}

#[test]
fn a_profile_from_before_the_choices_is_settled_once() -> Result<()> {
    use crate::store::Desk;
    let choices = |desk: &Desk| (desk.appearance.notify_done, desk.appearance.notify_asks);
    for (alerts, choice) in [(true, Notify::Away), (false, Notify::Never)] {
        let (_dir, mut app, ctx) = app()?;
        let mut old = serde_json::to_value(app.desk.appearance)?;
        old["alerts"] = alerts.into();
        for name in ["notify_done", "notify_asks", "notify_names", "notify_sound"] {
            old.as_object_mut().unwrap().remove(name).unwrap();
        }
        app.desk.appearance = serde_json::from_value(old)?;
        assert_eq!(choices(&app.desk), (None, None));
        let prefs = app.desk.appearance;
        assert!(!prefs.notify_names && prefs.notify_sound);
        assert!(app.save_now());
        let profile = app.store.dir.clone();
        drop(app);
        let mut app = open(profile)?;
        assert_eq!(choices(&app.desk), (Some(choice), Some(choice)));

        // The switch of the alert has no say in it after that.
        app.dialog = Dialog::Notifications;
        let size = [1100, 1300];
        let out = settled(&mut app, &ctx, size, 1.);
        let name = if cfg!(target_os = "macos") {
            "Bounce Dock icon"
        } else {
            "Flash taskbar button"
        };
        click(&mut app, &ctx, size, label_pos(&out, name));
        assert_eq!(app.desk.appearance.alerts, !alerts);
        assert!(app.save_now());
        let desk = saved(app)?;
        assert_eq!(desk.appearance.alerts, !alerts);
        assert_eq!(choices(&desk), (Some(choice), Some(choice)));
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn settings_change_the_choices_and_say_when_the_system_is_in_the_way() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1100, 1300];
    app.dialog = Dialog::Notifications;
    // This program has no notifications of its own.
    let out = settled(&mut app, &ctx, size, 0.);
    label_pos(&out, "Only in the installed app");
    let fake = Fake::attach(&mut app);
    let mut out = settled(&mut app, &ctx, size, 1.);
    assert!(!shows(&out, "Only in the installed app"));
    assert!(!mentions(&out, "Blocked by"));
    // Not in every frame.
    assert_eq!(fake.take(), [Call::Check]);
    for (name, choice) in [
        ("Chat finished", "Never"),
        ("Chat needs you", "Also for other chats in initd"),
    ] {
        let row = label_pos(&out, name).y;
        let list = texts(&out)
            .find(|t| t.galley.text() == "While I use another app" && (t.pos.y - row).abs() < 15.)
            .unwrap();
        let list = list.pos + list.galley.size() * 0.5;
        out = click(&mut app, &ctx, size, list);
        out = click(&mut app, &ctx, size, label_pos(&out, choice));
        label_pos(&out, choice);
    }
    for name in ["Show chat names", "Sound"] {
        out = click(&mut app, &ctx, size, label_pos(&out, name));
    }
    let prefs = app.desk.appearance;
    assert_eq!(prefs.notify_done, Some(Notify::Never));
    assert_eq!(prefs.notify_asks, Some(Notify::Others));
    assert!(prefs.notify_names && !prefs.notify_sound && prefs.alerts);

    app.notices.reports.off(true);
    let place = "Open system settings";
    let out = settled(&mut app, &ctx, size, 20.);
    assert!(mentions(&out, "Blocked by"));
    fake.take();
    click(&mut app, &ctx, size, label_pos(&out, place));
    assert!(fake.take().contains(&Call::Settings));
    app.notices.reports.off(false);
    assert!(!shows(&settled(&mut app, &ctx, size, 30.), place));
    assert!(app.save_now());
    assert!(saved(app)?.appearance == prefs);
    Ok(())
}
