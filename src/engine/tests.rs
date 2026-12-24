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
fn preflight_needs_only_the_selected_provider() -> Result<()> {
    let mut f = Fixture::new()?;
    let s = Session::new(vec![f.root.clone()], Route::Single(Provider::Codex));
    let mut task = Pending {
        order: s.order.clone(),
        draft: Draft {
            text: "Review".into(),
            ..Default::default()
        },
    };
    for p in BOTH {
        f.providers[p as usize].signed_in = false;
        task.order.route = Route::Single(p);
        assert!(Prepared::from(&task, &s, &f.providers).is_err());
        let other = BOTH[1 - p as usize];
        task.order.route = Route::Single(other);
        let prepared = Prepared::from(&task, &s, &f.providers)?;
        assert_eq!(prepared.turn.provider, other);
        assert_eq!(prepared.turn.draft, task.draft);
        f.providers[p as usize].signed_in = true;
    }
    Ok(())
}
#[test]
fn cli_update_after_inspection_prevents_launch() -> Result<()> {
    let mut f = Fixture::new()?;
    f.providers[1].fingerprint.as_mut().unwrap().len += 1;
    let ctx = egui::Context::default();
    let mut s = Session::new(vec![f.root.clone()], Route::Single(Provider::Codex));
    let mut job = f.launch(&mut s, Route::Single(Provider::Codex), "Review", &ctx)?;
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert!(s.paused && s.ledger.records.is_empty());
    assert!(s.history.last().unwrap().body.contains("Codex CLI changed"));
    assert!(job.sides.iter().all(|side| side.activity.is_empty()));
    Ok(())
}
#[test]
fn freehand_resumes_only_its_own_thread_and_preserves_literal_prompts() -> Result<()> {
    let f = Fixture::new()?;
    let web = f.root.with_file_name("web");
    fs::create_dir(&web)?;
    check_freehand_threads(&f, &[f.root.clone(), web])?;
    check_freehand_threads(&f, std::slice::from_ref(&f.root))
}

fn check_freehand_threads(f: &Fixture, folders: &[PathBuf]) -> Result<()> {
    let ctx = egui::Context::default();
    for p in BOTH {
        let mut s = Session::new(folders.to_vec(), Route::Single(p));
        for (freehand, text) in [
            (false, "regular"),
            (true, "  literal prompt\n"),
            (false, "resume"),
            (true, "resume"),
            (true, "/compact"),
        ] {
            let mut order = s.order.clone();
            order.profiles[p as usize].freehand = freehand;
            order.compact = text == "/compact";
            let mut pending = Pending {
                order,
                draft: Draft {
                    text: text.into(),
                    ..Default::default()
                },
            };
            if freehand && s.thread(p, true).id.is_none() {
                assert!(s.thread(p, false).id.is_some());
                pending.order.compact = true;
                assert!(Prepared::from(&pending, &s, &f.providers).is_err());
                pending.order.compact = false;
            }
            s.push(pending)?;
            let task = s.take_turn().unwrap();
            let prepared = Prepared::from(&task, &s, &f.providers)?;
            assert_eq!(prepared.turn.resume, s.thread(p, freehand).id);
            let mut job = Job::start(prepared, ctx.clone());
            assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
            let line = s.history.last().unwrap();
            assert!(!line.failed, "{p:?} · {text:?} · {}", line.body);
            assert_eq!(line.body, text);
            assert_eq!(line.freehand, freehand);
            assert_eq!(s.ledger.records.last().unwrap().freehand, freehand);
            assert_eq!(s.thread(p, freehand).usage.used, Some(42));
        }
        let restored: Session = serde_json::from_value(serde_json::to_value(&s)?)?;
        for (mode, suffix) in [(false, "thread"), (true, "freehand")] {
            let id = format!("{}-{suffix}", p.name().to_lowercase());
            assert_eq!(restored.thread(p, mode).id.as_ref(), Some(&id));
        }
    }
    Ok(())
}

#[test]
fn actual_pipes_resume_deny_image_and_compact() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let mut s = Session::new(vec![f.root.clone()], Route::Single(Provider::Codex));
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
    let line = s.history.last().unwrap();
    assert_eq!(line.body, "approvals");
    assert_eq!(line.files, [PathBuf::from("first.md")]);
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
        if p == Provider::Codex {
            assert!(f.root.join("released").exists(), "Killed with stdin open");
        }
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

fn background_fixture(p: Provider, prompt: &str) -> Result<(Fixture, egui::Context, Session, Job)> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let route = Route::Single(p);
    let mut s = Session::new(vec![f.root.clone()], route);
    let mut job = f.launch(&mut s, route, prompt, &ctx)?;
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert!(
        job.background() && s.background[p as usize],
        "{p:?} · {:?}",
        s.history
    );
    assert!(!s.interrupted && !s.paused);
    assert_eq!(s.history.last().unwrap().body, "Started the review.");
    assert_eq!(s.ledger.records.len(), 1);
    Ok((f, ctx, s, job))
}

#[test]
fn background_tasks_finish_after_the_parent_and_publish_one_follow_up() -> Result<()> {
    for p in BOTH {
        let (_f, ctx, mut s, mut job) = background_fixture(p, "bg-ask")?;
        let i = p as usize;
        assert!(!wait_for(&mut job, &mut s, &ctx, |job| !job.sides[i]
            .requests
            .is_empty())?);
        s.draft.text = "Leave this draft alone.".into();
        let mut req = job.sides[i].requests.pop_front().unwrap();
        if p == Provider::Claude {
            req.questions[0].select(0);
        }
        req.questions[0].select(1);
        let answers = req.answer().unwrap();
        req.respond(answers);
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(!job.background() && !s.background[i] && !s.interrupted);
        assert_eq!(s.draft.text, "Leave this draft alone.");
        assert_eq!(
            s.history
                .iter()
                .map(|e| e.body.as_str())
                .collect::<Vec<_>>(),
            [
                "Started the review.",
                "Totals verified.",
                "Review complete."
            ],
            "{p:?}"
        );
        assert_eq!(s.history[1].files, [PathBuf::from("review.txt")]);
        assert_eq!(s.subsessions[0].status, "completed");
        assert_eq!(s.ledger.records.len(), 2);
        assert!(!s.ledger.records[0].background && s.ledger.records[1].background);
        assert_eq!(
            s.ledger.records[1].charges[0].tokens.unwrap().total(),
            10,
            "{p:?}"
        );
        if p == Provider::Claude {
            assert_eq!(s.ledger.records[1].charges[0].usd, Some(0.01));
        }
    }
    Ok(())
}

#[test]
fn background_stop_addresses_one_native_run_without_cancelling_a_sibling() -> Result<()> {
    for p in BOTH {
        let (_f, ctx, mut s, mut job) = background_fixture(p, "bg-siblings")?;
        let side = &job.sides[p as usize];
        assert_eq!(side.targets.len(), 2);
        let mut stale = side.targets["worker"].clone();
        stale.run.push_str("-old");
        job.stop_agent(&stale)?;
        job.stop_agent(&side.targets["sibling"])?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(
            s.subsessions
                .iter()
                .find(|c| c.id == "sibling")
                .unwrap()
                .status,
            "stopped"
        );
        assert_eq!(
            s.subsessions
                .iter()
                .find(|c| c.id == "worker")
                .unwrap()
                .status,
            "completed"
        );
        assert_eq!(s.history.last().unwrap().body, "Review complete.");
        assert!(!s.paused);
    }
    Ok(())
}

#[test]
fn codex_background_agent_stops_only_after_its_own_shell_exits() -> Result<()> {
    for prompt in [
        "bg-shell-stop",
        "bg-shell-race",
        "bg-shell-restart",
        "bg-shell-retry",
        "bg-shell-old",
    ] {
        let (f, ctx, mut s, mut job) = background_fixture(Provider::Codex, prompt)?;
        let selected = job.sides[1].targets["sibling"].clone();
        job.stop_agent(&selected)?;
        job.stop_agent(&selected)?;
        if prompt == "bg-shell-restart" {
            assert!(!wait_for(&mut job, &mut s, &ctx, |j| j.sides[1]
                .targets
                .get("sibling")
                .is_some_and(|t| t.run == "new"))?);
            job.stop_agent(&selected)?;
            job.stop_agent(&job.sides[1].targets["sibling"])?;
        }
        if prompt == "bg-shell-retry" {
            let key = "terminal/sibling/turn-sibling/command";
            assert!(!wait_for(&mut job, &mut s, &ctx, |j| {
                j.sides[1].targets.contains_key(key) && j.sides[1].agents["sibling"].1 == "failed"
            })?);
            assert!(
                s.history
                    .iter()
                    .any(|e| e.failed && e.body.contains("still running"))
            );
            job.stop_agent(&job.sides[1].targets[key])?;
        }
        if matches!(prompt, "bg-shell-stop" | "bg-shell-retry") {
            assert!(!wait_for(&mut job, &mut s, &ctx, |_| f
                .root
                .join("checking")
                .exists())?);
            let side = &job.sides[1];
            assert!(side.targets.contains_key("worker") && !side.targets.contains_key("sibling"));
            if prompt == "bg-shell-stop" {
                assert_eq!(side.agents["sibling"].1, "stopping");
                assert_eq!(s.history.len(), 1);
            }
            fs::write(f.root.join("gone"), "")?;
        }
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(!s.interrupted && !s.paused && !s.background[1], "{prompt}");
        let status = |id: &str| {
            s.subsessions
                .iter()
                .find(|c| c.id == id)
                .unwrap()
                .status
                .as_str()
        };
        assert_eq!(status("worker"), "completed");
        if matches!(
            prompt,
            "bg-shell-stop" | "bg-shell-race" | "bg-shell-restart"
        ) {
            assert_eq!(status("sibling"), "stopped");
            assert_eq!(s.subsessions.len(), 2);
            assert_eq!(s.history[1].body, "Background agent stopped.");
        } else {
            assert_eq!(status("sibling"), "failed");
            assert!(s.history[1].failed);
            if prompt == "bg-shell-retry" {
                assert_eq!(status("terminal/sibling/turn-sibling/command"), "stopped");
            } else {
                assert!(s.history[1].body.contains("could not confirm"));
            }
        }
    }
    Ok(())
}

#[test]
fn background_stop_reaps_a_quiet_provider_and_does_not_finish_another_turn() -> Result<()> {
    for p in BOTH {
        let (f, ctx, mut s, mut job) = background_fixture(p, "bg-stay")?;
        s.interrupted = true;
        job.stop();
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(s.interrupted && !s.background[p as usize]);
        assert_eq!(s.ledger.records.len(), 1);
        assert_eq!(s.subsessions[0].status, "stopped");
        assert_eq!(fs::read_to_string(f.root.join("stopped"))?, p.name());
    }
    Ok(())
}

#[test]
fn background_follow_up_rejected_before_send_is_kept_for_retry() -> Result<()> {
    for p in BOTH {
        let (f, ctx, mut s, mut job) = background_fixture(p, "bg-stay")?;
        let task = Pending {
            order: s.order.clone(),
            draft: Draft {
                text: "Send with the image.".into(),
                images: vec![f.root.join("vanished.png")],
                ..Draft::default()
            },
        };
        s.push(task.clone())?;
        let next = s.take_turn().unwrap();
        job.follow_up(Prepared::from(&next, &s, &f.providers)?, &next)?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(job.background() && s.background[p as usize] && !s.interrupted && s.paused);
        assert_eq!(s.queue.front(), Some(&task));
        assert_eq!(s.ledger.records.len(), 1);
        job.stop();
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    }
    Ok(())
}

#[test]
fn codex_background_child_can_finish_with_only_a_final_snapshot() -> Result<()> {
    let (_f, ctx, mut s, mut job) = background_fixture(Provider::Codex, "bg-final-only")?;
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert_eq!(s.history[1].body, "Totals verified.");
    assert_eq!(s.history[1].files, [PathBuf::from("review.txt")]);
    assert_eq!(s.subsessions[0].status, "completed");
    Ok(())
}

#[test]
fn background_agents_can_finish_after_a_parent_error_without_releasing_the_queue() -> Result<()> {
    for p in BOTH {
        let f = Fixture::new()?;
        let ctx = egui::Context::default();
        let route = Route::Single(p);
        let mut s = Session::new(vec![f.root.clone()], route);
        let mut job = f.launch(&mut s, route, "bg-parent-failed", &ctx)?;
        s.push(Pending {
            order: s.order.clone(),
            draft: Draft {
                text: "Wait.".into(),
                ..Draft::default()
            },
        })?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(job.background() && s.history[0].failed && s.paused);
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(s.history[1].body, "Totals verified.");
        assert_eq!(s.history[2].body, "Review complete.");
        assert!(s.ledger.records[0].failed && !s.ledger.records[1].failed);
        assert!(s.paused && s.take_turn().is_none() && s.queue.len() == 1);
        assert!(!s.interrupted && !s.background.contains(&true));
    }
    Ok(())
}

#[test]
fn idle_background_processes_release_stdin_after_the_last_follow_up() -> Result<()> {
    let mut jobs = vec![];
    for p in BOTH {
        jobs.push((p, background_fixture(p, "bg-standby")?));
    }
    for (p, (f, ctx, mut s, mut job)) in jobs {
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(fs::read_to_string(f.root.join("released"))?, p.name());
        assert_eq!(s.history.last().unwrap().body, "Review complete.");
        assert!(!s.background.contains(&true) && !s.interrupted && !s.paused);
    }
    Ok(())
}

#[test]
fn codex_background_terminal_requires_a_matching_item_and_process() -> Result<()> {
    for prompt in [
        "bg-terminal",
        "bg-terminal-exit",
        "bg-terminal-stale",
        "bg-terminal-old",
    ] {
        let (_f, ctx, mut s, mut job) = background_fixture(Provider::Codex, prompt)?;
        if prompt == "bg-terminal" {
            assert!(!wait_for(&mut job, &mut s, &ctx, |j| !j.sides[1]
                .targets
                .is_empty())?);
            assert_eq!(job.sides[1].targets.len(), 1);
            job.stop_agent(job.sides[1].targets.values().next().unwrap())?;
        }
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(s.ledger.records.len(), 1);
        assert!(!s.history[0].failed && !s.background[1] && !s.interrupted);
        match prompt {
            "bg-terminal" => assert_eq!(s.subsessions[0].status, "stopped"),
            "bg-terminal-exit" => {
                assert_eq!(s.subsessions[0].status, "completed");
                assert_eq!(s.history[1].body, "Background terminal completed.");
            }
            "bg-terminal-stale" => assert!(s.subsessions.is_empty() && s.history.len() == 1),
            _ => {
                assert!(s.subsessions.is_empty() && s.history[1].body.contains("could not confirm"))
            }
        }
    }
    Ok(())
}

#[test]
fn background_disconnect_preserves_foreground_success_and_marks_work_interrupted() -> Result<()> {
    for p in BOTH {
        let (_f, ctx, mut s, mut job) = background_fixture(p, "bg-disconnect")?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(!s.history[0].failed && s.history.last().unwrap().failed);
        assert_eq!(s.subsessions[0].status, "disconnected");
        assert_eq!(s.ledger.records.len(), 1);
        assert!(!s.background[p as usize]);
        let dir = tempfile::tempdir()?;
        let (mut store, mut desk) = crate::store::Store::open(dir.path().into())?;
        let rows = s.history.len();
        *desk.session_mut() = s;
        store.save(&mut desk)?;
        drop(store);
        let (_store, desk) = crate::store::Store::open(dir.path().into())?;
        let restored = desk.session();
        assert_eq!(restored.history.len(), rows);
        assert_eq!(restored.ledger.records.len(), 1);
        assert!(!restored.background[p as usize] && restored.queue.is_empty());
        assert_eq!(restored.subsessions[0].status, "disconnected");
    }
    Ok(())
}

#[test]
fn background_withdrawal_only_removes_the_finished_agents_permissions() -> Result<()> {
    let (_f, ctx, mut s, mut job) = background_fixture(Provider::Claude, "bg-task-cancel")?;
    assert!(!wait_for(&mut job, &mut s, &ctx, |job| {
        let live = &job.sides[0];
        live.agents["sibling"].1 == "stopped" && live.requests.len() == 1
    })?);
    let q = job.sides[0].requests.pop_front().unwrap();
    assert!(q.detail.contains("Check the cart totals") && q.detail.contains("worker"));
    q.respond(crate::provider::interaction::Reply::Decline);
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert_eq!(s.history.last().unwrap().body, "Review complete.");
    Ok(())
}

#[test]
fn background_files_survive_a_missing_final_notification() -> Result<()> {
    let (_f, ctx, mut s, mut job) = background_fixture(Provider::Claude, "bg-no-notification")?;
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert_eq!(s.history.len(), 2);
    assert_eq!(s.history[1].files, [PathBuf::from("review.txt")]);
    assert_eq!(s.subsessions[0].status, "completed");
    Ok(())
}

#[test]
fn claude_background_snapshot_replaces_tasks_and_skips_ambient_watchers() -> Result<()> {
    let (_f, ctx, mut s, mut job) = background_fixture(Provider::Claude, "bg-snapshot")?;
    assert_eq!(job.sides[0].agents.len(), 1);
    assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    assert_eq!(s.subsessions[0].status, "finished");
    assert_eq!(s.history.last().unwrap().body, "Review complete.");
    Ok(())
}

#[test]
fn late_reply_after_stop_cannot_restart_a_background_turn() -> Result<()> {
    for p in BOTH {
        let (f, ctx, mut s, mut job) = background_fixture(p, "bg-ask")?;
        let i = p as usize;
        assert!(!wait_for(&mut job, &mut s, &ctx, |j| !j.sides[i]
            .requests
            .is_empty())?);
        let mut stale = job.sides[i].requests.pop_front().unwrap();
        stale.questions[0].select(1);
        let answer = stale.answer().unwrap();
        job.stop();
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        stale.respond(answer);
        assert!(!s.background[i] && !job.background());
        assert_eq!(s.ledger.records.len(), 1);
        assert!(!s.history.iter().any(|e| e.body == "Review complete."));
        assert!(!f.root.join("review.txt").exists());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn code_and_browser_share_one_provider_setup_and_revoke_separately() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let mut service = crate::intelligence::Service::start(vec![f.root.clone()], ctx.clone())?;
    for provider in BOTH {
        let mut s = Session::new(vec![f.root.clone()], Route::Single(provider));
        let _browser = crate::browser_tools::Bridge::new(&s.id, ctx.clone())?;
        let mut task = Pending {
            order: s.order.clone(),
            draft: Draft {
                text: "code-and-browser".into(),
                ..Default::default()
            },
        };
        let plan = |task: &Pending| Prepared::from(task, &s, &f.providers);
        service.share(false);
        assert!(plan(&task)?.with_code(Some(&service)).code.is_none());
        service.share(true);
        task.order.profiles[provider as usize].freehand = true;
        let restricted = plan(&task)?.with_code(Some(&service));
        assert!(restricted.code.is_none() && restricted.browser.is_none());
        task.order.profiles[provider as usize].freehand = false;
        let shared = plan(&task)?.with_code(Some(&service));
        assert!(shared.code.is_some() && shared.browser.is_some());
        assert!(shared.turn.guidance.contains("initd_browser"));
        let protected = plan(&task)?.with_shared_folders(&[1]);
        assert!(
            protected.turn.guidance.contains("read-only")
                && protected.turn.guidance.contains("Switch to worktree")
        );
        assert!(!shared.turn.guidance.contains("Switch to worktree"));
        assert_ne!(protected.turn.guidance, shared.turn.guidance);
        assert_eq!(protected.turn.draft.text, task.draft.text);
        let old = Binding::from(&shared);
        service.share(false);
        assert!(old != Binding::from(&plan(&task)?.with_code(Some(&service))));
        service.share(true);
        let fresh = plan(&task)?.with_code(Some(&service));
        assert!(old != Binding::from(&fresh));
        s.push(task)?;
        s.take_turn().unwrap();
        let mut job = Job::start(fresh, ctx.clone());
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        let entry = s.history.last().unwrap();
        assert!(!entry.failed, "{provider:?}: {}", entry.body);
        assert_eq!(entry.body, "code-and-browser");
    }
    Ok(())
}

#[test]
fn guidance_distinguishes_solo_mentions_and_paired_reviews() -> Result<()> {
    let f = Fixture::new()?;
    for p in BOTH {
        let peer = model::other(p);
        let s = Session::new(vec![f.root.clone()], Route::Single(p));
        let mut task = Pending {
            order: s.order.clone(),
            draft: Draft {
                text: "Review".into(),
                ..Draft::default()
            },
        };
        let single = Prepared::from(&task, &s, &f.providers)?.with_shared_folders(&[1]);
        let hint = single.turn.guidance;
        assert!(hint.contains(&format!("@{}", peer.name())));
        assert!(hint.contains("Switch to worktree"));
        assert!(!hint.contains("session settings"));
        assert!(!hint.contains("chat_wait"));

        task.draft.group = Some((p, String::new()));
        let mut direct = Prepared::from(&task, &s, &f.providers)?;
        let ctx = egui::Context::default();
        direct.coordinate(&crate::coordination::Room::default(), p, false, &ctx);
        assert!(direct.turn.guidance.contains("Do not call chat_wait"));

        task.draft.peer = Some((peer, String::new()));
        let room = crate::coordination::Room::default();
        for participant in [&task, &task.guest().unwrap()] {
            let mut plan = Prepared::from(participant, &s, &f.providers)?;
            plan.coordinate(&room, p, true, &ctx);
            assert!(plan.turn.guidance.contains("chat_wait"));
            assert!(!plan.turn.guidance.contains("CLI consultation"));
        }
    }
    Ok(())
}
