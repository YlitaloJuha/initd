//! Saving in the background, and turns that wait for it.
use super::*;
use background::{idle, send, stand_in, until};

/// Render until the save in the background has ended and its result is taken in.
fn saved_soon(app: &mut App, ctx: &Context) {
    let end = Instant::now() + Duration::from_secs(120);
    while app.save_at.is_some() || app.store.saving() {
        assert!(Instant::now() < end, "still saving");
        let time = ctx.input(|i| i.time) + 0.1;
        render(app, ctx, [990, 650], time);
        thread::sleep(Duration::from_millis(5));
    }
}

/// How many messages the published index has, as a restart would find them.
fn rows(app: &App) -> Result<u64> {
    let index = std::fs::read(app.store.dir.join("sessions.json"))?;
    let index: serde_json::Value = serde_json::from_slice(&index)?;
    let rows = &index["history_index"][&app.desk.sessions[0].id]["rows"];
    Ok(rows.as_u64().unwrap_or_default())
}

/// Put a folder where the store wants to keep its backup, so that no save can end well.
fn block(app: &App) -> Result<PathBuf> {
    let blocked = app.store.dir.join("sessions.previous.json");
    let _ = std::fs::remove_file(&blocked);
    std::fs::create_dir(&blocked)?;
    Ok(blocked)
}

#[test]
fn the_provider_hears_nothing_until_the_message_is_on_disk() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        assert!(app.save_now());
        let (entered, resume) = app.store.hold_publication();
        send(&mut app, &ctx, p, "Draft a review")?;
        entered.recv_timeout(Duration::from_secs(120))?;
        // The window carries on, and shows a turn that can be stopped.
        for i in 1..=5 {
            render(&mut app, &ctx, [990, 650], i as f64);
            thread::sleep(Duration::from_millis(10));
        }
        let job = &app.jobs[&0];
        assert!(job.held() == Some(1) && job.sides[p as usize].heard.is_none());
        assert_eq!(app.desk.session().history.len(), 1);
        assert!(!app.ready_to_exit() && app.prompt_must_wait());
        assert_eq!(rows(&app)?, 0);

        resume.send(())?;
        until(&mut app, &ctx, |a| {
            a.jobs.get(&0).is_none_or(|job| job.held().is_none())
        });
        assert_eq!(rows(&app)?, 1);
        until(&mut app, &ctx, idle);
        let said: Vec<_> = (app.desk.session().history.iter())
            .map(|e| (e.input, e.failed))
            .collect();
        assert_eq!(said, [(true, false), (false, false)], "{p:?}");
        saved_soon(&mut app, &ctx);
        assert_eq!(rows(&app)?, 2);
    }
    Ok(())
}

#[test]
fn a_prompt_that_cannot_be_recorded_goes_back_to_the_queue_unsent() -> Result<()> {
    let (f, _dir, mut app, ctx) = stand_in()?;
    std::fs::write(f.root.join("join"), "")?;
    assert!(app.save_now());
    // A turn of its own, and one with an invited participant.
    for text in ["Check the cart", "Check the cart with @Codex"] {
        let blocked = block(&app)?;
        send(&mut app, &ctx, Provider::Claude, text)?;
        assert_eq!(app.background_jobs.len(), text.contains('@') as usize);
        let next = Pending::plain(app.desk.session().order.clone(), "Then the tests");
        app.desk.session_mut().push(next)?;
        until(&mut app, &ctx, |a| a.jobs.is_empty());
        assert!(app.notice.contains("Could not save session"));
        assert!(app.background_jobs.is_empty());
        let s = app.desk.session_mut();
        assert!(s.history.is_empty() && s.paused && !s.interrupted);
        let waiting: Vec<_> = s.queue.iter().map(|p| p.draft.text.as_str()).collect();
        assert_eq!(waiting, [text, "Then the tests"]);
        s.queue.clear();
        s.release();
        std::fs::remove_dir(blocked)?;
        assert!(app.save_now());
    }
    Ok(())
}

#[test]
fn a_follow_up_that_cannot_be_recorded_leaves_the_background_work_alone() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        send(&mut app, &ctx, p, "bg-reuse")?;
        until(&mut app, &ctx, |a| !a.background_jobs.is_empty());
        saved_soon(&mut app, &ctx);
        let before = app.desk.session().history.len();
        let blocked = block(&app)?;
        send(&mut app, &ctx, p, "Follow up now.")?;
        assert_eq!(app.jobs[&0].held(), Some(before + 1));
        until(&mut app, &ctx, |a| a.jobs.is_empty());
        let s = app.desk.session();
        assert!(s.background[p as usize] && s.paused && !s.interrupted);
        assert!(s.history.iter().all(|e| e.body != "Follow up now."));
        assert_eq!(s.queue[0].draft.text, "Follow up now.");
        assert!(app.background_jobs[&(0, p)].background());

        // The same process still takes it once there is room again.
        std::fs::remove_dir(blocked)?;
        app.desk.session_mut().release();
        until(&mut app, &ctx, idle);
        let said = &app.desk.session().history;
        assert!(said.iter().any(|e| e.body == "Same conversation."));
    }
    Ok(())
}

#[test]
fn a_turn_stopped_before_its_message_is_on_disk_still_ends() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    assert!(app.save_now());
    let (entered, resume) = app.store.hold_publication();
    send(&mut app, &ctx, Provider::Claude, "native-stop")?;
    entered.recv_timeout(Duration::from_secs(120))?;
    app.jobs[&0].stop();
    resume.send(())?;
    until(&mut app, &ctx, |a| a.jobs.is_empty());
    let s = app.desk.session();
    assert!(s.paused && !s.interrupted && s.history.last().unwrap().failed);
    Ok(())
}

#[test]
fn the_end_of_a_turn_is_saved_without_holding_up_the_window() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    send(&mut app, &ctx, Provider::Codex, "Draft a review")?;
    until(&mut app, &ctx, |a| {
        a.jobs.get(&0).is_some_and(|job| job.held().is_none())
    });
    let (entered, resume) = app.store.hold_publication();
    let end = Instant::now() + Duration::from_secs(120);
    while !app.jobs.is_empty() || !app.store.saving() {
        assert!(Instant::now() < end);
        let time = ctx.input(|i| i.time) + 0.1;
        render(&mut app, &ctx, [990, 650], time);
    }
    entered.recv_timeout(Duration::from_secs(120))?;
    // The next prompt waits in the queue for a save of its own.
    app.desk.session_mut().draft.text = "Now the tests".into();
    app.submit(&ctx, false)?;
    app.dispatch(&ctx);
    assert!(app.jobs.is_empty() && app.desk.session().queue.len() == 1);
    resume.send(())?;
    until(&mut app, &ctx, idle);
    saved_soon(&mut app, &ctx);
    assert_eq!(rows(&app)?, app.desk.session().history.len() as u64);
    assert_eq!(rows(&app)?, 4);
    Ok(())
}

#[test]
fn a_warning_about_unsaved_settings_goes_with_the_next_save_that_works() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    assert!(app.save_now());
    app.learning.unsaved_disable = true;
    let blocked = block(&app)?;
    app.save_soon(&ctx);
    saved_soon(&mut app, &ctx);
    assert!(app.learning.unsaved_disable);
    std::fs::remove_dir(blocked)?;
    app.save_soon(&ctx);
    saved_soon(&mut app, &ctx);
    assert!(!app.learning.unsaved_disable);
    Ok(())
}

#[test]
fn a_running_turn_saves_its_conversation_once_there_is_room() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    send(&mut app, &ctx, Provider::Claude, "native-stop")?;
    until(&mut app, &ctx, |a| a.jobs[&0].held().is_none());
    let blocked = block(&app)?;
    until(&mut app, &ctx, |a| {
        a.desk
            .session()
            .thread(Provider::Claude, false)
            .id
            .is_some()
    });
    while !app.notice.contains("Could not save session") {
        app.save_due(&ctx);
        until(&mut app, &ctx, |a| !a.store.saving());
    }

    // The provider says nothing more, but a restart must find the conversation.
    std::fs::remove_dir(blocked)?;
    let index = app.store.dir.join("sessions.json");
    assert!(app.save_at.is_some_and(|t| t > Instant::now()));
    app.save_at = Some(Instant::now());
    let end = Instant::now() + Duration::from_secs(120);
    while !std::fs::read_to_string(&index)?.contains("claude-thread") {
        assert!(Instant::now() < end, "never saved");
        app.dispatch(&ctx);
        app.save_due(&ctx);
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

#[test]
fn a_turn_that_never_began_is_not_named_beside_another() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    send(&mut app, &ctx, Provider::Claude, "native-stop")?;
    until(&mut app, &ctx, |a| {
        a.desk
            .session()
            .thread(Provider::Claude, false)
            .id
            .is_some()
    });
    saved_soon(&mut app, &ctx);
    app.desk.new_session(true);
    block(&app)?;
    send(&mut app, &ctx, Provider::Codex, "Draft a review")?;
    until(&mut app, &ctx, |a| !a.jobs.contains_key(&1));
    assert_eq!(app.desk.session().queue.len(), 1);
    assert_eq!(app.jobs[&0].beside, [""; 0]);
    Ok(())
}

#[test]
fn an_edit_does_not_wait_for_the_retry_of_a_failed_save() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    let far = Instant::now() + Duration::from_secs(60);
    app.save_at = Some(far);
    app.changed(&ctx);
    let first = app.save_at.unwrap();
    assert!(first < far);
    thread::sleep(Duration::from_millis(5));
    app.changed(&ctx);
    assert_eq!(app.save_at, Some(first), "typing never puts a save off");
    Ok(())
}

#[test]
fn the_window_wakes_up_when_a_save_has_ended() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    assert!(app.save_now());
    let (entered, resume) = app.store.hold_publication();
    app.save_soon(&ctx);
    // Only a window at rest needs to be woken.
    let end = Instant::now() + Duration::from_secs(120);
    let mut time = 1.;
    while render(&mut app, &ctx, [990, 650], time).viewport_output[&egui::ViewportId::ROOT]
        .repaint_delay
        .is_zero()
    {
        assert!(Instant::now() < end, "the window never rests");
        time += 0.1;
    }
    entered.recv_timeout(Duration::from_secs(120))?;
    let (woken, wake) = mpsc::channel();
    ctx.set_request_repaint_callback(move |_| {
        let _ = woken.send(());
    });
    assert!(wake.try_recv().is_err());
    resume.send(())?;
    wake.recv_timeout(Duration::from_secs(120))?;
    Ok(())
}
