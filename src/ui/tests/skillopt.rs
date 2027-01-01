//! All accounts, chats and model outputs here are synthetic.
use super::*;
use crate::{sleep::Proposal, store::skills::Plan};
use Provider::{Claude, Codex};
use std::sync::atomic::{AtomicBool, Ordering};

const MODEL: &str = "sample";
const WRITTEN: &str = "Keep the summary short.";
const SHARED: &str = "Use integer cents for all prices.";
const LEARNED: &str = "Test discounts at the exact threshold.";
const CONSENT: &str = "I allow sharing these selected turns and using my account once";

pub(super) fn example(app: &mut App, root: PathBuf) {
    app.desk.skills.enabled = true;
    app.desk.skills.sleep_enabled = true;
    app.desk.macros[1].insert(MODEL.into(), WRITTEN.into());
    let s = app.desk.session_mut();
    s.folders = vec![root];
    s.order.route = Route::Single(Codex);
    s.title = "Check the checkout".into();
    for p in BOTH {
        s.order.profiles[p as usize].model = MODEL.into();
        let info = &mut app.setup.info[p as usize];
        info.models.push(model::Model {
            id: MODEL.into(),
            name: "Sample".into(),
            ..Default::default()
        });
        info.signed_in = true;
        info.exe = std::env::current_exe().unwrap();
        info.fingerprint = process::fingerprint(&info.exe);
    }
    s.order.profiles[1].steering = WRITTEN.into();
    s.draft.text = "Review the cart changes.".into();
    for (p, question, answer) in [
        (
            Claude,
            "Check the rounding policy.",
            "Prices use integer cents.",
        ),
        (
            Codex,
            "Test the discount at exactly €20.",
            "Added a boundary test.",
        ),
        (
            Codex,
            "Avoid floats in the cart.",
            "Changed prices to cents.",
        ),
        (
            Codex,
            "Keep totals in cents too.",
            "The total now uses integer cents.",
        ),
        (
            Codex,
            "Include the threshold in the new tests.",
            "Covered the exact threshold.",
        ),
    ] {
        let mut user = asked(format!("You  ·  {}", p.name()), question);
        user.model = MODEL.into();
        let mut reply = Entry::output(p.name(), answer);
        reply.work = Some(model::Work::default());
        s.history.extend([user, reply]);
    }
}

/// For the pictures of the settings, with the names of a real project.
pub(super) fn storefront(app: &mut App) {
    example(app, PathBuf::from("/Projects/storefront"));
    let model = "gpt-5.5-codex";
    let s = app.desk.session_mut();
    s.order.profiles[1].model = model.into();
    for entry in &mut s.history {
        if !entry.model.is_empty() {
            entry.model = model.into();
        }
    }
    let folders = s.folders.clone();
    let project = app.desk.skills.project_mut(&folders);
    let shared = format!("{SHARED}\nName tests after the behaviour they check.");
    project.shared.propose(shared, "Codex", "");
    project.shared.accept();
    let learned = project.learned_mut(Codex, model);
    learned.propose(LEARNED.into(), "Codex", "");
    learned.accept();
}

pub(super) fn storefront_proposal(app: &mut App) {
    let s = app.desk.session();
    let (folders, model) = (s.folders.clone(), s.order.profiles[1].model.clone());
    let project = app.desk.skills.project_mut(&folders);
    let text = format!("{LEARNED}\nRound only the final total.");
    project.learned_mut(Codex, &model).propose(
        text,
        "Codex · gpt-5.5-codex · 4 turns · 5 calls",
        "The same correction came up in two chats about the cart.",
    );
}

pub(super) fn storefront_idle(app: &mut App) {
    let s = app.desk.session();
    app.desk.skills.idle = Some(Plan {
        folders: s.folders.clone(),
        model: s.order.profiles[1].model.clone(),
        provider: Codex,
        source: Some(Codex),
        freehand: false,
    });
}

pub(super) fn open_sleep(app: &mut App) {
    app.example_tab(true);
}

pub(super) fn open_review(app: &mut App) {
    let folders = app.desk.session().folders.clone();
    let project = app.desk.skills.project_mut(&folders);
    let origin = "Codex · sample · 4 turns · 5 calls";
    let evidence = "Repeated correction in the cart tests.";
    let learned = project.learned_mut(Codex, MODEL);
    learned.propose("Test discounts.".into(), origin, evidence);
    learned.accept();
    learned.propose(LEARNED.into(), origin, evidence);
    project.shared.propose(
        SHARED.into(),
        "Claude · sample · 5 turns · 5 calls",
        evidence,
    );
    app.example_tab(false);
}

fn fixture() -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    example(&mut app, model::normalise(dir.path())?);
    app.learning.analyze = |request, _| {
        ensure!(request.provider == "codex" && request.model == MODEL);
        ensure!(request.current_macro.is_empty() && request.current_shared.is_empty());
        ensure!(request.max_calls == 5);
        ensure!(
            request.turns.len() == 4
                && request
                    .turns
                    .iter()
                    .all(|t| t.provider == "codex" && t.model == MODEL)
        );
        ensure!(request.turns[0].user == "Test the discount at exactly €20.");
        Ok(Proposal {
            learned: LEARNED.into(),
            shared: SHARED.into(),
            evidence: "Two corrections.".into(),
            calls: 5,
        })
    };
    Ok((dir, app, ctx))
}

fn wait(app: &mut App, ctx: &Context) {
    // Five fixture calls have taken over 5 s on a busy machine.
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.learning.running() {
        assert!(Instant::now() < deadline);
        app.poll_sleep(ctx);
        thread::sleep(Duration::from_millis(5));
    }
}

fn press(app: &mut App, ctx: &Context, name: &str) -> egui::FullOutput {
    let size = [1100, 800];
    let time = ctx.input(|i| i.time);
    render(app, ctx, size, time + 0.1);
    let out = render(app, ctx, size, time + 0.5);
    click(app, ctx, size, label_pos(&out, name))
}

#[test]
fn sleep_consent_review_and_rollback_preserve_handwritten_text() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    let folders = app.desk.session().folders.clone();
    assert!(app.desk.skills.idle.is_none());
    app.open_macro(Codex);
    let out = press(&mut app, &ctx, "Suggest rules");
    label_pos(&out, "0 of 4 recent turns selected");
    press(&mut app, &ctx, "Select all");
    press(&mut app, &ctx, "Suggest now");
    assert!(app.desk.skills.last_run.is_none());
    press(&mut app, &ctx, CONSENT);
    let out = press(&mut app, &ctx, "Both");
    label_pos(&out, "0 of 5 recent turns selected");
    label_pos(
        &out,
        "Cross-provider sharing sends Claude transcript text to Codex.",
    );
    press(&mut app, &ctx, "Select all");
    press(&mut app, &ctx, "Suggest now");
    assert!(app.desk.skills.last_run.is_none());
    // Reopen to restore same-provider defaults.
    app.open_macro(Codex);
    press(&mut app, &ctx, "Suggest rules");
    press(&mut app, &ctx, "Select all");
    press(&mut app, &ctx, CONSENT);
    press(&mut app, &ctx, "Suggest now");
    wait(&mut app, &ctx);
    let pr = app.desk.skills.project(&folders).unwrap();
    assert!(pr.pending(Codex, MODEL));
    assert!(pr.shared.text.is_empty());
    assert_eq!(
        app.desk.chat_order(app.desk.session()).profiles[1].steering,
        WRITTEN
    );
    press(&mut app, &ctx, "Review changes");
    press(&mut app, &ctx, "Accept rules");
    let pr = app.desk.skills.project(&folders).unwrap();
    assert_eq!(pr.learned(Codex, MODEL).unwrap().text, LEARNED);
    assert!(pr.shared.pending.is_some() && pr.shared.text.is_empty());
    press(&mut app, &ctx, "Discard");
    press(&mut app, &ctx, "Review rollback to v0");
    press(&mut app, &ctx, "Roll back");
    let pr = app.desk.skills.project(&folders).unwrap();
    assert!(!pr.pending(Codex, MODEL));
    assert!(pr.learned(Codex, MODEL).unwrap().text.is_empty());
    assert_eq!(app.macro_form.text, WRITTEN);
    assert_eq!(app.desk.session().order.profiles[1].steering, WRITTEN);
    Ok(())
}

#[test]
fn scoped_opt_in_snapshot_survives_queue_schedule_and_restart() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    let folders = app.desk.session().folders.clone();
    app.open_macro(Codex);
    open_review(&mut app);
    {
        let pr = app.desk.skills.project_mut(&folders);
        pr.learned_mut(Codex, MODEL).accept();
        pr.shared.accept();
        assert!(pr.shared.portable().ends_with(&format!("\n{SHARED}\n")));
        assert!(!pr.shared.portable().contains(LEARNED));
    }
    assert_eq!(
        app.desk.chat_order(app.desk.session()).profiles[1].steering,
        WRITTEN
    );
    let expected = format!("{WRITTEN}\n\n{LEARNED}\n\n{SHARED}");
    for p in [Codex, Claude] {
        app.desk.session_mut().order.route = Route::Single(p);
        app.open_macro(p);
        if p == Claude {
            press(&mut app, &ctx, "Use for this model in this session");
        }
        press(
            &mut app,
            &ctx,
            "Include approved model rules and the shared project skill",
        );
        press(&mut app, &ctx, "Save");
        let s = app.desk.session();
        let order = app.desk.chat_order(s);
        let prefix = if p == Codex { &expected } else { SHARED };
        assert_eq!(order.profiles[p as usize].steering, prefix);
        let mut task = Pending {
            order,
            draft: s.draft.clone(),
        };
        let prompt = format!("{prefix}\n\n{}", s.draft.text);
        assert_eq!(task.for_provider(p).text, prompt);
        task.draft.text = "/clear".into();
        assert_eq!(task.for_provider(p).text, "/clear");
        app.dialog = Dialog::PromptPreview;
        let time = ctx.input(|i| i.time);
        render(&mut app, &ctx, [790, 570], time + 0.1);
        let out = render(&mut app, &ctx, [790, 570], time + 0.3);
        label_pos(&out, &prompt);
        app.dialog = Dialog::None;
    }
    app.desk.freehand_models[1].insert(MODEL.into());
    app.desk.session_mut().order.route = Route::Single(Codex);
    app.dialog = Dialog::Schedule;
    press(&mut app, &ctx, "Schedule draft");
    app.dialog = Dialog::None;
    app.submit(&ctx, true)?;
    let pr = app.desk.skills.project_mut(&folders);
    pr.shared.rollback();
    pr.learned_mut(Codex, MODEL)
        .propose("New proposal".into(), "fixture", "evidence");
    assert!(app.save_now());
    let mut desk = saved(app)?;
    assert_eq!(desk.macros[1][MODEL], WRITTEN);
    let s = desk.session();
    assert!(desk.skills.project(&folders).unwrap().pending(Codex, MODEL));
    assert_eq!(s.order.profiles[1].steering, WRITTEN);
    for task in [&s.queue[0], &desk.schedules[0].task] {
        assert!(task.order.freehand());
        assert_eq!(task.order.profiles[1].steering, expected);
    }
    assert_eq!(
        desk.chat_order(s).profiles[1].steering,
        format!("{WRITTEN}\n\n{LEARNED}")
    );
    desk.new_session(true);
    assert!(
        desk.chat_order(desk.session()).profiles[1]
            .steering
            .is_empty()
    );
    desk.active = 0;
    desk.session_mut().folders.push("another".into());
    assert_eq!(
        desk.chat_order(desk.session()).profiles[1].steering,
        WRITTEN
    );
    desk.session_mut().order.profiles[1].model_changed();
    assert!(desk.session().order.profiles[1].project_rules.is_empty());
    Ok(())
}

#[test]
fn idle_consent_is_local_and_reversible() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    app.open_macro(Codex);
    press(&mut app, &ctx, "Suggest rules");
    press(&mut app, &ctx, "When idle");
    press(&mut app, &ctx, "Suggest when idle");
    assert!(app.desk.skills.idle.is_none());
    press(
        &mut app,
        &ctx,
        "I allow daily sharing and usage for this project",
    );
    press(&mut app, &ctx, "Suggest when idle");
    let plan = Plan {
        folders: app.desk.session().folders.clone(),
        provider: Codex,
        model: MODEL.into(),
        source: Some(Codex),
        freehand: false,
    };
    assert_eq!(app.desk.skills.idle.as_ref(), Some(&plan));
    let mut app = restart(app)?;
    assert_eq!(app.desk.skills.idle.as_ref(), Some(&plan));
    app.explorer.entry(0).or_default();
    app.open_macro(Codex);
    press(&mut app, &ctx, "Suggest rules");
    press(&mut app, &ctx, "Turn off");
    assert!(app.desk.skills.idle.is_none() && app.desk.skills.last_run.is_none());
    Ok(())
}

#[test]
fn a_yes_to_one_run_is_no_yes_to_daily_runs() -> Result<()> {
    const DAILY: &str = "I allow daily sharing and usage for this project";
    let (_dir, mut app, ctx) = fixture()?;
    app.open_macro(Codex);
    press(&mut app, &ctx, "Suggest rules");
    press(&mut app, &ctx, "Select all");
    press(&mut app, &ctx, CONSENT);
    press(&mut app, &ctx, "When idle");
    press(&mut app, &ctx, "Suggest when idle");
    assert!(app.desk.skills.idle.is_none());
    // And the other way around.
    press(&mut app, &ctx, DAILY);
    press(&mut app, &ctx, "Run once");
    press(&mut app, &ctx, "Suggest now");
    assert!(!app.learning.running() && app.desk.skills.last_run.is_none());
    press(&mut app, &ctx, "When idle");
    press(&mut app, &ctx, "Suggest when idle");
    assert!(app.desk.skills.idle.is_none());
    press(&mut app, &ctx, DAILY);
    press(&mut app, &ctx, "Suggest when idle");
    assert!(app.desk.skills.idle.is_some());
    Ok(())
}

#[test]
fn the_rules_close_when_another_chat_is_in_front() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    // It has the same folders and the same model.
    let s = app.desk.session();
    let mut other = model::Session::new(s.folders.clone(), s.order.route);
    other.order = s.order.clone();
    app.desk.sessions.push(other);
    app.dialog = Dialog::Learning;
    for (line, page) in [
        ("Rules", settings::Page::Rules),
        ("Suggestions", settings::Page::Suggestions),
    ] {
        app.desk.active = 0;
        press(&mut app, &ctx, line);
        assert!(app.page == Some(page));
        let time = ctx.input(|i| i.time);
        render(&mut app, &ctx, [1100, 800], time + 1.);
        assert!(app.page == Some(page));
        app.desk.active = 1;
        render(&mut app, &ctx, [1100, 800], time + 2.);
        assert!(app.page.is_none());
    }
    Ok(())
}

#[test]
fn the_line_of_idle_runs_tells_folders_of_one_name_apart() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    let path = allow_idle(&mut app)[0].display().to_string();
    app.desk.session_mut().folders.clear();
    app.dialog = Dialog::Learning;
    let out = settled(&mut app, &ctx, [1100, 800], 0.);
    label_pos(&out, &format!("{path} · Codex → Codex · {MODEL}"));
    Ok(())
}

fn allow_idle(app: &mut App) -> Vec<PathBuf> {
    let folders = app.desk.session().folders.clone();
    app.desk.skills.idle = Some(Plan {
        folders: folders.clone(),
        provider: Codex,
        model: MODEL.into(),
        source: Some(Codex),
        freehand: false,
    });
    folders
}

#[test]
fn idle_needs_consent_new_turns_and_no_jobs_or_queue() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    let now = Instant::now();
    app.poll_sleep_at(&ctx, now);
    assert!(!app.learning.running());
    let folders = allow_idle(&mut app);
    let after = |minutes: u64| now + Duration::from_secs(minutes * 60);
    app.poll_sleep_at(&ctx, after(28));
    assert!(!app.learning.running());
    app.desk.session_mut().background[0] = true;
    app.poll_sleep_at(&ctx, after(33));
    assert!(!app.learning.running());
    app.desk.session_mut().background[0] = false;
    app.submit(&ctx, true)?;
    app.poll_sleep_at(&ctx, after(65));
    assert!(!app.learning.running());
    app.desk.session_mut().queue.clear();
    app.poll_sleep_at(&ctx, after(90));
    assert!(!app.learning.running());
    app.desk.skills.last_run = Some(jiff::Timestamp::now().as_second() - 23 * 3600);
    app.poll_sleep_at(&ctx, after(100));
    assert!(!app.learning.running());
    let last = jiff::Timestamp::now().as_second() - 86401;
    app.desk.skills.last_run = Some(last);
    // Every reply was already there for the last run.
    let sent: Vec<_> = app.desk.session().history.iter().map(|e| e.sent).collect();
    for e in &mut app.desk.session_mut().history {
        e.sent = Some(last - 60);
    }
    app.poll_sleep_at(&ctx, after(102));
    assert!(!app.learning.running());
    for (e, sent) in app.desk.session_mut().history.iter_mut().zip(sent) {
        e.sent = sent;
    }
    let shared = &mut app.desk.skills.project_mut(&folders).shared;
    assert!(shared.propose("Awaiting review.".into(), "fixture", "evidence"));
    app.poll_sleep_at(&ctx, after(104));
    assert!(!app.learning.running());
    app.desk.skills.project_mut(&folders).shared.pending = None;
    app.setup.info[Codex as usize].signed_in = false;
    app.poll_sleep_at(&ctx, after(106));
    assert!(!app.learning.running());
    app.setup.info[Codex as usize].signed_in = true;
    // Nothing above counted as a run.
    assert_eq!(app.desk.skills.last_run, Some(last));
    app.poll_sleep_at(&ctx, after(108));
    assert!(app.learning.running() && !app.ready_to_exit() && app.provider_busy(Codex));
    wait(&mut app, &ctx);
    let pr = app.desk.skills.project(&folders).unwrap();
    assert!(pr.pending(Codex, MODEL) && pr.shared.text.is_empty());
    assert!(app.ready_to_exit());
    Ok(())
}

#[test]
fn late_sleep_cannot_overwrite_new_rules_or_use_cleared_turns() -> Result<()> {
    let stopped = "Stopped. No changes were saved.";
    for (case, reason) in [
        ("stopped", stopped),
        ("idle turned off", stopped),
        ("work resumed", stopped),
        (
            "context cleared",
            "Selected turns changed. Suggestion discarded.",
        ),
        (
            "rules changed",
            "Instructions changed. Suggestion discarded.",
        ),
        (
            "command proposed",
            "Invalid proposed instructions. Suggestion discarded.",
        ),
        ("CLI replaced", "CLI changed. Check Providers."),
        ("CLI failed", "fixture CLI error"),
    ] {
        let (dir, mut app, ctx) = fixture()?;
        let folders = allow_idle(&mut app);
        match case {
            "command proposed" => {
                app.learning.analyze = |_, _| {
                    Ok(Proposal {
                        learned: "/clear".into(),
                        shared: String::new(),
                        evidence: String::new(),
                        calls: 5,
                    })
                }
            }
            "CLI replaced" => {
                app.setup.info[Codex as usize].fingerprint = process::fingerprint(dir.path())
            }
            "CLI failed" => app.learning.analyze = |_, _| anyhow::bail!("fixture CLI error"),
            _ => {}
        }
        app.poll_sleep_at(&ctx, Instant::now() + Duration::from_secs(31 * 60));
        assert!(app.learning.running(), "{case}");
        match case {
            "stopped" => app.learning.stop(),
            "idle turned off" => app.desk.skills.idle = None,
            "work resumed" => app.desk.session_mut().background[0] = true,
            "context cleared" => {
                let s = app.desk.session_mut();
                s.clear_context(&s.order.clone());
            }
            "rules changed" => {
                let r = &mut app.desk.skills.project_mut(&folders).shared;
                r.propose("Other convention.".into(), "fixture", "evidence");
                r.accept();
            }
            _ => {}
        }
        wait(&mut app, &ctx);
        assert_eq!(app.notice, format!("Suggest rules · {reason}"), "{case}");
        let project = app.desk.skills.project(&folders);
        assert!(project.is_none_or(|pr| !pr.pending(Codex, MODEL)), "{case}");
        if case == "rules changed" {
            assert_eq!(project.unwrap().shared.text, "Other convention.");
        }
    }
    Ok(())
}

#[test]
fn chatting_during_sleep_keeps_the_result_for_the_selected_turns() -> Result<()> {
    static REPLIED: AtomicBool = AtomicBool::new(false);
    let (_dir, mut app, ctx) = fixture()?;
    app.learning.analyze = |request, _| {
        ensure!(request.turns.len() == 12);
        while !REPLIED.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(5));
        }
        Ok(Proposal {
            learned: LEARNED.into(),
            shared: String::new(),
            evidence: "Two corrections.".into(),
            calls: 5,
        })
    };
    let s = app.desk.session_mut();
    let last = s.history[s.history.len() - 2..].to_vec();
    for _ in 0..8 {
        s.history.extend(last.clone());
    }
    let folders = s.folders.clone();
    app.open_macro(Codex);
    press(&mut app, &ctx, "Suggest rules");
    press(&mut app, &ctx, "Select all");
    press(&mut app, &ctx, CONSENT);
    press(&mut app, &ctx, "Suggest now");
    assert!(app.learning.running());
    app.desk.session_mut().history.extend(last);
    REPLIED.store(true, Ordering::Release);
    wait(&mut app, &ctx);
    let pr = app.desk.skills.project(&folders);
    assert!(
        pr.is_some_and(|pr| pr.pending(Codex, MODEL)),
        "{}",
        app.notice
    );
    Ok(())
}

#[test]
fn older_chat_saving_only_switches_preserves_newer_library_text() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    app.desk.macros[1].insert(MODEL.into(), "Newer handwritten version.".into());
    app.open_macro(Codex);
    assert_eq!(app.macro_form.text, WRITTEN);
    app.macro_form.enabled = false;
    app.save_macro(&ctx, Codex, MODEL);
    assert_eq!(app.desk.macros[1][MODEL], "Newer handwritten version.");
    let s = app.desk.session_mut();
    s.order.profiles[1].project_rules = s.folders.clone();
    app.open_macro(Codex);
    assert!(app.macro_form.enabled && app.macro_form.text.is_empty());
    app.save_macro(&ctx, Codex, MODEL);
    assert_eq!(app.desk.macros[1][MODEL], "Newer handwritten version.");
    Ok(())
}

#[test]
fn project_rules_can_be_turned_off_and_a_macro_removed() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    let s = app.desk.session_mut();
    s.order.profiles[1].project_rules = s.folders.clone();
    app.open_macro(Codex);
    let rules = "Include approved model rules and the shared project skill";
    press(&mut app, &ctx, rules);
    press(&mut app, &ctx, "Save");
    let profile = &app.desk.session().order.profiles[1];
    assert!(profile.project_rules.is_empty() && profile.steering == WRITTEN);
    app.open_macro(Codex);
    press(&mut app, &ctx, "Remove macro");
    assert!(app.desk.session().order.profiles[1].steering.is_empty());
    assert!(saved(app)?.macros[1].is_empty());
    Ok(())
}

#[cfg(unix)]
#[test]
fn confirmed_mixed_sources_reach_only_the_selected_fixture_and_require_review() -> Result<()> {
    use serde_json::json;
    use std::{fs, os::unix::fs::PermissionsExt};
    let (dir, mut app, ctx) = fixture()?;
    let path = dir.path().join("mock-claude");
    let mut script = String::from(
        r#"#!/bin/sh
set -eu
input=$(cat)
case "$input" in *"Keep the summary short."*|*"Review the cart changes."*) exit 12;; esac
echo called >> "$0.runs"
case "$(wc -l < "$0.runs" | tr -d ' ')" in
"#,
    );
    for (n, reply) in [
        json!({"scope":"shared","rule":SHARED,"support":[{"id":1,"quote":"integer cents"},{"id":3,"quote":"Avoid floats"}]}),
        json!({"answers":[{"id":4,"answer":"Use floats."},{"id":5,"answer":"Test the boundary."}]}),
        json!({"answers":[{"id":4,"answer":"Use cents."},{"id":5,"answer":"Test the boundary."}]}),
        json!({"scores":[{"id":4,"a":0,"b":2},{"id":5,"a":1,"b":1}]}),
        json!({"scores":[{"id":4,"a":2,"b":0},{"id":5,"a":1,"b":1}]}),
    ].iter().enumerate() {
        let response = json!({"type":"result","subtype":"success","num_turns":1,"stop_reason":"end_turn","is_error":false,"result":reply.to_string()});
        script.push_str(&format!("{}) echo '{response}';;\n", n + 1));
    }
    script.push_str("*) exit 13;;\nesac\n");
    fs::write(&path, script)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    app.setup.info[0].exe = path.clone();
    app.setup.info[0].fingerprint = process::fingerprint(&path);
    app.learning.analyze = crate::sleep::run;
    let s = app.desk.session_mut();
    s.history[0].body = "Please use integer cents.".into();
    s.order.route = Route::Single(Claude);
    s.order.profiles[0].steering = WRITTEN.into();
    let folders = s.folders.clone();
    app.open_macro(Claude);
    press(&mut app, &ctx, "Suggest rules");
    let out = press(&mut app, &ctx, "Both");
    label_pos(
        &out,
        "Cross-provider sharing sends Codex transcript text to Claude.",
    );
    press(&mut app, &ctx, "Select all");
    press(&mut app, &ctx, "Suggest now");
    assert!(!path.with_extension("runs").exists());
    press(&mut app, &ctx, CONSENT);
    press(&mut app, &ctx, "Suggest now");
    wait(&mut app, &ctx);
    assert_eq!(
        fs::read_to_string(path.with_extension("runs"))?
            .lines()
            .count(),
        5
    );
    let pr = app.desk.skills.project(&folders).unwrap();
    assert!(
        pr.shared.text.is_empty() && pr.shared.pending.is_some(),
        "{}",
        app.notice
    );
    press(&mut app, &ctx, "Review changes");
    press(&mut app, &ctx, "Accept skill");
    assert_eq!(
        app.desk.skills.project(&folders).unwrap().shared.text,
        SHARED
    );
    assert_eq!(
        app.desk.chat_order(app.desk.session()).profiles[0].steering,
        WRITTEN
    );
    Ok(())
}

#[test]
fn learning_settings_require_opt_in_and_keep_existing_rules() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    assert!(!app.desk.skills.enabled && !app.desk.skills.sleep_enabled);
    let folders = vec![model::normalise(dir.path())?];
    let s = app.desk.session_mut();
    s.folders = folders.clone();
    s.order.route = Route::Single(Codex);
    let profile = &mut s.order.profiles[1];
    profile.model = MODEL.into();
    profile.steering = WRITTEN.into();
    profile.project_rules = folders.clone();
    app.desk.skills.project_mut(&folders).shared.text = SHARED.into();
    assert_eq!(
        app.desk.chat_order(app.desk.session()).profiles[1].steering,
        WRITTEN
    );
    app.dialog = Dialog::Appearance;
    press(&mut app, &ctx, "Learning");
    press(&mut app, &ctx, "Suggest rules");
    assert!(!app.desk.skills.sleep_enabled);
    press(&mut app, &ctx, "Project rules");
    assert!(app.desk.skills.enabled && !app.desk.skills.allows_sleep());
    assert_eq!(
        app.desk.chat_order(app.desk.session()).profiles[1].steering,
        format!("{WRITTEN}\n\n{SHARED}")
    );
    press(&mut app, &ctx, "Suggest rules");
    assert!(app.desk.skills.allows_sleep() && app.desk.skills.idle.is_none());
    press(&mut app, &ctx, "Suggestions");
    assert!(app.page == Some(settings::Page::Suggestions));
    let out = press(&mut app, &ctx, "When idle");
    assert!(mentions(&out, "may incur charges"));
    assert!(app.desk.skills.last_run.is_none() && app.desk.skills.idle.is_none());
    app.leave_page(&ctx);
    press(&mut app, &ctx, "Rules");
    assert!(app.page == Some(settings::Page::Rules));
    let out = press(&mut app, &ctx, "Shared project skill · v0");
    label_pos(&out, SHARED);
    app.leave_page(&ctx);
    press(&mut app, &ctx, "How it works");
    let out = press(&mut app, &ctx, "Turning them off");
    label_pos(&out, "SkillOpt-Sleep");
    app.leave_page(&ctx);
    allow_idle(&mut app);
    press(&mut app, &ctx, "Project rules");
    assert!(!app.desk.skills.enabled && !app.desk.skills.sleep_enabled);
    assert!(app.desk.skills.idle.is_none());
    let desk = saved(app)?;
    assert!(!desk.skills.enabled && !desk.skills.sleep_enabled && desk.skills.idle.is_none());
    assert_eq!(desk.skills.project(&folders).unwrap().shared.text, SHARED);
    assert_eq!(
        desk.chat_order(desk.session()).profiles[1].steering,
        WRITTEN
    );
    Ok(())
}

#[test]
fn legacy_idle_plan_does_not_authorize_sleep() -> Result<()> {
    let (_dir, mut app, _ctx) = fixture()?;
    allow_idle(&mut app);
    let mut legacy = serde_json::to_value(&app.desk.skills)?;
    for key in ["enabled", "sleep_enabled"] {
        legacy.as_object_mut().unwrap().remove(key);
    }
    app.desk.skills = serde_json::from_value(legacy)?;
    assert!(app.save_now());
    let app = restart(app)?;
    assert!(!app.desk.skills.enabled && !app.desk.skills.sleep_enabled);
    assert!(app.desk.skills.idle.is_none());
    Ok(())
}

#[test]
fn preview_sources_match_active_rules_and_ignore_pending_changes() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    let folders = app.desk.session().folders.clone();
    app.desk.session_mut().order.profiles[1].project_rules = folders.clone();
    let project = app.desk.skills.project_mut(&folders);
    project.shared.text = SHARED.into();
    project.learned_mut(Codex, MODEL).text = LEARNED.into();
    project
        .shared
        .propose("Awaiting approval".into(), "Example", "Evidence");
    app.dialog = Dialog::PromptPreview;
    let out = press(&mut app, &ctx, "Learned rules");
    label_pos(&out, "Your macro");
    label_pos(&out, "Shared skill");
    label_pos(&out, LEARNED);
    label_pos(
        &out,
        &format!("{WRITTEN}\n\n{LEARNED}\n\n{SHARED}\n\nReview the cart changes."),
    );
    app.desk.skills.enabled = false;
    app.desk.session_mut().order.profiles[1].steering.clear();
    app.open_macro(Codex);
    assert!(!app.macro_form.enabled);
    assert_eq!(app.macro_form.text, WRITTEN);
    app.save_macro(&ctx, Codex, MODEL);
    assert!(
        app.desk.chat_order(app.desk.session()).profiles[1]
            .project_rules
            .is_empty()
    );
    assert_eq!(app.desk.session().order.profiles[1].project_rules, folders);
    Ok(())
}

#[test]
fn idle_plan_can_be_disabled_from_a_blank_chat() -> Result<()> {
    let (_dir, mut app, ctx) = fixture()?;
    allow_idle(&mut app);
    app.desk.new_session(false);
    app.explorer.entry(app.desk.active).or_default();
    app.dialog = Dialog::Learning;
    press(&mut app, &ctx, "Turn off");
    assert!(app.desk.skills.idle.is_none());
    assert!(app.desk.skills.allows_sleep());
    Ok(())
}

#[test]
fn an_isolated_automation_leaves_the_project_rules_with_the_source() -> Result<()> {
    let (_dir, mut app, _ctx) = fixture()?;
    let folders = app.desk.session().folders.clone();
    app.desk.skills.project_mut(&folders).shared.text = SHARED.into();
    app.desk.session_mut().order.profiles[1].project_rules = folders.clone();
    let s = app.desk.session();
    let sent = |s| app.desk.chat_order(s).profiles[1].steering.clone();
    assert_eq!(sent(s), format!("{WRITTEN}\n\n{SHARED}"));
    let selection = automation::Selection {
        folders: folders.clone(),
        worktrees: folders,
        ..Default::default()
    };
    let target = selection.target(s, &[]).unwrap();
    assert_eq!(sent(&target), WRITTEN);
    Ok(())
}

#[test]
fn an_automation_can_leave_its_worktree_and_keeps_its_last_run() -> Result<()> {
    for keep in [true, false] {
        let (dir, mut app, ctx) = app()?;
        let root = model::normalise(dir.path())?;
        let [source, checkout, notes] =
            ["shop", "shop-automation", "notes"].map(|name| root.join(name));
        for folder in [&source, &checkout, &notes] {
            std::fs::create_dir(folder)?;
        }
        app.desk.session_mut().folders = vec![checkout.clone(), notes.clone()];
        // Rendering also checks the real clock. Stay clear of the current hour.
        let hour = (Local::now().hour() + 12) % 24;
        let mut schedule = schedule_for(app.desk.session(), &Local::now());
        schedule.hour = hour as u32;
        schedule.minute = 30;
        let sunday = [false, false, false, false, false, false, true];
        schedule.repeat = model::Repeat::from_days(sunday);
        schedule.worktrees = vec![(source.clone(), checkout)];
        app.desk.schedules = vec![schedule];
        app.dialog = Dialog::Schedule;
        app.schedule.saved = true;
        press(&mut app, &ctx, &format!("{hour:02}:30 · Sun"));
        // Edit the original folder from now on, or stop using it at all.
        let folder = source.display().to_string();
        press(&mut app, &ctx, if keep { "Use worktree" } else { &folder });
        // Without a day it would never run again, so there is nothing to apply.
        press(&mut app, &ctx, "Sun");
        press(&mut app, &ctx, "Done");
        assert!(!app.trees.busy && app.desk.sessions.len() == 1);
        press(&mut app, &ctx, "Sun");
        let size = [1100, 800];
        let out = settled(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
        let done = label_pos(&out, "Done");
        tap(&mut app, &ctx, size, done, egui::PointerButton::Primary);
        assert!(app.trees.busy);
        // Its time came round while the change was prepared.
        app.desk.schedules[0].last_day = Some(7);
        app.desk.schedules[0].status = "Skipped".into();
        wait_while(&mut app, &ctx, |app| app.trees.busy);
        assert_eq!(app.schedule.error, "");
        let a = &app.desk.schedules[0];
        assert!(a.worktrees.is_empty());
        assert_eq!((a.last_day, a.status.as_str()), (Some(7), "Skipped"));
        let target = app.desk.sessions.iter().find(|s| s.id == a.session);
        let expected = if keep {
            vec![source, notes]
        } else {
            vec![notes]
        };
        assert_eq!(target.unwrap().folders, expected);
    }
    Ok(())
}
