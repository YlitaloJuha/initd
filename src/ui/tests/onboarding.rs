//! Exercise the real UI, worker, subprocesses and provider protocols. Only
//! the downloaded program and the browser's account approval are simulated.
use super::*;
use crate::provider::setup::tests::{calls, fixture};
use std::fs;

const SIZE: [u32; 2] = [790, 570];

fn screen(app: &mut App, ctx: &Context) -> egui::FullOutput {
    let now = ctx.input(|i| i.time);
    render(app, ctx, SIZE, now + 0.1);
    render(app, ctx, SIZE, now + 0.2)
}

fn shows(output: &egui::FullOutput, text: &str) -> bool {
    output
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(text)))
}

fn wait_for(app: &mut App, ctx: &Context, text: &str) {
    let start = Instant::now();
    let deadline = start + Duration::from_secs(12);
    let mut polls = 0;
    loop {
        polls += 1;
        let out = screen(app, ctx);
        if shows(&out, text) && !shows(&out, "Checking") {
            break;
        }
        if Instant::now() >= deadline {
            eprintln!(
                "Waiting for {text:?} after {:?}, {polls} polls, checking {:?}, running {:?}, target visible {}, Checking visible {}",
                start.elapsed(),
                app.setup.checking,
                app.setup.connections.each_ref().map(|c| c.running()),
                shows(&out, text),
                shows(&out, "Checking")
            );
            label_pos(&out, text); // include visible controls in the failure
            panic!("Timed out waiting for {text}");
        }
        thread::sleep(Duration::from_millis(12));
    }
}

fn press(app: &mut App, ctx: &Context, text: &str) {
    let pos = label_pos(&screen(app, ctx), text);
    click(app, ctx, SIZE, pos);
}

fn check_saved(app: &mut App, p: Provider) -> Result<()> {
    assert!(app.save_now());
    let json = fs::read_to_string(app.store.dir.join("sessions.json"))?;
    assert!(json.contains(&format!("fixture-{}", p.cli())));
    for private in ["fixture-private", "fixture-otp-123", "/oauth/authorize"] {
        assert!(!json.contains(private));
    }
    Ok(())
}

#[test]
fn first_run_installs_signs_in_and_prepares_the_selected_chat() -> Result<()> {
    for p in BOTH {
        let (dir, mut app, ctx) = app()?;
        let bin = fixture()?;
        let root = bin.path();
        let i = p as usize;
        app.setup.environment.fixture = Some(root.to_owned());
        app.setup.next_poll = Instant::now();
        app.desk.session_mut().order.route = Route::Single(BOTH[1 - i]);
        app.desk.session_mut().draft.text = "My first question".into();
        wait_for(&mut app, &ctx, "Set up");
        let (name, host) = match p {
            Provider::Claude => ("Claude Code", "claude.ai"),
            Provider::Codex => ("Codex", "auth.openai.com"),
        };
        press(&mut app, &ctx, name);
        assert!(app.dialog == Dialog::Connect(p));
        assert!(!root.join("calls").exists(), "no install before consent");
        press(&mut app, &ctx, "Install & sign in");
        wait_for(&mut app, &ctx, "Open sign-in page");
        assert!(!app.ready_to_exit());
        assert!(app.setup.checking[i] && !app.setup.info[i].signed_in);
        assert!(app.setup.info[i].exe.is_file());
        app.inspect(p, true, &ctx); // must not race an in-flight sign-in
        let out = screen(&mut app, &ctx);
        assert!(!shows(&out, "fixture-private"));
        assert_eq!(shows(&out, "Paste code"), p == Provider::Claude);
        let pos = label_pos(&out, "Open sign-in page");
        let t = ctx.input(|i| i.time);
        let pointer = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            &mut app,
            &ctx,
            SIZE,
            t + 0.05,
            vec![egui::Event::PointerMoved(pos), pointer(true)],
        );
        let release = frame(&mut app, &ctx, SIZE, t + 0.1, vec![pointer(false)]);
        let expected = format!("https://{host}/oauth/authorize?state=fixture-private");
        assert!(release.platform_output.commands.iter().any(
            |command| matches!(command, egui::OutputCommand::OpenUrl(url) if url.url == expected)
        ));
        fs::write(root.join("approve"), "")?;
        wait_for(&mut app, &ctx, "Ready · 1 model available");
        assert_eq!(
            calls(root, p)?,
            "download install version status login status models"
        );
        let info = &app.setup.info[i];
        assert!(info.signed_in && info.fingerprint.is_some());
        assert_eq!(info.version, "1.2.3");
        assert_eq!(info.models[0].id, format!("fixture-{}", p.cli()));
        assert!(app.ready_to_exit() && !app.setup.checking[i]);
        assert_eq!(app.desk.session().order.route, Route::Single(BOTH[1 - i]));
        press(&mut app, &ctx, &format!("Use {}", p.name()));
        assert!(app.dialog == Dialog::None);
        let session = app.desk.session();
        assert_eq!(session.order.route, Route::Single(p));
        assert_eq!(session.draft.text, "My first question");
        assert!(session.queue.is_empty() && session.history.is_empty() && app.jobs.is_empty());
        check_saved(&mut app, p)?;
        app.desk.session_mut().folders = vec![dir.path().to_owned()];
        app.submit(&ctx, true)?;
        let pending = &app.desk.session().queue[0];
        assert_eq!(pending.order.route, Route::Single(p));
        assert_eq!(pending.draft.text, "My first question");
    }
    Ok(())
}

#[test]
fn settings_recovers_from_install_failure_and_cancel_then_accepts_a_private_claude_code()
-> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let bin = fixture()?;
    let root = bin.path();
    app.setup.environment.fixture = Some(root.to_owned());
    app.setup.versions = BOTH.map(|_| VersionCheck::Checked(Instant::now()));
    fs::write(root.join("fail-install"), "")?;
    app.dialog = Dialog::Setup;
    press(&mut app, &ctx, "Set up Claude Code…");
    press(&mut app, &ctx, "Install & sign in");
    wait_for(&mut app, &ctx, "Retry setup");
    let out = screen(&mut app, &ctx);
    assert!(shows(&out, "installer failed") && !shows(&out, "fixture-private"));
    assert!(app.setup.info[0].exe.as_os_str().is_empty());
    fs::remove_file(root.join("fail-install"))?;
    press(&mut app, &ctx, "Retry setup");
    wait_for(&mut app, &ctx, "Open sign-in page");
    press(&mut app, &ctx, "Hide");
    assert!(app.dialog == Dialog::None && !app.ready_to_exit());
    app.dialog = Dialog::Setup;
    press(&mut app, &ctx, "View setup");
    press(&mut app, &ctx, "Cancel setup");
    wait_for(&mut app, &ctx, "Setup cancelled");
    assert!(app.ready_to_exit() && !app.setup.info[0].signed_in);
    assert!(!root.join("signed-in").exists());
    fs::write(root.join("needs-code"), "")?;
    press(&mut app, &ctx, "Retry setup");
    wait_for(&mut app, &ctx, "Open sign-in page");
    press(&mut app, &ctx, "Paste code");
    let time = ctx.input(|i| i.time);
    let out = frame(
        &mut app,
        &ctx,
        SIZE,
        time + 0.1,
        vec![egui::Event::Paste("fixture-otp-123".into())],
    );
    assert!(!shows(&out, "fixture-otp-123"));
    press(&mut app, &ctx, "Submit code");
    wait_for(&mut app, &ctx, "Use Claude");
    assert!(app.setup.info[0].signed_in);
    assert!(app.desk.session().draft.text.is_empty());
    assert_eq!(
        calls(root, Provider::Claude)?,
        "download install download install version status login version status login status models"
    );
    check_saved(&mut app, Provider::Claude)
}

#[test]
fn existing_signed_out_clis_need_only_sign_in_and_model_retries_do_not_repeat_it() -> Result<()> {
    use std::env::consts::EXE_SUFFIX;
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        let bin = fixture()?;
        let root = bin.path();
        fs::copy(
            root.join(format!("fixture{EXE_SUFFIX}")),
            root.join(format!("{}{EXE_SUFFIX}", p.cli())),
        )?;
        app.setup.environment.fixture = Some(root.to_owned());
        app.setup.versions = BOTH.map(|_| VersionCheck::Checked(Instant::now()));
        app.setup.next_poll = Instant::now();
        app.dialog = Dialog::Setup;
        let action = format!("Sign in to {}…", p.name());
        wait_for(&mut app, &ctx, &action);
        assert_eq!(calls(root, p)?, "version status");
        press(&mut app, &ctx, &action);
        let out = screen(&mut app, &ctx);
        assert!(!shows(&out, "Install & sign in"));
        fs::write(root.join("approve"), "")?;
        fs::write(root.join("fail-models"), "")?;
        press(&mut app, &ctx, "Sign in");
        wait_for(&mut app, &ctx, "Retry setup");
        let out = screen(&mut app, &ctx);
        assert!(shows(&out, "model list") && !shows(&out, "fixture-private"));
        assert!(!shows(&out, "Sign in with"));
        assert!(!shows(&out, "Ready") && !app.setup.info[p as usize].signed_in);
        fs::remove_file(root.join("fail-models"))?;
        press(&mut app, &ctx, "Retry setup");
        wait_for(&mut app, &ctx, "Ready · 1 model available");
        assert_eq!(
            calls(root, p)?,
            "version status version status login status models version status models"
        );
        assert!(app.setup.info[p as usize].signed_in);
    }
    Ok(())
}

#[test]
fn startup_with_a_valid_login_and_unavailable_models_recovers_without_another_login() -> Result<()>
{
    use std::env::consts::EXE_SUFFIX;
    let (_dir, mut app, ctx) = app()?;
    let bin = fixture()?;
    let root = bin.path();
    let p = Provider::Codex;
    fs::copy(
        root.join(format!("fixture{EXE_SUFFIX}")),
        root.join(format!("codex{EXE_SUFFIX}")),
    )?;
    fs::write(root.join("signed-in"), "")?;
    fs::write(root.join("fail-models"), "")?;
    app.setup.environment.fixture = Some(root.to_owned());
    app.setup.next_poll = Instant::now();
    wait_for(&mut app, &ctx, "Load models");
    assert!(!app.setup.ready(p) && app.setup.info[p as usize].signed_in);
    press(&mut app, &ctx, "Codex");
    let out = screen(&mut app, &ctx);
    assert!(!shows(&out, "Sign in with") && !shows(&out, "Install & sign in"));
    fs::remove_file(root.join("fail-models"))?;
    press(&mut app, &ctx, "Load models");
    wait_for(&mut app, &ctx, "Use Codex");
    assert!(app.setup.ready(p));
    assert_eq!(
        calls(root, p)?,
        "version status models version status models"
    );
    Ok(())
}
