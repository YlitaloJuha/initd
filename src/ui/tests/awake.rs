// Only the real window's own frame keeps the computer awake. These tests ask whether it should.
use super::{
    background::{idle, send, stand_in, until},
    *,
};

fn asked(app: &App) -> bool {
    app.session_jobs(0).any(Job::waiting_on_user)
}

#[test]
fn a_queue_keeps_the_computer_awake_without_a_gap_until_it_asks_or_ends() -> Result<()> {
    let size = [790, 570];
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        assert!(!app.stay_awake());
        for text in ["First", "Second", "permission", "Third"] {
            send(&mut app, &ctx, p, text)?;
        }
        // It need not be the chat in front.
        app.new_chat(&ctx, true);
        let awake = |a: &App| assert!(a.agents_work() || asked(a) || idle(a));
        until(&mut app, &ctx, |a| {
            awake(a);
            asked(a)
        });
        assert!(!app.agents_work() && app.desk.sessions[0].queue.len() == 1);
        app.activate(&ctx, 0);
        settled(&mut app, &ctx, size, 1.);
        let out = settled(&mut app, &ctx, size, 1.5);
        click(&mut app, &ctx, size, label_pos(&out, "Deny"));
        until(&mut app, &ctx, |a| {
            awake(a);
            idle(a)
        });
        assert_eq!(app.desk.session().history.last().unwrap().body, "Third");
        assert!(!app.agents_work());
    }
    Ok(())
}

#[test]
fn prompts_that_wait_for_a_person_do_not_keep_the_computer_awake() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        send(&mut app, &ctx, p, "api-failure")?;
        send(&mut app, &ctx, p, "Later")?;
        until(&mut app, &ctx, |a| a.jobs.is_empty());
        let s = app.desk.session();
        assert!(s.paused && s.queue.len() == 1 && !app.agents_work());
        // Resumed, it would go on, but not past an open question about closing initd.
        app.desk.session_mut().paused = false;
        assert!(app.agents_work());
        app.dialog = Dialog::Closing;
        assert!(!app.agents_work());
        app.dialog = Dialog::None;
        app.desk.session_mut().queue.clear();
        app.desk.session_mut().draft.text = "Held back with Ctrl+Enter".into();
        app.submit(&ctx, true)?;
        assert!(app.desk.session().staged && !app.agents_work());
    }
    Ok(())
}

#[test]
fn background_agents_keep_the_computer_awake_but_a_running_server_does_not() -> Result<()> {
    for p in BOTH {
        for server in [false, true] {
            let (_f, _dir, mut app, ctx) = stand_in()?;
            let commands = ["bg-server", "bg-terminal"];
            let prompt = if server {
                commands[p as usize]
            } else {
                "bg-stay"
            };
            send(&mut app, &ctx, p, prompt)?;
            assert!(app.stay_awake());
            until(&mut app, &ctx, |a| {
                let mut jobs = a.background_jobs.values();
                jobs.any(|job| !job.sides[p as usize].targets.is_empty())
            });
            assert_eq!(app.agents_work(), !server, "{p:?}");
            // It stays awake a little longer, in case the provider still has something to add.
            assert!(app.stay_awake());
            app.awake.worked = Instant::now().checked_sub(Duration::from_secs(40));
            assert_eq!(app.stay_awake(), !server);
            // A prompt that cannot start before the server ends does not wait for it all night.
            let s = app.desk.session_mut();
            s.order.profiles[p as usize].mode = p.modes()[1].0.into();
            send(&mut app, &ctx, p, "Later")?;
            assert_eq!(app.desk.session().queue.len(), 1);
            assert_eq!(app.agents_work(), !server);
            app.desk.appearance.keep_awake = false;
            assert!(!app.stay_awake());
            app.background_jobs[&(0, p)].stop();
            until(&mut app, &ctx, idle);
        }
    }
    Ok(())
}
