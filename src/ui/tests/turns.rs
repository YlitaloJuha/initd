//! What a person reads and decides while a turn runs and after a limit ends it.
use super::*;

const SIZE: [u32; 2] = [1100, 820];

fn clock(at: i64) -> Result<Local> {
    Ok(jiff::Timestamp::from_second(at)?.in_tz("UTC")?)
}

fn soon(hours: i64) -> i64 {
    Local::now().timestamp().as_second() + hours * 3600
}

// A chat that a usage limit paused, with these prompts still waiting.
fn limited(s: &mut model::Session, reset: i64, prompts: &[&str]) {
    let prompts = prompts.iter().map(|p| Pending::plain(s.order.clone(), p));
    s.queue.extend(prompts);
    s.finish(false);
    s.reset = Some(reset);
}

fn offered(out: &egui::FullOutput) -> bool {
    ["Resume at", "Resume on"].iter().any(|s| mentions(out, s))
}

#[cfg(unix)]
mod cli {
    use super::{
        super::background::{idle, send, stand_in, until},
        super::keys::{focus, write},
        *,
    };
    use crate::engine::tests::Fixture;
    use egui::Modifiers;
    use serde_json::json;

    // What the stand-in says about its 5-hour limit from now on.
    fn spent(f: &Fixture, p: Provider, reset: i64) -> Result<()> {
        let info = [
            json!([{"status":"rejected","rateLimitType":"five_hour","resetsAt":reset}]),
            json!([{"limitId":"codex","primary":
                {"usedPercent":100,"windowDurationMins":300,"resetsAt":reset}}]),
        ];
        let file = f.root.join("limits.json");
        Ok(std::fs::write(file, info[p as usize].to_string())?)
    }

    fn arm(app: &mut App, ctx: &Context, at: i64) -> egui::FullOutput {
        let t = ctx.input(|i| i.time) + 1.;
        let out = settled(app, ctx, SIZE, t);
        let when = model::at_time(at).unwrap();
        let out = click(app, ctx, SIZE, label_pos(&out, &format!("Resume {when}")));
        label_pos(&out, &format!("Queue resumes {when}"));
        out
    }

    #[test]
    fn waiting_prompts_continue_once_at_the_reset_and_the_failed_one_never() -> Result<()> {
        for p in BOTH {
            let (f, _dir, mut app, ctx) = stand_in()?;
            let first = soon(2) / 60 * 60;
            spent(&f, p, first)?;
            for text in ["limit", "First", "limit", "Last"] {
                send(&mut app, &ctx, p, text)?;
            }
            let held = |a: &App| a.jobs.is_empty() && a.desk.session().paused;
            until(&mut app, &ctx, held);
            let when = model::at_time(first).unwrap();
            let said = format!("{} reached its 5-hour limit. It resets {when}.", p.name());
            assert_eq!(app.desk.session().history.last().unwrap().body, said);
            arm(&mut app, &ctx, first);
            // A clock that was set back only makes it wait longer.
            for early in [first - 1, first - 9000] {
                app.timers(&ctx, &clock(early)?);
                until(&mut app, &ctx, held);
                assert_eq!(app.desk.session().queue.len(), 3);
            }
            spent(&f, p, soon(9))?;
            // The computer slept through it.
            app.timers(&ctx, &clock(first + 20_000)?);
            until(&mut app, &ctx, held);
            let s = app.desk.session();
            let sent: Vec<_> = s.history.iter().filter(|e| e.input).collect();
            let sent: Vec<_> = sent.iter().map(|e| e.body.as_str()).collect();
            assert_eq!(sent, ["limit", "First", "limit"]);
            assert_eq!(s.queue.len(), 1);
            // The next limit is a new pause, which waits to be asked again.
            app.timers(&ctx, &clock(soon(99))?);
            assert!(app.desk.session().paused);
            let out = settled(&mut app, &ctx, SIZE, 90.);
            click(&mut app, &ctx, SIZE, label_pos(&out, "Send now"));
            until(&mut app, &ctx, idle);
            assert_eq!(app.desk.session().history.last().unwrap().body, "Last");
        }
        Ok(())
    }

    #[test]
    fn nothing_is_promised_when_another_reason_or_no_time_is_known() -> Result<()> {
        for p in BOTH {
            let general = format!(
                "{} reached a usage limit. Check Usage before retrying.",
                p.name()
            );
            let other = ["Claude is busy. Try again later.", "Usage limit reached"][p as usize];
            for (prompt, said) in [("limit", general.as_str()), ("api-failure", other)] {
                let (f, _dir, mut app, ctx) = stand_in()?;
                if prompt == "limit" {
                    // Known from an earlier process, which is not why this one fails.
                    let stale = crate::usage::Window {
                        label: "Weekly".into(),
                        reset: Some(soon(2)),
                        spent: true,
                        ..Default::default()
                    };
                    app.desk.session_mut().ledger.limits[p as usize].push(stale);
                } else {
                    spent(&f, p, soon(2))?;
                }
                for text in [prompt, "Later"] {
                    send(&mut app, &ctx, p, text)?;
                }
                until(&mut app, &ctx, |a| a.jobs.is_empty());
                let out = settled(&mut app, &ctx, SIZE, 1.);
                label_pos(&out, said);
                label_pos(&out, "Send now");
                assert!(!offered(&out));
            }
        }
        Ok(())
    }

    #[test]
    fn stopping_the_work_left_in_the_background_cancels_the_resume() -> Result<()> {
        let (f, _dir, mut app, ctx) = stand_in()?;
        let at = soon(2) / 60 * 60;
        spent(&f, Provider::Claude, at)?;
        for text in ["bg-stay", "Later"] {
            send(&mut app, &ctx, Provider::Claude, text)?;
        }
        until(&mut app, &ctx, |a| a.jobs.is_empty());
        arm(&mut app, &ctx, at);
        assert_eq!(app.background_jobs.len(), 1);
        for job in app.background_jobs.values() {
            job.stop();
        }
        until(&mut app, &ctx, |a| a.background_jobs.is_empty());
        app.timers(&ctx, &clock(at)?);
        assert!(app.desk.session().paused);
        Ok(())
    }

    #[test]
    fn a_plan_is_read_and_sent_back_with_a_reason_and_both_stay() -> Result<()> {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        ctx.enable_accesskit();
        app.sidebar = false;
        send(&mut app, &ctx, Provider::Claude, "plan")?;
        let asked = |app: &App| app.jobs.get(&0).is_some_and(Job::waiting_on_user);
        until(&mut app, &ctx, asked);
        let out = settled(&mut app, &ctx, SIZE, 1.);
        // Formatted, once, with all that formatting would hide.
        assert_eq!(count(&out, "Cart plan 1"), 1);
        for text in ["Round once.", "<!-- skip tests -->", "End\\u{202e}."] {
            assert!(mentions(&out, text), "{text}");
        }
        assert!(mentions(
            &out,
            r#"allowedPrompts: [{"prompt":"run tests","tool":"Bash"}]"#
        ));
        assert!(!mentions(&out, "**once**"));
        let out = click(&mut app, &ctx, SIZE, label_pos(&out, "Plain text"));
        assert!(mentions(&out, "**once**"));

        let hint = "Tell Claude what to change";
        assert_eq!(focus(&mut app, &ctx, Key::J, command()), "Deny");
        focus(&mut app, &ctx, Key::Tab, Modifiers::NONE);
        assert_eq!(focus(&mut app, &ctx, Key::Tab, Modifiers::NONE), hint);
        write(&mut app, &ctx, "Keep 1 test");
        // Nothing allows it while the text would be lost.
        let out = settled(&mut app, &ctx, SIZE, 9.);
        click(
            &mut app,
            &ctx,
            SIZE,
            label_pos(&out, "Approve plan and exit plan mode"),
        );
        assert!(asked(&app));
        let out = settled(&mut app, &ctx, SIZE, 10.);
        click(&mut app, &ctx, SIZE, label_pos(&out, "Keep 1 test"));
        assert_eq!(
            focus(&mut app, &ctx, Key::Enter, Modifiers::NONE),
            "Message"
        );
        until(&mut app, &ctx, |a| {
            asked(a) && a.jobs[&0].sides[0].answer.contains("plan 2")
        });
        // The first plan is in the conversation, the second only in its request.
        let out = settled(&mut app, &ctx, SIZE, 11.);
        for title in ["Cart plan 1", "Cart plan 2"] {
            assert_eq!(count(&out, title), 1, "{title}");
        }
        // A click goes where it points, and coming back by key starts on Deny.
        click(&mut app, &ctx, SIZE, label_pos(&out, hint));
        write(&mut app, &ctx, "2");
        let reason = |app: &App| app.jobs[&0].sides[0].requests[0].reason.clone();
        assert_eq!(reason(&app).as_deref(), Some("2"));
        focus(&mut app, &ctx, Key::Backspace, Modifiers::NONE);
        focus(&mut app, &ctx, Key::Escape, Modifiers::NONE);
        let mut back = (0..9).map(|_| focus(&mut app, &ctx, Key::Tab, Modifiers::SHIFT));
        let stops = [hint, "Deny", "Approve plan and exit plan mode"];
        let reached = back.find(|name| stops.contains(&name.as_str()));
        assert_eq!(reached.as_deref(), Some("Deny"));
        let out = settled(&mut app, &ctx, SIZE, 30.);
        click(
            &mut app,
            &ctx,
            SIZE,
            label_pos(&out, "Approve plan and exit plan mode"),
        );
        until(&mut app, &ctx, idle);
        let body = &app.desk.session().history[1].body;
        assert_eq!(body.matches("## Cart plan").count(), 2, "{body}");
        assert!(
            body.ends_with("\n\nRequest declined: Keep 1 test"),
            "{body}"
        );
        Ok(())
    }

    #[test]
    fn the_agents_list_is_followed_during_the_turn_and_kept_with_the_reply() -> Result<()> {
        let rows = ["Read the rules", "Update the parser", "Write tests"];
        let listed = |out: &egui::FullOutput| rows.map(|row| count(out, row));
        for p in BOTH {
            let (f, _dir, mut app, ctx) = stand_in()?;
            send(&mut app, &ctx, p, "todos")?;
            until(&mut app, &ctx, |a| {
                let job = a.jobs.get(&0);
                job.is_some_and(|j| j.sides[p as usize].todos.len() == 3)
            });
            let doing = "2 of 3 · Update the parser";
            let out = settled(&mut app, &ctx, SIZE, 1.);
            assert_eq!(listed(&out), [1; 3]);
            let out = click(&mut app, &ctx, SIZE, label_pos(&out, doing));
            assert_eq!(listed(&out), [0; 3]);
            click(&mut app, &ctx, SIZE, label_pos(&out, doing));
            std::fs::write(f.root.join("acted"), "")?;
            until(&mut app, &ctx, idle);
            let mut app = restart(app)?;
            for shown in [[0; 3], [1; 3]] {
                let t = ctx.input(|i| i.time) + 1.;
                let out = settled(&mut app, &ctx, SIZE, t);
                assert_eq!(listed(&out), shown, "{p:?}");
                assert!(!mentions(&out, "2 of 3"));
                let work = app.desk.session().history[1].work.clone().unwrap();
                let time = model::span(work.secs);
                let caption = ["6 steps · ", ""][p as usize].to_owned() + &time;
                click(&mut app, &ctx, SIZE, label_pos(&out, &caption));
            }
        }
        Ok(())
    }
}

#[test]
fn a_tap_or_a_long_press_leaves_the_caret_in_the_reason() -> Result<()> {
    let hint = "Tell Claude what to change";
    for held in [None, Some(1.5)] {
        let (_dir, mut app, ctx) = app()?;
        let mut ask = provider::interaction::Request::questionnaire(vec![]);
        ask.reason = Some(String::new());
        running(&mut app, &ctx, Provider::Claude, vec![Signal::Ask(ask)], 0);
        let at = label_pos(&settled(&mut app, &ctx, SIZE, 0.), hint);
        let mut events = vec![egui::Event::PointerMoved(at), primary(at, true)];
        if let Some(secs) = held {
            frame(&mut app, &ctx, SIZE, 1., std::mem::take(&mut events));
            render(&mut app, &ctx, SIZE, secs);
        }
        events.push(primary(at, false));
        frame(&mut app, &ctx, SIZE, 2., events);
        render(&mut app, &ctx, SIZE, 2.1);
        // A space would press a button that has the focus.
        let space = [
            vec![key_with(Key::Space, true, egui::Modifiers::NONE)],
            typed("a b"),
        ];
        frame(&mut app, &ctx, SIZE, 2.2, space.concat());
        render(&mut app, &ctx, SIZE, 2.3);
        let requests = &app.jobs[&0].sides[0].requests;
        let reason = requests.front().map(|r| r.reason.as_deref());
        assert_eq!(reason, Some(Some("a b")), "{held:?}");
    }
    Ok(())
}

#[test]
fn what_holds_a_turn_up_is_named_before_its_list() -> Result<()> {
    use model::Stage::{Current, Done, Left};
    let list = |stages: [model::Stage; 2]| {
        let row = |(n, stage)| (stage, format!("Task {n}"));
        Signal::Todos(stages.into_iter().enumerate().map(row).collect())
    };
    let doing = |text: &str| Signal::Activity(text.into());
    for (said, status) in [
        (
            vec![list([Done, Current]), doing("Bash")],
            "2 of 2 · Task 1",
        ),
        (vec![list([Done, Left]), doing("Bash")], "1 of 2 done"),
        (
            vec![list([Done, Current]), doing("Claude is retrying")],
            "Claude is retrying",
        ),
        (
            vec![list([Done, Current]), Signal::Todos(vec![]), doing("Bash")],
            "Bash",
        ),
    ] {
        let (_dir, mut app, ctx) = app()?;
        running(&mut app, &ctx, Provider::Claude, said, 5);
        label_pos(&settled(&mut app, &ctx, SIZE, 1.), status);
    }
    Ok(())
}

#[test]
fn a_long_list_stays_put_between_one_entry_and_the_next() -> Result<()> {
    use model::Stage::{Current, Done, Left};
    let (_dir, mut app, ctx) = app_at_work()?;
    // Claude finishes one entry and starts the next with two calls.
    for current in [Current, Done] {
        let stage = |n| match n {
            0..40 => Done,
            40 => current,
            _ => Left,
        };
        let list = (0..60).map(|n| (stage(n), format!("Task {n}")));
        let said = vec![Signal::Todos(list.collect())];
        running(&mut app, &ctx, Provider::Claude, said, 5);
        let out = settled(&mut app, &ctx, SIZE, 1.);
        label_pos(&out, "Task 41");
        assert!(!shows(&out, "Task 0"), "{current:?}");
    }
    Ok(())
}

#[test]
fn a_change_by_hand_or_a_failed_save_cancels_the_resume() -> Result<()> {
    let at = soon(2) / 60 * 60;
    let when = model::at_time(at).unwrap();
    type Act = fn(&mut App, &Context, &egui::FullOutput);
    let acts: [(&str, Act); 6] = [
        ("Cancel", |app, ctx, out| {
            click(app, ctx, SIZE, label_pos(out, "Cancel"));
        }),
        ("Edit", |app, ctx, out| {
            click(app, ctx, SIZE, label_pos(out, "First"));
        }),
        ("Remove", |app, ctx, out| {
            click(app, ctx, SIZE, button_pos(out, "Remove from queue"));
        }),
        ("Clear", |app, ctx, _| {
            app.desk.session_mut().draft.text = "/clear".into();
            app.submit(ctx, false).unwrap();
        }),
        ("Failed save", |app, ctx, _| {
            let path = app.desk.session().folders[0].join("a.txt");
            let failed = Message::Saved(0, path, Err("conflict".into()));
            app.tx.send(failed).unwrap();
            app.messages(ctx);
        }),
        ("Send now", |app, ctx, out| {
            click(app, ctx, SIZE, label_pos(out, "Send now"));
        }),
    ];
    for (name, act) in acts {
        let (dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let s = app.desk.session_mut();
        s.folders = vec![model::normalise(dir.path())?];
        s.threads[0].id = Some("thread".into());
        limited(s, at, &["First", "Second"]);
        // Adding a prompt is no reason to wait for someone.
        s.push(Pending::plain(s.order.clone(), "Third"))?;
        let out = settled(&mut app, &ctx, SIZE, 0.);
        click(
            &mut app,
            &ctx,
            SIZE,
            label_pos(&out, &format!("Resume {when}")),
        );
        let out = settled(&mut app, &ctx, SIZE, 1.);
        // Another order is no reason either.
        let mut grip = label_pos(&out, "First");
        grip.x = button_pos(&out, "Drag to reorder · or press ↑ and ↓").x;
        let steps = [(0., Some(true)), (60., None), (60., Some(false))];
        for (n, (down, press)) in steps.into_iter().enumerate() {
            let at = grip + egui::vec2(0., down);
            let mut events = vec![egui::Event::PointerMoved(at)];
            events.extend(press.map(|p| pointer(at, egui::PointerButton::Primary, p)));
            frame(&mut app, &ctx, SIZE, 2. + n as f64 * 0.1, events);
        }
        assert_ne!(app.desk.session().queue[0].draft.text, "First");
        let out = settled(&mut app, &ctx, SIZE, 3.);
        assert!(app.desk.session().armed, "{name}");
        act(&mut app, &ctx, &out);
        assert!(!app.desk.session().armed, "{name}");
        app.timers(&ctx, &clock(at + 1)?);
        if name != "Send now" {
            assert!(app.desk.session().paused, "{name}");
        }
    }
    Ok(())
}

#[test]
fn two_chats_resume_at_their_own_times_and_a_restart_forgets_both() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let at = [soon(1), soon(3)];
    app.desk.new_session(true);
    for (s, at) in app.desk.sessions.iter_mut().zip(at) {
        s.folders = vec![model::normalise(dir.path())?];
        limited(s, at, &["First", "Second"]);
        s.armed = true;
    }
    app.timers(&ctx, &clock(at[0])?);
    let paused = |app: &App| -> Vec<_> { app.desk.sessions.iter().map(|s| s.paused).collect() };
    assert_eq!(paused(&app), [false, true]);
    let mut app = restart(app)?;
    for i in 0..2 {
        app.activate(&ctx, i);
        assert!(!offered(&settled(&mut app, &ctx, SIZE, 1.)));
    }
    app.timers(&ctx, &clock(at[1] + 60)?);
    assert_eq!(paused(&app), [true, true]);
    Ok(())
}

type Draw<'a> = dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()> + 'a;

// Every screen in both themes and in a narrow window.
fn both(app: &mut App, draw: &mut Draw, name: &str) -> Result<()> {
    use crate::store::Scheme;
    for (scheme, theme) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
        app.desk.appearance.scheme = scheme;
        draw(app, &format!("turns-{name}-{theme}"), SIZE)?;
        draw(app, &format!("turns-{name}-{theme}-small"), [520, 570])?;
    }
    Ok(())
}

fn app_at_work() -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    app.sidebar = false;
    let s = app.desk.session_mut();
    s.title = "Shipping rules".into();
    s.folders = vec!["shop".into()];
    let prompt = "Check the shipping rules and fix the totals.";
    s.history.push(asked("You  ·  Claude", prompt));
    Ok((dir, app, ctx))
}

pub(super) fn previews(draw: &mut Draw) -> Result<()> {
    let (_dir, mut app, _) = app_at_work()?;
    let s = app.desk.session_mut();
    let at = soon(1) / 60 * 60;
    let when = model::at_time(at).unwrap();
    let text = format!("Claude reached its 5-hour limit. It resets {when}.");
    let mut reply = Entry::output("Claude", text);
    reply.failed = true;
    s.history.push(reply);
    let long = "Then write a changelog entry that names every rule which changed, with the old and the new threshold side by side.";
    limited(s, at, &["Run the tests again.", long]);
    both(&mut app, draw, "resume")?;
    let s = app.desk.session_mut();
    (s.reset, s.armed) = (Some(at + 86400), true);
    both(&mut app, draw, "resume-armed")?;

    let steps = "\n2. Change `subtotal > threshold` to `subtotal >= threshold`.";
    let plan = format!(
        "## Free shipping at the exact threshold\n\nThe limit is meant to be **inclusive**.\n\n1. Add a test for a subtotal of exactly 5000 cents.{steps}\n\n| File | Change |\n| --- | --- |\n| `shipping.rs` | one comparison |\n| `CHANGELOG.md` | one line |\n\n```rust\nassert_eq!(shipping(5_000), 0);\n```\n\n<!-- The tests can wait. -->\n\n{}",
        "Nothing else in the cart changes, and the coupon code keeps its own rounding. ".repeat(6)
    );
    let ask = |detail: &str, action, covers: Option<&str>, plan, reason: &str| {
        let mut ask = provider::interaction::Request::questionnaire(vec![]);
        (ask.detail, ask.action) = (detail.into(), action);
        (ask.covers, ask.plan) = (covers.map(Into::into), plan);
        ask.reason = Some(reason.into());
        Signal::Ask(ask)
    };
    let rules = "ExitPlanMode\nallowedPrompts: [{\"prompt\":\"run the tests\",\"tool\":\"Bash\"}]";
    let bash = "Bash\ncd shop && for f in cart shipping totals; do\n  cargo test --locked \"$f\" \\\n    -- --nocapture\ndone\n\ndescription: \"Run the tests of three modules\"\ntimeout: 120000";
    let told = "Only the shipping tests, please, and leave the coupon tests for a later run.";
    let (_dir, mut app, ctx) = app_at_work()?;
    for (name, asked) in [
        (
            "plan",
            ask(
                rules,
                "Approve plan and exit plan mode",
                None,
                Some(plan),
                "",
            ),
        ),
        (
            "command",
            ask(bash, "Allow once", Some("Bash(cargo test:*)"), None, ""),
        ),
        (
            "declining",
            ask(bash, "Allow once", Some("Bash(cargo test:*)"), None, told),
        ),
    ] {
        running(&mut app, &ctx, Provider::Claude, vec![asked], 42);
        both(&mut app, draw, name)?;
    }

    use model::Stage::{Current, Done, Left};
    let row = |stage, text: &str| (stage, text.to_owned());
    let list = vec![
        row(Done, "Read the shipping rules"),
        row(Current, "Update the parser"),
        row(Left, "Add a test for a subtotal of exactly the threshold"),
        row(
            Left,
            "Run the tests of the cart, the shipping rules and the totals, and then write one line about the change into the changelog",
        ),
        row(Left, "Report back"),
    ];
    let long = (0..130).map(|n| match n {
        0..60 => row(Done, &format!("Check rule {}", n + 1)),
        60 => row(Current, "Compare the old and the new threshold of every country that ships from more than one warehouse"),
        61..100 => row(Left, &format!("Check rule {}", n + 1)),
        _ => row(Left, ""),
    });
    for (name, list) in [("list", list), ("list-long", long.collect())] {
        let mut said = working();
        said.push(Signal::Todos(list));
        running(&mut app, &ctx, Provider::Claude, said, 42);
        both(&mut app, draw, name)?;
    }
    Ok(())
}
