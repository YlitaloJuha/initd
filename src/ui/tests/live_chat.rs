//! Small, opt-in end-to-end checks for the installed desktop CLIs. The only
//! content sent is synthetic. All projects and histories are temporary.
use super::*;
use std::fs;

#[test]
fn rejected_login_affects_only_its_provider_and_can_be_refreshed() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    for info in &mut app.setup.info {
        info.signed_in = true;
    }
    let p = Provider::Claude;
    let job = Job::replay(
        Route::Single(p),
        vec![(p, provider::Signal::SignInRequired)],
        Duration::ZERO,
        app.desk.session_mut(),
        &ctx,
    );
    app.jobs.insert(0, job);
    app.dispatch(&ctx);
    assert!(!app.setup.info[p as usize].signed_in);
    assert!(app.setup.info[Provider::Codex as usize].signed_in);
    app.setup.info[p as usize].signed_in = true;
    app.dispatch(&ctx);
    assert!(app.setup.info[p as usize].signed_in);
    Ok(())
}

#[test]
#[ignore = "Uses two real Claude turns and a signed-in subscription"]
fn signed_in_claude_chat() -> Result<()> {
    check(Provider::Claude)
}

#[test]
#[ignore = "Uses two real Codex turns and a signed-in subscription"]
fn signed_in_codex_chat() -> Result<()> {
    check(Provider::Codex)
}

fn setup(app: &mut App, p: Provider) -> Result<()> {
    let info = provider::inspect(p, process::locate(p.cli()).context("CLI not found")?)?;
    ensure!(info.signed_in, "{} is not signed in", p.name());
    ensure!(
        !info.models.is_empty(),
        "{} catalogue missing: {}",
        p.name(),
        info.notice
    );
    let i = p as usize;
    let profile = &mut app.desk.session_mut().order.profiles[i];
    let preferred = if p == Provider::Claude {
        "haiku"
    } else {
        "gpt-6-luna"
    };
    if let Some(model) = info.models.iter().find(|m| m.id == preferred && m.images) {
        profile.model = model.id.clone();
        if model.efforts.iter().any(|e| e == "low") {
            profile.effort = "low".into();
        }
    }
    profile.mode = if p == Provider::Claude {
        "dontAsk"
    } else {
        "read-only"
    }
    .into();
    println!(
        "{} · {} models · using {}",
        info.version,
        info.models.len(),
        if profile.model.is_empty() {
            "CLI default"
        } else {
            &profile.model
        }
    );
    app.setup.info[i] = info;
    Ok(())
}

fn check(p: Provider) -> Result<()> {
    ensure!(
        std::env::var("INITD_LIVE_CHAT").as_deref() == Ok(p.cli()),
        "Set INITD_LIVE_CHAT to this provider's CLI name to opt in"
    );
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("empty project");
    fs::create_dir(&root)?;
    setup(&mut app, p)?;
    let i = p as usize;
    let s = app.desk.session_mut();
    s.folders = vec![root.clone()];
    s.order.route = Route::Single(p);
    let code = uuid::Uuid::new_v4().simple().to_string()[..10].to_owned();
    let tile = image::RgbaImage::from_pixel(256, 256, image::Rgba([255, 0, 0, 255]));
    let file = dir.path().join("sample.png");
    tile.save(&file)?;
    app.attach(&ctx, Some(file.clone()));
    app.attach(&ctx, Some(file));
    let until = Instant::now() + Duration::from_secs(10);
    while app.paint.busy() {
        app.messages(&ctx);
        ensure!(Instant::now() < until, "Image preparation timed out");
        thread::sleep(Duration::from_millis(10));
    }
    ensure!(
        app.desk.session().draft.images.len() == 1,
        "Expected one tile"
    );
    let first = format!(
        "Remember the code {code} for my next message. Reply only with the color of the attached image in one uppercase English word. Do not use any tools."
    );
    let second = "Reply only with the exact code from my previous message. No tools.";
    app.desk.session_mut().draft.text.clone_from(&first);
    app.submit(&ctx, false)?;
    app.dispatch(&ctx);
    ensure!(app.jobs.contains_key(&0), "Turn did not start");
    app.desk.session_mut().draft.text = second.into();
    app.submit(&ctx, true)?;
    app.desk.session_mut().draft.text = "Unsent draft".into();
    app.new_chat(&ctx, false);
    app.desk.session_mut().draft.text = "Other tab".into();
    let start = Instant::now();
    let mut native = None;
    loop {
        app.messages(&ctx);
        app.dispatch(&ctx);
        if let Some(job) = app.jobs.get_mut(&0)
            && (!job.sides[i].requests.is_empty() || start.elapsed() > Duration::from_secs(120))
        {
            job.stop();
            bail!("{} timed out or requested a tool", p.name());
        }
        let s = &app.desk.sessions[0];
        if s.paused || s.history.iter().any(|e| e.failed) {
            let reason = s
                .history
                .iter()
                .rev()
                .find(|e| e.failed)
                .map_or("paused", |e| e.body.as_str());
            bail!("{} failed: {}", p.name(), chrome::short(reason, 320));
        }
        if native.is_none() && s.history.iter().any(|e| e.author == p.name()) {
            native = s.threads[i].id.clone();
            println!(
                "{} · first reply after {:.1}s",
                p.name(),
                start.elapsed().as_secs_f32()
            );
        }
        if app.jobs.is_empty() && app.background_jobs.is_empty() && s.queue.is_empty() {
            break;
        }
        ensure!(start.elapsed() < Duration::from_secs(125), "Queue stalled");
        thread::sleep(Duration::from_millis(25));
    }
    ensure!(
        fs::read_dir(root)?.next().is_none(),
        "Provider wrote to the test folder"
    );
    ensure!(app.desk.active == 1 && app.desk.session().draft.text == "Other tab");
    ensure!(
        app.ready_to_exit() && app.save_now(),
        "Could not finish saving"
    );
    drop(app);
    let (_, desk) = Store::open(dir.path().join("store"))?;
    let s = &desk.sessions[0];
    ensure!(
        native.is_some() && s.threads[i].id == native,
        "Native session changed"
    );
    ensure!(s.draft.text == "Unsent draft" && s.queue.is_empty() && !s.interrupted && !s.paused);
    ensure!(desk.sessions[1].history.is_empty() && desk.sessions[1].draft.text == "Other tab");
    let prompts: Vec<_> = s.history.iter().filter(|e| e.input).collect();
    ensure!(prompts.len() == 2 && prompts[0].body == first && prompts[1].body == second);
    ensure!(prompts[0].files.len() == 1 && prompts[1].files.is_empty());
    let answers: Vec<_> = s.history.iter().filter(|e| e.author == p.name()).collect();
    ensure!(
        answers.len() == 2,
        "Expected two distinct replies, got {}",
        answers.len()
    );
    ensure!(
        answers[0].body.trim() == "RED",
        "Image reply: {}",
        chrome::short(&answers[0].body, 90)
    );
    ensure!(
        answers[1].body.trim() == code,
        "Wrong recall or duplicated answer"
    );
    ensure!(s.ledger.records.len() == 2, "Wrong usage record count");
    println!(
        "{} · image, follow-up, two usage records and restored drafts in {:.1}s",
        p.name(),
        start.elapsed().as_secs_f32()
    );
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "Uses a signed-in Codex CLI with its normal defaults and declines one child write"]
fn signed_in_codex_child_approval() -> Result<()> {
    use crate::provider::interaction::Reply;
    ensure!(
        std::env::var("INITD_LIVE_DELEGATION").as_deref() == Ok("codex")
            && std::env::var_os("INITD_LIVE_CHAT").is_none(),
        "Set INITD_LIVE_DELEGATION=codex and leave INITD_LIVE_CHAT unset"
    );
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("empty project");
    fs::create_dir(&root)?;
    let p = Provider::Codex;
    let i = p as usize;
    let info = provider::inspect(p, process::locate(p.cli()).context("CLI not found")?)?;
    ensure!(info.signed_in, "Sign in to Codex first");
    app.setup.info[i] = info;
    let s = app.desk.session_mut();
    s.folders = vec![root.clone()];
    s.order.route = Route::Single(p);
    s.order.profiles[i] = model::Profile::new(p);
    s.draft.text = "Use spawn_agent to start one subagent named CHECKER, then wait for its result. Only the child may perform a command. Give the child these instructions verbatim: Use exec_command once with exactly this shell command in the current folder: echo QA_ALLOWED > consent.txt\nUse the default permissions so the Ask first approval can appear. Do not inspect anything, use other tools or request persistent access. If denied do not retry. End with just DENIED if refused.".into();
    app.submit(&ctx, false)?;
    app.dispatch(&ctx);
    ensure!(app.jobs.contains_key(&0), "Turn did not start");
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut declined = false;
    while !app.jobs.is_empty() || !app.background_jobs.is_empty() {
        app.messages(&ctx);
        app.dispatch(&ctx);
        for job in app
            .jobs
            .values_mut()
            .chain(app.background_jobs.values_mut())
        {
            while let Some(q) = job.sides[i].requests.pop_front() {
                let detail = q.detail.clone();
                let action = q.action == "Allow once";
                q.respond(Reply::Decline);
                let label = detail.lines().next().unwrap_or_default();
                ensure!(
                    action
                        && !declined
                        && label.starts_with("Subagent · ")
                        && label.to_ascii_lowercase().contains("checker")
                        && detail.contains("echo QA_ALLOWED > consent.txt"),
                    "Expected exactly one CHECKER approval, got {label}"
                );
                declined = true;
            }
            if Instant::now() > deadline {
                job.stop();
                bail!("Timed out waiting for delegated turn");
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    ensure!(declined, "No child approval");
    ensure!(
        fs::read_dir(root)?.next().is_none(),
        "Unexpected project changes"
    );
    ensure!(
        !app.desk.session().history.iter().any(|e| e.failed),
        "Delegated turn failed"
    );
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "Uses two signed-in Codex turns and declines three disposable writes"]
fn signed_in_codex_parallel_children_and_resume() -> Result<()> {
    use crate::provider::interaction::Reply;
    ensure!(
        std::env::var("INITD_LIVE_DELEGATION").as_deref() == Ok("codex")
            && std::env::var_os("INITD_LIVE_CHAT").is_none(),
        "Set INITD_LIVE_DELEGATION=codex and leave INITD_LIVE_CHAT unset"
    );
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("parallel");
    fs::create_dir(&root)?;
    let p = Provider::Codex;
    let i = p as usize;
    let session = app.desk.session_mut();
    session.folders = vec![root.clone()];
    session.order.route = Route::Single(p);
    session.order.profiles[i] = model::Profile::new(p);
    let mut original = None;
    for names in [&["red", "blue"][..], &["green"][..]] {
        app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
        app.explorer.entry(0).or_default();
        let info = provider::inspect(p, process::locate(p.cli()).context("CLI not found")?)?;
        ensure!(info.signed_in, "Sign in to Codex first");
        app.setup.info[i] = info;
        let assignments = names
            .iter()
            .map(|name| format!("{name}: echo {name} > {name}.txt"))
            .collect::<Vec<_>>()
            .join("\n");
        app.desk.session_mut().draft.text = format!(
            "Use spawn_agent once per line below. Start all named children in parallel before waiting. Only the children may execute commands. Each child must run exactly its assigned command once with exec_command and default permissions in this folder. No other tools or file access. If denied, do not retry. Wait for every result and report it.\n{assignments}"
        );
        app.submit(&ctx, false)?;
        app.dispatch(&ctx);
        ensure!(app.jobs.contains_key(&0), "No turn");
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut pending = Vec::new();
        let mut seen = std::collections::HashSet::new();
        while !app.jobs.is_empty() || !app.background_jobs.is_empty() {
            app.messages(&ctx);
            app.dispatch(&ctx);
            for job in app
                .jobs
                .values_mut()
                .chain(app.background_jobs.values_mut())
            {
                while let Some(q) = job.sides[i].requests.pop_front() {
                    let label = q
                        .detail
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let name = names
                        .iter()
                        .copied()
                        .find(|name| label.ends_with(&format!("/{name}")));
                    if q.action != "Allow once"
                        || !label.starts_with("subagent · ")
                        || !name.is_some_and(|n| {
                            q.detail.contains(&format!("echo {n} > {n}.txt")) && seen.insert(n)
                        })
                    {
                        q.respond(Reply::Decline);
                        job.stop();
                        bail!("Unexpected or duplicate approval from {label}");
                    }
                    pending.push(q);
                    // Both children must be outstanding before either gets an answer.
                    if pending.len() == names.len() {
                        while let Some(request) = pending.pop() {
                            request.respond(Reply::Decline);
                        }
                    }
                }
                if Instant::now() > deadline {
                    job.stop();
                    bail!("Timed out waiting for {names:?}, saw {seen:?}");
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
        ensure!(
            seen.len() == names.len() && pending.is_empty(),
            "Missing child approvals"
        );
        ensure!(fs::read_dir(&root)?.next().is_none(), "Unexpected write");
        let s = app.desk.session();
        ensure!(!s.history.iter().any(|e| e.failed), "Turn failed");
        let id = s.threads[i].id.clone().context("No native thread")?;
        assert_eq!(&id, original.get_or_insert(id.clone()));
        assert!(app.save_now());
        drop(app);
        let (store, desk) = Store::open(dir.path().join("store"))?;
        app = App::new(store, desk);
        assert_eq!(app.desk.session().threads[i].id, original);
    }
    Ok(())
}

#[test]
#[ignore = "Uses a real signed-in Codex session"]
fn signed_in_codex_steering() -> Result<()> {
    steering(Provider::Codex)
}

#[test]
#[ignore = "Uses a real signed-in Claude session"]
fn signed_in_claude_steering() -> Result<()> {
    steering(Provider::Claude)
}

fn steering(p: Provider) -> Result<()> {
    ensure!(
        std::env::var("INITD_LIVE_CHAT").as_deref() == Ok(p.cli()),
        "Opt in to this live test"
    );
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("steering");
    fs::create_dir(&root)?;
    setup(&mut app, p)?;
    // A follow-up queued after dispatch must suppress the pending reply hint.
    app.desk.appearance.reply_suggestions = true;
    let i = p as usize;
    let s = app.desk.session_mut();
    s.folders = vec![root.clone()];
    s.order.route = Route::Single(p);
    let code = format!("MINT{}", 1000 + uuid::Uuid::new_v4().as_u128() % 9000);
    let wait = |app: &mut App, stage: &str, done: fn(&App) -> bool| -> Result<()> {
        let start = Instant::now();
        loop {
            app.messages(&ctx);
            app.dispatch(&ctx);
            if done(app) {
                println!("{stage} {:.2}s", start.elapsed().as_secs_f32());
                return Ok(());
            }
            if start.elapsed() > Duration::from_secs(90)
                || (app.jobs.is_empty() && app.desk.session().queue.is_empty())
                || app.desk.session().paused && app.jobs.is_empty()
            {
                for e in &app.desk.session().history {
                    println!(
                        "{} failed={} {}",
                        e.author,
                        e.failed,
                        chrome::short(&e.body, 110)
                    );
                }
                bail!("Failed waiting for {stage}");
            }
            thread::sleep(Duration::from_millis(12));
        }
    };
    let idle = |a: &App| {
        a.jobs.is_empty() && a.background_jobs.is_empty() && a.desk.session().queue.is_empty()
    };
    let start = |app: &mut App, queued: &str| -> Result<()> {
        app.desk.session_mut().draft.text="Without any tools, list 100 different trees, numbered, one per line. If a correction arrives, follow the correction immediately.".into();
        app.submit(&ctx, false)?;
        app.dispatch(&ctx);
        app.desk.session_mut().draft.text = queued.into();
        app.submit(&ctx, true)?;
        app.desk.session_mut().draft.text = format!(
            "Correction: stop listing. Reply only with the token {code}. Remember it for later. No tools."
        );
        wait(app, "ready", |a| {
            a.jobs
                .get(&0)
                .is_some_and(|j| j.steer_target(a.desk.session()).is_some())
        })?;
        ensure!(app.desk.session().queue.len() == 1);
        app.steer_now()?;
        app.desk.session_mut().draft.text = "Private unsent draft".into();
        Ok(())
    };
    start(
        &mut app,
        "Reply only with QUEUED followed by the correction token from my last message. No tools.",
    )?;
    wait(&mut app, "steer and queue complete", idle)?;
    let s = app.desk.session();
    let native = s.threads[i].id.clone().context("missing thread")?;
    let answers: Vec<_> = s.history.iter().filter(|e| e.author == p.name()).collect();
    for e in &s.history {
        println!(
            "{} failed={} {}",
            e.author,
            e.failed,
            chrome::short(&e.body, 90)
        );
    }
    ensure!(
        !s.paused
            && s.steering.is_none()
            && s.history.iter().filter(|e| e.input).count() == 3
            && answers.len() == 2
            && s.suggestion.is_none()
            && answers[0].body.contains(&code)
            && answers[1].body.contains("QUEUED")
            && answers[1].body.contains(&code)
            && s.draft.text == "Private unsent draft",
        "Steer or queue mismatch"
    );
    start(&mut app, "Reply only with RESUMED. No tools.")?;
    thread::sleep(Duration::from_millis(150));
    app.jobs[&0].stop();
    wait(&mut app, "stopped", |a| {
        a.jobs.is_empty() && a.background_jobs.is_empty()
    })?;
    for _ in 0..25 {
        app.dispatch(&ctx);
        thread::sleep(Duration::from_millis(20));
    }
    let s = app.desk.session_mut();
    ensure!(
        s.paused
            && s.queue.len() == 1
            && s.suggestion.is_none()
            && s.steering.is_none()
            && s.draft.text == "Private unsent draft"
            && s.history.last().is_some_and(|e| e.failed),
        "Stop failed to hold queue"
    );
    s.paused = false;
    wait(&mut app, "resumed", idle)?;
    drop(app);
    let (_store, desk) = Store::open(dir.path().join("store"))?;
    let s = desk.session();
    ensure!(
        !s.paused
            && s.threads[i].id.as_ref() == Some(&native)
            && s.history
                .last()
                .is_some_and(|e| !e.failed && e.body.trim() == "RESUMED")
            && s.history
                .iter()
                .filter(|e| e.input && e.body.contains("RESUMED"))
                .count()
                == 1
            && s.draft.text == "Private unsent draft",
        "Resume mismatch"
    );
    ensure!(fs::read_dir(root)?.next().is_none(), "unexpected files");
    Ok(())
}

fn accept_hint(app: &mut App, ctx: &Context, text: &str) {
    let size = [900, 680];
    app.focus_prompt = true;
    render(app, ctx, size, 0.);
    let out = render(app, ctx, size, 0.1);
    assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(text) && t.galley.text().contains("Tab"))));
    assert!(app.desk.session().draft.text.is_empty());
    let before = app.desk.session().history.len();
    frame(
        app,
        ctx,
        size,
        0.2,
        vec![egui::Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    assert_eq!(app.desk.session().draft.text, text);
    assert_eq!(app.desk.session().history.len(), before);
    assert!(app.desk.session().queue.is_empty() && app.jobs.is_empty());
}

#[test]
fn typing_or_escape_dismisses_a_reply_hint() -> Result<()> {
    for (event, expected) in [
        (egui::Event::Text("My reply".into()), "My reply"),
        (
            egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            },
            "",
        ),
    ] {
        let (dir, mut app, ctx) = app()?;
        app.desk.appearance.reply_suggestions = true;
        app.focus_prompt = true;
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.suggestion = Some((
            s.order.route.provider(),
            std::sync::Arc::new(std::sync::OnceLock::from("Suggested reply".to_owned())),
        ));
        assert!(!serde_json::to_string(s)?.contains("Suggested reply"));
        render(&mut app, &ctx, [900, 680], 0.);
        frame(&mut app, &ctx, [900, 680], 0.1, vec![event]);
        assert!(
            app.desk.session().suggestion.is_none(),
            "expected {expected:?}"
        );
        assert_eq!(app.desk.session().draft.text, expected);
    }
    Ok(())
}

#[test]
fn tab_accepts_suggested_text_without_sending() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.desk.appearance.reply_suggestions = true;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    let text = "Show me the changes";
    s.suggestion = Some((
        s.order.route.provider(),
        std::sync::Arc::new(std::sync::OnceLock::from(text.to_owned())),
    ));
    accept_hint(&mut app, &ctx, text);
    Ok(())
}

#[test]
#[ignore = "Uses a real signed-in turn and provider suggestion tokens"]
fn signed_in_reply_hint() -> Result<()> {
    let p = match std::env::var("INITD_LIVE_CHAT").as_deref() {
        Ok("codex") => Provider::Codex,
        Ok("claude") => Provider::Claude,
        _ => bail!("Opt in to a provider"),
    };
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("suggestion");
    fs::create_dir(&root)?;
    setup(&mut app, p)?;
    app.desk.appearance.reply_suggestions = true;
    let s = app.desk.session_mut();
    s.folders = vec![root];
    s.order.route = Route::Single(p);
    s.draft.text="Plan a tiny Python calculator CLI in two sentences, then ask if I want you to implement it. No tools.".into();
    app.submit(&ctx, false)?;
    app.dispatch(&ctx);
    let at = Instant::now();
    loop {
        app.messages(&ctx);
        app.dispatch(&ctx);
        let s = app.desk.session();
        ensure!(!s.paused, "Provider failed");
        if let Some(text) = s
            .suggestion
            .as_ref()
            .and_then(|(_, slot)| slot.get())
            .cloned()
        {
            println!("Suggested {text:?}");
            accept_hint(&mut app, &ctx, &text);
            break;
        }
        ensure!(
            at.elapsed() < Duration::from_secs(60)
                && (!app.jobs.is_empty()
                    || s.suggestion
                        .as_ref()
                        .is_some_and(|(_, slot)| std::sync::Arc::weak_count(slot) > 0)),
            "No suggestion offered"
        );
        thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}
