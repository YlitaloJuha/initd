use super::*;
use crate::model::{BOTH, Draft, Order, normalise};
use std::{fs, os::unix::fs::PermissionsExt, time::Instant};

pub(crate) struct Fixture {
    _temp: tempfile::TempDir,
    pub root: PathBuf,
    pub providers: [Installation; 2],
}
impl Fixture {
    pub fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?.join("project with spaces");
        fs::create_dir(&root)?;
        fs::write(root.join("app.txt"), "original\n")?;
        let exe = dir.path().join("cli");
        fs::write(
            &exe,
            include_str!("../../scripts/fixtures/rust-providers.py"),
        )?;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700))?;
        let providers = BOTH.map(|_| Installation {
            exe: exe.clone(),
            fingerprint: crate::process::fingerprint(&exe),
            signed_in: true,
            ..Default::default()
        });
        Ok(Self {
            _temp: dir,
            root,
            providers,
        })
    }
    pub fn launch(
        &self,
        s: &mut Session,
        route: Route,
        prompt: &str,
        ctx: &egui::Context,
    ) -> Result<Job> {
        let mut order = Order::new(route);
        order.compact = prompt == "/compact";
        let mut images = vec![];
        if prompt == "image" {
            images.push(crate::media::store(
                self._temp.path(),
                image::RgbaImage::new(1, 1),
            )?);
        }
        let pending = Pending {
            order,
            draft: Draft {
                text: prompt.into(),
                images,
                ..Draft::default()
            },
        };
        s.push(pending)?;
        let task = s.take_turn().unwrap();
        Ok(Job::start(
            Prepared::from(&task, s, &self.providers)?,
            ctx.clone(),
        ))
    }
}

pub(crate) fn wait_for(
    job: &mut Job,
    s: &mut Session,
    ctx: &egui::Context,
    ready: impl Fn(&Job) -> bool,
) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let finished = job.drain(s, ctx);
        if finished || ready(job) {
            return Ok(finished);
        }
        ensure!(Instant::now() < deadline, "no response");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn duet_preflight_needs_both_providers_before_starting_either() -> Result<()> {
    let mut f = Fixture::new()?;
    let s = Session::new(vec![f.root.clone()], Route::Duet);
    let mut task = Pending {
        order: s.order.clone(),
        draft: Draft {
            text: "Review".into(),
            ..Default::default()
        },
    };
    for p in BOTH {
        f.providers[p as usize].signed_in = false;
        task.order.route = Route::Duet;
        assert!(Prepared::from(&task, &s, &f.providers).is_err());
        let other = BOTH[1 - p as usize];
        task.order.route = Route::Single(other);
        assert!(Prepared::from(&task, &s, &f.providers).is_ok());
        f.providers[p as usize].signed_in = true;
    }
    Ok(())
}
#[test]
fn cli_update_after_inspection_prevents_both_duet_launches() -> Result<()> {
    let mut f = Fixture::new()?;
    f.providers[1].fingerprint.as_mut().unwrap().len += 1;
    let ctx = egui::Context::default();
    let mut s = Session::new(vec![f.root.clone()], Route::Duet);
    let mut job = f.launch(&mut s, Route::Duet, "Review", &ctx)?;
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert!(s.paused && s.ledger.records.is_empty());
    assert!(s.history.last().unwrap().body.contains("Codex CLI changed"));
    assert!(job.sides.iter().all(|side| side.activity.is_empty()));
    Ok(())
}
#[test]
fn actual_pipes_resume_deny_image_and_compact() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let mut s = Session::new(vec![f.root.clone()], Route::Duet);
    for text in ["  untouched\n", "resume", "image", "permission", "/compact"] {
        for p in BOTH {
            let i = p as usize;
            let mut j = f.launch(&mut s, Route::Single(p), text, &ctx)?;
            if text == "permission" {
                assert!(!wait_for(&mut j, &mut s, &ctx, |j| !j.sides[i]
                    .requests
                    .is_empty())?);
                let request = j.sides[i].requests.pop_front().unwrap();
                request.respond(crate::provider::interaction::Reply::Decline);
            }
            assert!(wait_for(&mut j, &mut s, &ctx, |_| false)?);
            let line = s.history.last().unwrap();
            assert!(!line.failed, "{p:?} · {text:?} · {}", line.body);
            assert_eq!(line.body, text);
            assert_eq!(s.threads[i].usage.used, Some(42));
            assert_eq!(s.threads[i].usage.limit, Some(100000));
            assert!(j.sides[i].agents.contains_key("child"));
        }
    }
    assert_eq!(s.threads[0].id.as_deref(), Some("claude-thread"));
    assert_eq!(s.threads[1].id.as_deref(), Some("codex-thread"));
    assert_eq!(s.subsessions.len(), 2);
    assert_eq!(s.ledger.records.len(), 10);
    let c = &s.ledger.records[0].charges[0];
    assert_eq!(c.usd, Some(0.012));
    assert_eq!(c.tokens.unwrap().total(), 45);
    assert_eq!(s.ledger.limits[0][0].used, Some(40.));
    let x = &s.ledger.records[1].charges[0];
    assert_eq!(x.model, "fixture-codex");
    assert_eq!(x.tokens.unwrap().total(), 42);
    Ok(())
}
#[test]
fn duet_refuses_callbacks_without_changing_permissions_or_waiting_for_input() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let mut s = Session::new(vec![f.root.clone()], Route::Duet);
    let mut job = f.launch(&mut s, Route::Duet, "duet-permission", &ctx)?;
    assert!(!wait_for(&mut job, &mut s, &ctx, |j| j.review.is_some()
        || j.sides.iter().any(|side| !side.requests.is_empty()))?);
    let review = job
        .review
        .as_ref()
        .expect("Duet must not ask for more access");
    assert_eq!(review.errors, [None, None]);
    assert!(review.changes.iter().all(Vec::is_empty));
    assert!(s.threads.iter().all(|t| t.id.is_none()));
    Ok(())
}
#[test]
fn duet_waits_for_choice_and_applies_only_the_selected_provider() -> Result<()> {
    let ctx = egui::Context::default();
    for choice in [None, Some(Provider::Claude), Some(Provider::Codex)] {
        let f = Fixture::new()?;
        let app = f.root.join("app.txt");
        let mut s = Session::new(vec![f.root.clone()], Route::Duet);
        s.threads[0].id = Some("previous".into());
        let mut j = f.launch(&mut s, Route::Duet, "Implement the change.\n", &ctx)?;
        assert!(!wait_for(&mut j, &mut s, &ctx, |j| j.review.is_some())?);
        let review = j.review.as_ref().unwrap();
        assert_eq!(s.ledger.records.len(), 2);
        assert!(s.ledger.records.iter().all(|r| r.duet));
        assert_ne!(s.ledger.records[0].provider, s.ledger.records[1].provider);
        assert_eq!(review.errors, [None, None]);
        assert!(review.changes.iter().all(|c| c.len() == 1));
        assert_eq!(s.threads[0].id.as_deref(), Some("previous"));
        assert_eq!(s.threads[1].id, None);
        assert!(s.interrupted);
        assert_eq!(fs::read_to_string(&app)?, "original\n");
        if let Some(p) = choice {
            j.accept(p, ctx.clone())?;
            assert!(wait_for(&mut j, &mut s, &ctx, |_| false)?);
            assert!(s.history.iter().any(|entry| entry.files.contains(&app)));
            assert_eq!(
                fs::read_to_string(&app)?,
                format!("solution from {}\n", p.name())
            );
        } else {
            drop(j);
            assert_eq!(fs::read_to_string(&app)?, "original\n");
        }
    }
    Ok(())
}
#[test]
fn delayed_accept_protects_external_edits_and_keeps_review() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let mut s = Session::new(vec![f.root.clone()], Route::Duet);
    let mut j = f.launch(&mut s, Route::Duet, "Implement the change.\n", &ctx)?;
    assert!(!wait_for(&mut j, &mut s, &ctx, |j| j.review.is_some())?);
    let file = f.root.join("app.txt");
    fs::write(&file, "outside editor")?;
    j.accept(Provider::Claude, ctx.clone())?;
    assert!(!wait_for(&mut j, &mut s, &ctx, |j| j.review.is_some())?);
    assert!(j.conflict.as_deref().unwrap().contains("Conflict"));
    assert_eq!(fs::read_to_string(file)?, "outside editor");
    assert!(s.interrupted);
    Ok(())
}
#[test]
fn stop_interrupts_both_kinds_of_child_and_pauses_queue() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    for p in BOTH {
        let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
        let mut j = f.launch(&mut s, Route::Single(p), "stop", &ctx)?;
        let start = Instant::now();
        while s.threads[p as usize].id.is_none() {
            assert!(!j.drain(&mut s, &ctx));
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(5));
        }
        j.stop();
        assert!(wait_for(&mut j, &mut s, &ctx, |_| false)?);
        assert!(s.paused && s.history.last().unwrap().failed);
    }
    Ok(())
}

#[test]
fn questions_use_native_keys_and_cancelled_requests_disappear() -> Result<()> {
    use crate::provider::interaction::Reply;
    let ctx = egui::Context::default();
    let f = Fixture::new()?;
    for p in BOTH {
        let i = p as usize;
        let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
        for text in ["question", "cancel"] {
            let mut j = f.launch(&mut s, Route::Single(p), text, &ctx)?;
            assert!(!wait_for(&mut j, &mut s, &ctx, |j| {
                j.sides[i]
                    .requests
                    .front()
                    .is_some_and(|r| !r.questions.is_empty())
            })?);
            assert_eq!(j.sides[i].requests.len(), 1);
            let mut request = j.sides[i].requests.pop_front().unwrap();
            assert!(request.answer().is_none());
            let mut reply = Reply::Decline;
            if text == "question" {
                request.questions[0].select(0);
                request.questions[0].select(1);
                reply = request.answer().unwrap();
            }
            request.respond(reply);
            assert!(wait_for(&mut j, &mut s, &ctx, |_| false)?);
            let line = s.history.last().unwrap();
            assert!(!line.failed, "{p:?} · {text} · {}", line.body);
        }
    }
    Ok(())
}

#[test]
fn nested_codex_approvals_use_matching_paths_even_when_answered_out_of_order() -> Result<()> {
    use crate::provider::interaction::Reply;
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let route = Route::Single(Provider::Codex);
    let mut s = Session::new(vec![f.root.clone()], route);
    let mut job = f.launch(&mut s, route, "approvals", &ctx)?;
    assert!(!wait_for(&mut job, &mut s, &ctx, |j| j.sides[1]
        .requests
        .len()
        == 2)?);
    let requests = &mut job.sides[1].requests;
    for (name, other, reply) in [
        ("first", "second", Reply::Approve),
        ("second", "first", Reply::Decline),
    ] {
        let request = requests.pop_back().unwrap();
        assert!(request.detail.contains("/root/grandchild"));
        assert!(
            request
                .detail
                .contains(&format!("update {name}.txt → {name}.md"))
        );
        assert!(!request.detail.contains(other));
        request.respond(reply);
    }
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert_eq!(s.history.last().unwrap().body, "approvals");
    assert_eq!(job.sides[1].agents["grandchild"].1, "completed");
    Ok(())
}

#[test]
fn native_stop_reaches_the_provider_even_in_a_quiet_turn() -> Result<()> {
    let ctx = egui::Context::default();
    for p in BOTH {
        let f = Fixture::new()?;
        let i = p as usize;
        let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
        let mut job = f.launch(&mut s, Route::Single(p), "native-stop", &ctx)?;
        let start = Instant::now();
        while s.threads[i].id.is_none() {
            assert!(!job.drain(&mut s, &ctx));
            ensure!(start.elapsed() < Duration::from_secs(5), "No thread");
            thread::sleep(Duration::from_millis(5));
        }
        job.stop();
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(s.paused && s.history.last().unwrap().failed);
        assert_eq!(fs::read_to_string(f.root.join("stopped"))?, p.name());
    }
    Ok(())
}

#[test]
fn only_a_successful_foreground_result_releases_the_next_turn() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    for (p, prompt, ok, expected) in [
        (Provider::Claude, "api-failure", false, "busy"),
        (Provider::Claude, "queued-error", false, "usage limit"),
        (Provider::Claude, "aborted", false, "interrupted"),
        (
            Provider::Claude,
            "peer-only",
            false,
            "closed before finishing",
        ),
        (Provider::Claude, "never-started", false, "did not start"),
        (Provider::Claude, "foreign", true, "foreign"),
        (Provider::Claude, "retry", true, "retry"),
        (Provider::Claude, "tools", true, "tools"),
        (Provider::Codex, "api-failure", false, "Usage limit reached"),
        (Provider::Codex, "private-error", false, "details hidden"),
        (Provider::Codex, "late-status", true, "late-status"),
        (Provider::Codex, "early", true, "early"),
        (Provider::Codex, "retry", true, "Checking\n\nretry"),
        (Provider::Codex, "async", true, "Pick a folder"),
    ] {
        let route = Route::Single(p);
        let mut s = Session::new(vec![f.root.clone()], route);
        let mut job = f.launch(&mut s, route, prompt, &ctx)?;
        s.push(Pending {
            order: Order::new(route),
            draft: Draft {
                text: "waiting".into(),
                ..Default::default()
            },
        })?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        let line = s.history.last().unwrap();
        assert_eq!(!line.failed, ok, "{p:?} · {prompt} · {}", line.body);
        if ok {
            assert_eq!(line.body, expected, "{p:?} · {prompt}");
        } else {
            assert!(line.body.contains(expected), "{}", line.body);
        }
        match (p, prompt) {
            (Provider::Claude, "peer-only") => assert!(!line.body.contains("unrelated response")),
            (Provider::Claude, "tools") => {
                assert_eq!(line.files, [PathBuf::from("app.txt")]);
                assert_eq!(s.subsessions.len(), 1);
                assert_eq!(s.subsessions[0].status, "completed");
            }
            (Provider::Codex, "async") => assert_eq!(line.questions[0].options, ["Src", "Tests"]),
            (Provider::Codex, "private-error") => assert!(!line.body.contains("private")),
            (Provider::Codex, "late-status") => assert_eq!(s.subsessions[0].status, "completed"),
            (Provider::Codex, "early") => {
                assert_eq!(s.threads[1].id.as_deref(), Some("codex-thread"))
            }
            (Provider::Codex, "retry") => {
                assert_eq!(s.ledger.records[0].charges[0].model, "rerouted-model")
            }
            _ => {}
        }
        assert_eq!(s.take_turn().is_some(), ok);
    }
    Ok(())
}

#[test]
fn mismatched_claude_resume_keeps_the_original_session_and_pauses() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let route = Route::Single(Provider::Claude);
    let mut s = Session::new(vec![f.root.clone()], route);
    s.threads[0].id = Some("original".into());
    let mut job = f.launch(&mut s, route, "wrong-session", &ctx)?;
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert!(s.paused && s.history.last().unwrap().failed);
    assert!(
        s.history
            .last()
            .unwrap()
            .body
            .contains("different conversation")
    );
    assert_eq!(s.threads[0].id.as_deref(), Some("original"));
    Ok(())
}

#[test]
fn codex_waits_for_close_once_and_never_steals_an_active_thread() -> Result<()> {
    let ctx = egui::Context::default();
    let f = Fixture::new()?;
    let route = Route::Single(Provider::Codex);
    for id in ["closing", "busy"] {
        let mut s = Session::new(vec![f.root.clone()], route);
        s.threads[1].id = Some(id.into());
        let mut job = f.launch(&mut s, route, "hello", &ctx)?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(s.threads[1].id.as_deref(), Some(id));
        let line = s.history.last().unwrap();
        if id == "busy" {
            assert!(s.paused && line.failed && line.body.contains("Another Codex client"));
        } else {
            assert_eq!(line.body, "hello");
        }
    }
    Ok(())
}
