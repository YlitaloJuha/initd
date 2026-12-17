//! Explicit opt-in only. This exercises the same queue, workers, CLI pipes
//! and native stop requests as the desktop, using temporary project files.
use super::*;
use crate::provider::interaction::Reply;
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

#[test]
#[ignore = "Uses a signed-in Claude subscription and real Haiku turns"]
fn signed_in_claude_agents() -> Result<()> {
    check(Provider::Claude)
}

#[test]
#[ignore = "Uses a signed-in Codex subscription and real model turns"]
fn signed_in_codex_agents() -> Result<()> {
    check(Provider::Codex)
}

fn prepare(p: Provider, folder: &Path) -> Result<(Installation, String)> {
    let exe = process::locate(p.cli()).context("Install the CLI first")?;
    let mut info = provider::inspect(p, exe.clone())?;
    ensure!(info.signed_in, "The CLI needs to be signed in");
    let (model, flags) = match p {
        Provider::Claude => {
            info.models.push(model::Model {
                id: "haiku".into(),
                name: "Haiku".into(),
                ..Default::default()
            });
            (
                "haiku",
                r#"--strict-mcp-config --restricted --tools Agent,Bash --settings '{"disableAllHooks":true,"fastMode":false}'"#,
            )
        }
        Provider::Codex => (
            "gpt-6-luna",
            "--disable apps --disable hooks --disable plugins --disable computer_use --disable in_app_browser",
        ),
    };
    // Only the probe opts out of user hooks and integrations. Shell exec
    // preserves the installed CLI's stdio, PID and process group.
    let launcher = folder.join("launch");
    let real = exe
        .to_str()
        .context("CLI path must be UTF-8")?
        .replace('\'', "'\\''");
    fs::write(
        &launcher,
        format!("#!/bin/sh\nexec '{real}' \"$@\" {flags}\n"),
    )?;
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700))?;
    info.fingerprint = process::fingerprint(&launcher);
    info.exe = launcher;
    println!("{} · {model}", info.version);
    Ok((info, model.into()))
}

fn check(p: Provider) -> Result<()> {
    ensure!(
        std::env::var("INITD_LIVE_AGENTS").as_deref() == Ok(p.cli()),
        "Explicitly enable this provider's live probe first"
    );
    let (dir, mut app, ctx) = app()?;
    let folder = model::normalise(dir.path())?;
    let root = folder.join("workspace");
    fs::create_dir(&root)?;
    let (info, model) = prepare(p, &folder)?;
    let i = p as usize;
    app.setup.info[i] = info;
    let s = app.desk.session_mut();
    s.folders = vec![root.clone()];
    let profile = &mut s.order.profiles[i];
    profile.model = model;
    if p == Provider::Codex {
        profile.mode = "on-request".into();
        profile.effort = "low".into();
    }
    for name in ["red", "blue"] {
        fs::write(
            root.join(format!("{name}.sh")),
            format!(
                "set -eu\n: > {name}.ready\nn=0\nwhile [ ! -f release ]; do sleep 0.25; n=$((n+1)); [ $n -lt 420 ] || exit 1; done\n: > {name}.finished\necho {name}-done\n"
            ),
        )?;
    }
    let code = uuid::Uuid::new_v4().simple().to_string()[..10].to_owned();
    let launch = match p {
        Provider::Claude => {
            "Use the Agent tool twice, both general-purpose agents with model haiku and run_in_background=true. Set their descriptions to RED and BLUE. Each agent must run its command once via Bash in the foreground with timeout 120000."
        }
        Provider::Codex => {
            "Use spawn_agent twice to start two independent subagents, named RED and BLUE. They inherit this working folder. Each must run its command once via exec_command with yield_time_ms 110000, waiting in the same shell until it exits."
        }
    };
    let prompt = format!(
        "This is a live cancellation test. Remember code {code}. {launch} Give RED exactly the command 'sh red.sh', BLUE exactly 'sh blue.sh'. Tell each to only execute its given command, then answer with the command output. Do not have the agents do any other work. A separate local test releases the commands later. You, the parent, must only spawn those two agents, then immediately end this turn with exactly STARTED. Do not wait, poll, close or interrupt them. Do not run any shell commands yourself. Never create a release file. If you receive completion notifications later, acknowledge them briefly without using tools."
    );
    send(&mut app, &ctx, p, &prompt)?;
    drive(&mut app, &ctx, p, "both agent commands running", |app| {
        app.background_jobs.contains_key(&(0, p))
            && root.join("red.ready").exists()
            && root.join("blue.ready").exists()
    })?;
    let session = &app.desk.sessions[0];
    ensure!(
        session
            .history
            .iter()
            .any(|e| e.author == p.name() && e.body.contains("STARTED")),
        "Parent did not confirm the launch"
    );
    let thread = session.threads[i]
        .id
        .clone()
        .context("Missing native session")?;
    let side = &app.background_jobs[&(0, p)].sides[i];
    let named = |name: &str| {
        side.targets
            .values()
            .find(|t| side.agents[&t.id].0.to_ascii_lowercase().contains(name))
            .cloned()
            .with_context(|| format!("Missing {name} agent"))
    };
    let red = named("red")?;
    let blue = named("blue")?;
    ensure!(red != blue, "Ambiguous agent names");

    follow_up(&mut app, &ctx, p, &thread, &code)?;
    let job = &app.background_jobs[&(0, p)];
    let targets = &job.sides[i].targets;
    ensure!(
        targets.get(&red.id) == Some(&red) && targets.get(&blue.id) == Some(&blue),
        "The follow-up replaced a running agent"
    );
    job.stop_agent(&red)?;
    drive(&mut app, &ctx, p, "RED stopped", |app| {
        app.background_jobs.get(&(0, p)).is_some_and(|job| {
            job.sides[i]
                .agents
                .get(&red.id)
                .is_some_and(|(_, state)| state == "stopped")
        })
    })?;
    let targets = &app.background_jobs[&(0, p)].sides[i].targets;
    ensure!(
        targets.len() == 1 && targets.get(&blue.id) == Some(&blue),
        "Expected only BLUE to be running"
    );
    app.activate(&ctx, 0);
    follow_up(&mut app, &ctx, p, &thread, &code)?;
    ensure!(
        app.background_jobs[&(0, p)].sides[i].targets.get(&blue.id) == Some(&blue),
        "The second follow-up replaced BLUE"
    );

    // Open the same gate for both. A shell that survived its agent's
    // interrupt would still be able to write its completion marker.
    fs::write(root.join("release"), "")?;
    drive(&mut app, &ctx, p, "session idle", idle)?;
    ensure!(
        !root.join("red.finished").exists(),
        "RED kept running after Stop"
    );
    ensure!(root.join("blue.finished").exists(), "BLUE did not finish");
    let s = &app.desk.sessions[0];
    for (target, status) in [(red, "stopped"), (blue, "completed")] {
        ensure!(
            s.subsessions
                .iter()
                .any(|a| a.id == target.id && a.status == status),
            "Missing final agent state {status}"
        );
    }
    ensure!(
        s.history
            .iter()
            .any(|e| e.author.to_ascii_lowercase().contains("blue") && e.body.contains("blue-done")),
        "Missing BLUE result"
    );
    ensure!(
        !s.paused
            && !s.interrupted
            && !s.background[i]
            && s.queue.is_empty()
            && app.desk.session().history.is_empty(),
        "Session did not settle cleanly"
    );
    println!("RED left no completion marker. BLUE finished and returned its result.");
    Ok(())
}

fn follow_up(app: &mut App, ctx: &Context, p: Provider, thread: &str, code: &str) -> Result<()> {
    let before = app.desk.sessions[0].history.len();
    send(
        app,
        ctx,
        p,
        "Reply only with the code I asked you to remember. No tools. Leave running agents alone.",
    )?;
    if app.desk.sessions.len() == 1 {
        app.new_chat(ctx, true);
    } else {
        app.activate(ctx, 1);
    }
    drive(app, ctx, p, "follow-up answered", |app| {
        app.background_jobs.contains_key(&(0, p))
            && app.desk.sessions[0].history[before..]
                .iter()
                .any(|e| e.author == p.name() && e.body.contains(code))
    })?;
    ensure!(
        app.desk.sessions[0].threads[p as usize].id.as_deref() == Some(thread),
        "Conversation changed"
    );
    Ok(())
}

fn drive(
    app: &mut App,
    ctx: &Context,
    p: Provider,
    stage: &str,
    ready: impl Fn(&App) -> bool,
) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        app.dispatch(ctx);
        let s = &app.desk.sessions[0];
        ensure!(
            !s.paused && !s.history.iter().any(|e| e.failed),
            "Provider failed while waiting for {stage}"
        );
        if ready(app) {
            println!("{} · {stage}", p.name());
            return Ok(());
        }
        let job = app
            .jobs
            .get_mut(&0)
            .or_else(|| app.background_jobs.get_mut(&(0, p)))
            .with_context(|| format!("Provider closed before {stage}"))?;
        ensure!(Instant::now() < end, "Timed out waiting for {stage}");
        while let Some(q) = job.sides[p as usize].requests.pop_front() {
            let input = q
                .detail
                .split_once("Bash\n")
                .and_then(|(_, args)| serde_json::from_str::<serde_json::Value>(args).ok());
            let allow = p == Provider::Claude
                && input.as_ref().is_some_and(|v| {
                    matches!(v["command"].as_str(), Some("sh red.sh" | "sh blue.sh"))
                        && v["run_in_background"] != true
                });
            q.respond(if allow {
                Reply::Approve
            } else {
                Reply::Decline
            });
            ensure!(allow, "Declined unexpected permission request");
        }
        thread::sleep(Duration::from_millis(25));
    }
}
