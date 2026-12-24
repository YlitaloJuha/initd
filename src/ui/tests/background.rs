use super::*;
use crate::engine::tests::Fixture;

mod live;

fn send(app: &mut App, ctx: &Context, provider: Provider, text: &str) -> Result<()> {
    let s = app.desk.session_mut();
    s.order.route = Route::Single(provider);
    s.draft.text = text.into();
    // As a person must: Ctrl+Enter is the only way to wait behind earlier work.
    let wait = app.prompt_must_wait();
    app.submit(ctx, wait)?;
    app.dispatch(ctx);
    Ok(())
}

pub(super) fn until(app: &mut App, ctx: &Context, done: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        app.dispatch(ctx);
        if done(app) {
            return;
        }
        assert!(
            Instant::now() < end,
            "Stalled. History {:?}, queue {:?}",
            app.desk.sessions[0].history,
            app.desk.sessions[0].queue
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn idle(app: &App) -> bool {
    app.jobs.is_empty() && app.background_jobs.is_empty() && app.desk.sessions[0].queue.is_empty()
}

#[test]
fn queued_follow_up_uses_the_same_process_after_switching_sessions() -> Result<()> {
    for p in BOTH {
        let f = Fixture::new()?;
        let (dir, mut app, ctx) = app()?;
        app.setup.info = f.providers.clone();
        app.desk.session_mut().folders = vec![f.root.clone()];
        send(&mut app, &ctx, p, "bg-reuse")?;
        send(&mut app, &ctx, p, "Follow up now.")?;
        app.desk.new_session(true);
        until(&mut app, &ctx, idle);
        assert!(app.desk.session().history.is_empty());
        assert_eq!(app.desk.active, 1);
        assert!(app.ready_to_exit());
        drop(app);
        let (_, desk) = Store::open(dir.path().join("store"))?;
        let s = &desk.sessions[0];
        assert!(!s.interrupted && !s.paused && !s.background.contains(&true));
        let messages: Vec<_> = s.history.iter().map(|e| e.body.as_str()).collect();
        assert_eq!(
            messages,
            [
                "bg-reuse",
                "Started the review.",
                "Follow up now.",
                "Same conversation.",
                "Totals verified.",
                "Review complete."
            ],
            "{p:?}"
        );
        assert_eq!(s.ledger.records.len(), 3);
        let rows = &s.ledger.records;
        assert!(!rows[0].background && !rows[1].background && rows[2].background);
        assert_eq!(rows[2].ms, 0);
        for r in &s.ledger.records {
            assert_eq!(r.charges[0].tokens.unwrap().total(), 10);
        }
        assert_eq!(s.subsessions[0].status, "completed");
    }
    Ok(())
}

#[test]
fn separate_turns_reuse_a_background_session_with_their_own_macro() -> Result<()> {
    for p in BOTH {
        let f = Fixture::new()?;
        let (_dir, mut app, ctx) = app()?;
        app.setup.info = f.providers.clone();
        let i = p as usize;
        app.setup.info[i].models.push(model::Model {
            id: "fixture".into(),
            name: "Fixture".into(),
            ..Default::default()
        });
        let s = app.desk.session_mut();
        s.folders = vec![f.root.clone()];
        s.order.profiles[i].model = "fixture".into();
        send(&mut app, &ctx, p, "bg-batch")?;
        app.desk.session_mut().order.profiles[i].steering = "Stay brief.".into();
        for text in ["First.", "Second."] {
            app.desk.session_mut().draft.text = text.into();
            let wait = app.prompt_must_wait();
            app.submit(&ctx, wait)?;
        }
        app.desk.session_mut().order.profiles[i].steering.clear();
        until(&mut app, &ctx, idle);
        let s = app.desk.session();
        assert!(!s.paused && s.history.iter().all(|e| !e.failed));
        assert_eq!(s.history[2].body, "First.");
        assert_eq!(s.history[4].body, "Second.");
        assert_eq!(s.history[4].macros, [(p, "Stay brief.".to_owned())]);
        assert_eq!(s.history[2].macros, [(p, "Stay brief.".to_owned())]);
        assert_eq!(s.history[3].body, "Same conversation.");
        assert_eq!(s.ledger.records.len(), 4);
    }
    Ok(())
}

#[test]
fn background_notification_during_a_queued_claude_turn_is_metered_separately() -> Result<()> {
    let f = Fixture::new()?;
    let (_dir, mut app, ctx) = app()?;
    app.setup.info = f.providers.clone();
    app.desk.session_mut().folders = vec![f.root.clone()];
    send(&mut app, &ctx, Provider::Claude, "bg-race")?;
    send(&mut app, &ctx, Provider::Claude, "Follow up now.")?;
    until(&mut app, &ctx, idle);
    let s = app.desk.session();
    let messages: Vec<_> = s.history.iter().map(|entry| entry.body.as_str()).collect();
    assert_eq!(
        messages,
        [
            "bg-race",
            "Started the review.",
            "Follow up now.",
            "Totals verified.",
            "Review complete.",
            "Same conversation."
        ]
    );
    assert_eq!(s.history[4].author, "Claude · Background");
    let records = &s.ledger.records;
    assert_eq!(records.len(), 3);
    assert!(!records[0].background && records[1].background && !records[2].background);
    assert!(
        records
            .iter()
            .all(|r| r.charges[0].tokens.unwrap().total() == 10)
    );
    Ok(())
}

#[test]
fn individual_stop_button_targets_the_selected_agent_from_another_session() -> Result<()> {
    for p in BOTH {
        let f = Fixture::new()?;
        let (_dir, mut app, ctx) = app()?;
        app.setup.info = f.providers.clone();
        app.desk.session_mut().folders = vec![f.root.clone()];
        send(&mut app, &ctx, p, "bg-siblings")?;
        until(&mut app, &ctx, |a| a.background_jobs.contains_key(&(0, p)));
        app.new_chat(&ctx, true);
        app.tab = Tab::Agents;
        app.sidebar = true;
        let size = [790, 570];
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.2);
        let count = label_pos(&out, "2 active");
        let toggle = count + egui::vec2(34., 0.);
        let folded = click(&mut app, &ctx, size, toggle);
        assert!(!folded.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Review the discount rules")));
        assert_eq!(app.desk.active, 1);
        let out = click(&mut app, &ctx, size, toggle);
        let selected = label_pos(&out, "Review the discount rules");
        let other = label_pos(&out, "Check the cart totals");
        let stop = out
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Circle(circle) = &s.shape
                    && circle.radius == 6.5
                    && (circle.center.y - selected.y).abs() < 5.
                    && circle.center.y < other.y
                    && circle.center.x > selected.x
                {
                    return Some(circle.center);
                }
                None
            })
            .context("Missing Stop button beside the selected agent")?;
        click(&mut app, &ctx, size, stop);
        until(&mut app, &ctx, idle);
        assert_eq!(app.desk.active, 1);
        assert!(app.desk.session().history.is_empty());
        let s = &app.desk.sessions[0];
        for (id, status) in [("sibling", "stopped"), ("worker", "completed")] {
            assert!(
                s.subsessions
                    .iter()
                    .any(|a| a.id == id && a.status == status)
            );
        }
    }
    Ok(())
}

#[test]
fn simultaneous_background_providers_only_stop_the_selected_session() -> Result<()> {
    let f = Fixture::new()?;
    let (_dir, mut app, ctx) = app()?;
    app.setup.info = f.providers.clone();
    app.desk.session_mut().folders = vec![f.root.clone()];
    for p in BOTH {
        send(&mut app, &ctx, p, "bg-stay")?;
        until(&mut app, &ctx, |a| a.background_jobs.contains_key(&(0, p)));
        assert!(app.provider_busy(p));
    }
    assert!(app.jobs.is_empty() && !app.ready_to_exit());
    let size = [790, 570];
    app.tab = Tab::Agents;
    app.sidebar = true;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    label_pos(&out, "Stop all Codex work in this session");
    click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Stop all Claude work in this session"),
    );
    until(&mut app, &ctx, |a| !a.provider_busy(Provider::Claude));
    assert!(app.provider_busy(Provider::Codex));
    assert_eq!(app.desk.session().background, [false, true]);
    app.dialog = Dialog::Closing;
    app.desk.session_mut().draft.text = "Wait until I return.".into();
    app.submit(&ctx, false)?;
    render(&mut app, &ctx, size, 1.);
    let out = render(&mut app, &ctx, size, 1.3);
    click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Stop background work"),
    );
    until(&mut app, &ctx, |a| a.background_jobs.is_empty());
    assert!(app.ready_to_exit());
    assert!(app.desk.session().paused && app.desk.session().queue.len() == 1);
    assert_eq!(app.desk.session().background, [false, false]);
    Ok(())
}

#[test]
fn pending_background_answers_stay_with_their_session_and_draft() -> Result<()> {
    for p in BOTH {
        let f = Fixture::new()?;
        let (_dir, mut app, ctx) = app()?;
        app.setup.info = f.providers.clone();
        app.desk.session_mut().folders = vec![f.root.clone()];
        send(&mut app, &ctx, p, "bg-ask")?;
        app.desk.session_mut().draft.text = "Hold this.".into();
        app.desk.new_session(true);
        until(&mut app, &ctx, |a| {
            a.background_jobs
                .get(&(0, p))
                .is_some_and(|job| !job.sides[p as usize].requests.is_empty())
        });
        assert_eq!(app.keeper().1, "Waiting for you");
        assert!(app.desk.session().history.is_empty());
        app.activate(&ctx, 0);
        let size = [790, 570];
        render(&mut app, &ctx, size, 0.);
        let mut out = render(&mut app, &ctx, size, 0.3);
        if p == Provider::Claude {
            out = click(&mut app, &ctx, size, label_pos(&out, "Src"));
        }
        out = click(&mut app, &ctx, size, label_pos(&out, "Tests"));
        click(&mut app, &ctx, size, label_pos(&out, "Send answers"));
        until(&mut app, &ctx, idle);
        assert_eq!(app.desk.session().draft.text, "Hold this.");
        assert_eq!(
            app.desk.session().history.last().unwrap().body,
            "Review complete."
        );
    }
    Ok(())
}

#[test]
fn incompatible_permissions_and_timers_wait_for_live_agents() -> Result<()> {
    for p in BOTH {
        let f = Fixture::new()?;
        let (_dir, mut app, ctx) = app()?;
        app.setup.info = f.providers.clone();
        app.desk.session_mut().folders = vec![f.root.clone()];
        send(&mut app, &ctx, p, "bg-stay")?;
        until(&mut app, &ctx, |a| !a.background_jobs.is_empty());
        let s = app.desk.session();
        let now = Local::now();
        app.desk.schedules.push(schedule_for(s, &now));
        app.timers(&ctx, &now);
        assert!(app.desk.schedules[0].status.contains("Skipped"));
        assert!(app.desk.session().queue.is_empty());
        app.desk.session_mut().order.profiles[p as usize].mode = p.modes()[1].0.into();
        send(&mut app, &ctx, p, "After the old session closes.")?;
        assert!(app.waiting_for_background(0) && app.jobs.is_empty());
        assert_eq!(app.desk.session().queue.len(), 1);
        app.background_jobs[&(0, p)].stop();
        until(&mut app, &ctx, idle);
        assert_eq!(
            app.desk.session().history.last().unwrap().body,
            "After the old session closes."
        );
    }
    Ok(())
}

// Additional offline tests for recovery and provider event handling.
fn recovery_probe_restart(p: Provider, extra_save: bool) -> Result<()> {
    let f = Fixture::new()?;
    let (dir, mut app, ctx) = app()?;
    app.setup.info = f.providers.clone();
    app.desk.session_mut().folders = vec![f.root.clone()];
    send(&mut app, &ctx, p, "native-stop")?;
    until(&mut app, &ctx, |a| {
        a.desk.session().thread(p, false).id.is_some()
    });
    let expected = app.desk.session().thread(p, false).id.clone();
    for _ in 0..90 {
        app.dispatch(&ctx);
        app.save_due(&ctx, false);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(app.desk.session().interrupted);
    if extra_save {
        assert!(app.save_now());
    }
    // Suppress the graceful Drop save so we read the last on-disk checkpoint.
    // The test still drops the provider job, cancelling the fixture process.
    app.ready_to_close = true;
    drop(app);
    let (_store, desk) = Store::open(dir.path().join("store"))?;
    let s = desk.session();
    assert!(s.paused && !s.interrupted && s.queue.is_empty());
    assert_eq!(s.history[0].body, "native-stop");
    assert_eq!(
        s.thread(p, false).id,
        expected,
        "{p:?} native identity after restart"
    );
    Ok(())
}

#[test]
fn recovery_probe_claude() -> Result<()> {
    recovery_probe_restart(Provider::Claude, false)
}

#[test]
fn recovery_probe_codex() -> Result<()> {
    recovery_probe_restart(Provider::Codex, false)
}

#[test]
fn recovery_probe_explicit_save_control() -> Result<()> {
    for p in BOTH {
        recovery_probe_restart(p, true)?;
    }
    Ok(())
}

#[test]
fn recovery_probe_invited_participant() -> Result<()> {
    use Provider::{Claude, Codex};
    let f = Fixture::new()?;
    let (dir, mut app, ctx) = app()?;
    app.setup.info = f.providers.clone();
    app.desk.session_mut().folders = vec![f.root.clone()];
    send(&mut app, &ctx, Codex, "native-stop with @Claude")?;
    let known = |p| move |a: &App| a.desk.session().thread(p, false).id.is_some();
    until(&mut app, &ctx, known(Codex));
    assert!(!known(Claude)(&app));
    std::fs::write(f.root.join("join"), "")?;
    until(&mut app, &ctx, known(Claude));
    // As in recovery_probe_restart, read the last checkpoint before shutdown.
    app.ready_to_close = true;
    drop(app);
    let (_store, desk) = Store::open(dir.path().join("store"))?;
    let threads = BOTH.map(|p| desk.session().thread(p, false).id.clone());
    assert_eq!(
        threads,
        ["claude-thread", "codex-thread"].map(|id| Some(id.to_owned()))
    );
    Ok(())
}

#[test]
fn recovery_probe_failed_before_launch() -> Result<()> {
    let f = Fixture::new()?;
    let (dir, mut app, ctx) = app()?;
    app.setup.info = f.providers.clone();
    app.setup.info[1].fingerprint.as_mut().unwrap().len += 1;
    app.desk.session_mut().folders = vec![f.root.clone()];
    send(&mut app, &ctx, Provider::Codex, "Draft a review")?;
    until(&mut app, &ctx, |a| {
        a.jobs.is_empty() && a.desk.session().paused
    });
    drop(app);
    let (_store, desk) = Store::open(dir.path().join("store"))?;
    let s = desk.session();
    assert!(s.history.last().unwrap().body.contains("CLI changed"));
    assert!(s.ledger.records.is_empty() && s.paused);
    assert_eq!(
        s.queue.front().map(|q| q.draft.text.as_str()),
        Some("Draft a review"),
        "History still contains the input = {}",
        s.history.iter().any(|e| e.body == "Draft a review")
    );
    Ok(())
}

#[test]
fn queued_steer_delivers_once_and_preserves_a_separate_draft() -> Result<()> {
    for p in BOTH {
        let f = Fixture::new()?;
        let (dir, mut app, ctx) = app()?;
        app.setup.info = f.providers.clone();
        app.desk.session_mut().folders = vec![f.root.clone()];
        send(&mut app, &ctx, p, "steer-read")?;
        app.desk.session_mut().draft.text = "Use dry run".into();
        app.submit(&ctx, true)?;
        until(&mut app, &ctx, |a| {
            a.jobs
                .get(&0)
                .is_some_and(|j| j.steer_input(a.desk.session(), Some(0)).is_ok())
        });
        ctx.enable_accesskit();
        let size = [1100, 720];
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.1);
        let at = label_pos(&out, "Steer now");
        app.desk.session_mut().draft.text = "Next draft".into();
        click(&mut app, &ctx, size, at);
        assert!(app.desk.session().queue.is_empty());
        assert_eq!(app.desk.session().draft.text, "Next draft");
        until(&mut app, &ctx, idle);
        drop(app);
        let (_, desk) = Store::open(dir.path().join("store"))?;
        let s = desk.session();
        assert!(s.steering.is_none() && s.queue.is_empty() && !s.paused);
        assert_eq!(s.draft.text, "Next draft");
        assert_eq!(
            s.history
                .iter()
                .filter(|e| e.input && e.body == "Use dry run")
                .count(),
            1
        );
    }
    Ok(())
}

#[test]
fn steering_tracks_native_receipts_and_never_resends() -> Result<()> {
    for p in BOTH {
        for case in ["steer-read", "steer-reject", "steer-stop"] {
            let f = Fixture::new()?;
            let (dir, mut app, ctx) = app()?;
            app.setup.info = f.providers.clone();
            app.desk.session_mut().folders = vec![f.root.clone()];
            send(&mut app, &ctx, p, case)?;
            app.desk.session_mut().draft.text = "Use dry run".into();
            until(&mut app, &ctx, |a| {
                a.jobs
                    .get(&0)
                    .is_some_and(|j| j.steer_target(a.desk.session()).is_some())
            });
            app.desk.session_mut().draft.text = "/clear".into();
            assert!(app.steer_now().is_err());
            app.desk.session_mut().draft.text = "Use dry run".into();
            if case == "steer-read" {
                ctx.enable_accesskit();
                let size = [790, 570];
                render(&mut app, &ctx, size, 0.);
                let out = render(&mut app, &ctx, size, 0.1);
                let pos = label_pos(&out, "Steer now");
                click(&mut app, &ctx, size, pos);
            } else {
                app.steer_now()?;
            }
            assert!(app.desk.session().draft.text.is_empty());
            app.desk.session_mut().draft.text = "Next draft".into();
            assert!(app.steer_now().is_err());
            if case == "steer-stop" {
                until(&mut app, &ctx, |_| f.root.join("ack").exists());
                assert!(app.desk.session().steering.is_some());
                app.jobs[&0].stop();
            }
            until(&mut app, &ctx, idle);
            drop(app);
            let (_, desk) = Store::open(dir.path().join("store"))?;
            let s = desk.session();
            assert_eq!(s.draft.text, "Next draft");
            assert!(s.steering.is_none() && s.queue.is_empty());
            assert_eq!(
                s.paused,
                case != "steer-read",
                "{p:?} {case} {:?}",
                s.history
            );
            let rows: Vec<_> = s
                .history
                .iter()
                .filter(|e| e.body.contains("Use dry run"))
                .collect();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].input, case == "steer-read");
            if case != "steer-stop" {
                assert!(
                    s.history.iter().any(|e| e.body == "Done" && !e.failed),
                    "{p:?} {case} {:?}",
                    s.history
                );
            }
        }
    }
    Ok(())
}

#[test]
fn steering_restart_keeps_an_unconfirmed_correction_without_resending() -> Result<()> {
    let f = Fixture::new()?;
    let (dir, mut app, ctx) = app()?;
    app.setup.info = f.providers.clone();
    app.desk.session_mut().folders = vec![f.root.clone()];
    send(&mut app, &ctx, Provider::Codex, "steer-stop")?;
    app.desk.session_mut().draft.text = "Use dry run".into();
    until(&mut app, &ctx, |a| {
        a.jobs
            .get(&0)
            .is_some_and(|j| j.steer_target(a.desk.session()).is_some())
    });
    app.steer_now()?;
    until(&mut app, &ctx, |_| f.root.join("ack").exists());
    app.ready_to_close = true;
    drop(app);
    let (_store, desk) = Store::open(dir.path().join("store"))?;
    let s = desk.session();
    assert!(s.steering.is_none() && s.paused && s.queue.is_empty() && s.draft.text.is_empty());
    assert_eq!(
        s.history
            .iter()
            .filter(|e| e.failed && e.body.contains("Use dry run"))
            .count(),
        1
    );
    Ok(())
}
