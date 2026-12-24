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
mod limits {
    use super::{
        super::background::{idle, send, stand_in, until},
        *,
    };
    use crate::engine::tests::Fixture;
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

pub(super) fn previews(draw: &mut Draw) -> Result<()> {
    let (_dir, mut app, _) = app()?;
    app.sidebar = false;
    let s = app.desk.session_mut();
    s.title = "Shipping rules".into();
    s.folders = vec!["shop".into()];
    let prompt = "Check the shipping rules and fix the totals.";
    s.history.push(asked("You  ·  Claude", prompt));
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
    both(&mut app, draw, "resume-armed")
}
