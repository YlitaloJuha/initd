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

#[test]
#[ignore = "Uses one signed-in turn per provider to check Duet on disposable files"]
fn signed_in_duet_chat() -> Result<()> {
    ensure!(
        std::env::var("INITD_LIVE_CHAT").as_deref() == Ok("duet"),
        "Set INITD_LIVE_CHAT=duet to opt in"
    );
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("empty project");
    fs::create_dir(&root)?;
    for p in BOTH {
        setup(&mut app, p)?;
    }
    let s = app.desk.session_mut();
    s.folders = vec![root.clone()];
    s.order.route = Route::Duet;
    s.draft.text = "This is an isolated app test. Use your built-in Write or apply_patch tool to create marker.txt in the current folder containing only the text initd-check on one line. Do not use any shell, network, or other tools, and do not touch any other file. Then reply only DONE.".into();
    app.submit(&ctx, false)?;
    let start = Instant::now();
    loop {
        app.dispatch(&ctx);
        ensure!(
            start.elapsed() < Duration::from_secs(120),
            "Timed out waiting for Duet"
        );
        let job = app.jobs.get_mut(&0).context("Duet stopped before review")?;
        ensure!(
            job.sides.iter().all(|side| side.requests.is_empty()),
            "Unexpected request"
        );
        if let Some(review) = &job.review {
            ensure!(
                fs::read_dir(&root)?.next().is_none(),
                "Project changed before review"
            );
            for p in BOTH {
                let i = p as usize;
                ensure!(
                    review.errors[i].is_none(),
                    "{}: {:?}",
                    p.name(),
                    review.errors[i]
                );
                ensure!(
                    review.changes[i].len() == 1,
                    "{} changed {} files: {}",
                    p.name(),
                    review.changes[i].len(),
                    chrome::short(&job.sides[i].answer, 160)
                );
                let marker = review.copies.sides[i][0].join("marker.txt");
                ensure!(fs::read_to_string(marker)?.trim() == "initd-check");
                println!("{} · isolated file created", p.name());
            }
            ensure!(review.files.len() == 1 && review.files[0].sides == [Some(0), Some(0)]);
            job.accept(Provider::Codex, ctx.clone())?;
            break;
        }
        thread::sleep(Duration::from_millis(30));
    }
    while !app.jobs.is_empty() {
        app.dispatch(&ctx);
        ensure!(
            start.elapsed() < Duration::from_secs(130),
            "Applying changes stalled"
        );
        thread::sleep(Duration::from_millis(20));
    }
    ensure!(fs::read_to_string(root.join("marker.txt"))?.trim() == "initd-check");
    let s = app.desk.session();
    ensure!(!s.paused && !s.interrupted && s.ledger.records.len() == 2);
    ensure!(s.threads.iter().all(|t| t.id.is_none()));
    println!(
        "Duet · review and apply in {:.1}s",
        start.elapsed().as_secs_f32()
    );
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
