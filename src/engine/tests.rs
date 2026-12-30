use super::*;
use crate::model::{BOTH, Draft, Link, Order, normalise};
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
    let deadline = Instant::now() + Duration::from_secs(120);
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
    let mut task = Pending::plain(s.order.clone(), "Review");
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
fn a_queued_prompt_survives_a_missing_image_or_folder() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    for p in BOTH {
        for reason in ["A queued image is missing", "Session folders changed"] {
            let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
            let mut task = Pending::plain(s.order.clone(), "Review");
            if reason.contains("image") {
                task.draft.images.push(f.root.join("deleted.png"));
            } else {
                s.folders = vec![f.root.join("../project with spaces")];
            }
            s.push(task.clone())?;
            let sent = s.take_turn().unwrap();
            let plan = Prepared::from(&sent, &s, &f.providers)?;
            let mut job = Job::launch(plan, ctx.clone(), Some(Box::new(sent)));
            assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
            assert!(s.history.last().unwrap().body.starts_with(reason));
            assert!(s.paused && s.queue.len() == 1 && s.queue[0] == task);
        }
    }
    Ok(())
}
#[test]
fn a_chosen_model_runs_at_its_own_effort_and_speed() -> Result<()> {
    let mut f = Fixture::new()?;
    let ctx = egui::Context::default();
    for p in BOTH {
        let i = p as usize;
        f.providers[i].models.push(model::Model {
            id: "sample".into(),
            default_effort: Some("medium".into()),
            fast: Some("priority".into()),
            ..Default::default()
        });
        let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
        s.order.profiles[i].model = "sample".into();
        for fast in [true, false] {
            s.order.profiles[i].fast = fast;
            s.push(Pending::plain(s.order.clone(), "Review"))?;
            let task = s.take_turn().unwrap();
            let plan = Prepared::from(&task, &s, &f.providers)?;
            // A resumed Codex thread would keep the effort of its last model.
            let effort = if p == Provider::Codex { "medium" } else { "" };
            assert_eq!(plan.turn.profile.effort, effort);
            let mut job = Job::start(plan, ctx.clone());
            assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
            assert_eq!(s.history.last().unwrap().body, "Review");
            assert_eq!(s.ledger.records.last().unwrap().fast, fast);
        }
    }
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
            let mut pending = Pending::plain(order, text);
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
            assert!(start.elapsed() < Duration::from_secs(120));
            thread::sleep(Duration::from_millis(5));
        }
        j.stop();
        assert!(wait_for(&mut j, &mut s, &ctx, |_| false)?);
        let line = s.history.last().unwrap();
        assert!(
            s.paused && line.failed && line.body == "Stopped",
            "{line:?}"
        );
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
            ensure!(start.elapsed() < Duration::from_secs(120), "No thread");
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
fn closing_a_session_stops_its_provider() -> Result<()> {
    let ctx = egui::Context::default();
    for p in BOTH {
        let f = Fixture::new()?;
        let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
        let mut job = f.launch(&mut s, Route::Single(p), "native-stop", &ctx)?;
        assert!(!wait_for(&mut job, &mut s, &ctx, |job| job.checkpoint_due)?);
        assert!(s.threads[p as usize].id.is_some());
        drop(job);
        let deadline = Instant::now() + Duration::from_secs(120);
        while fs::read_to_string(f.root.join("stopped")).ok().as_deref() != Some(p.name()) {
            ensure!(Instant::now() < deadline, "{} kept running", p.name());
            thread::sleep(Duration::from_millis(5));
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
        (Provider::Claude, "dropped", false, "cancelled the prompt"),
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
        s.push(Pending::plain(Order::new(route), "waiting"))?;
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
fn compaction_is_one_line_and_a_failed_request_holds_the_queue() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let failed = "Context was not compacted. Not enough messages to compact.";
    let done = "Context compacted. 240K → 9K tokens.";
    for (p, prompt, result, ok, said) in [
        (Provider::Claude, "/compact", "success", true, done),
        (Provider::Claude, "/compact", "retried", true, done),
        (Provider::Claude, "/compact", "failed", false, failed),
        (Provider::Claude, "hello", "failed", true, failed),
        (
            Provider::Codex,
            "/compact",
            "new",
            true,
            "Context compacted.",
        ),
        (
            Provider::Codex,
            "/compact",
            "old",
            true,
            "Context compacted.",
        ),
        (
            Provider::Codex,
            "/compact",
            "both",
            true,
            "Context compacted.",
        ),
    ] {
        fs::write(f.root.join("compaction"), result)?;
        let route = Route::Single(p);
        let mut s = Session::new(vec![f.root.clone()], route);
        s.threads[p as usize].id = Some(format!("{}-thread", p.name().to_lowercase()));
        let mut job = f.launch(&mut s, route, prompt, &ctx)?;
        s.push(Pending::plain(Order::new(route), "waiting"))?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        let line = s.history.last().unwrap();
        let expected = if prompt == "hello" {
            format!("{said}\n\nhello")
        } else {
            said.into()
        };
        assert_eq!((&line.body, line.failed), (&expected, !ok), "{p:?}");
        assert_eq!(s.take_turn().is_some(), ok);
    }
    Ok(())
}

fn remarks(s: &Session) -> Vec<&str> {
    let own = s
        .history
        .iter()
        .filter(|e| e.author == "initd" && !e.failed);
    own.map(|e| e.body.as_str()).collect()
}

#[test]
fn a_missing_mcp_server_is_mentioned_once_in_each_chat() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let long = "MCP client for `codex_apps` failed to start: MCP startup failed: handshaking with MCP server failed: Send message error Transport [rmcp::transport::worker::WorkerTransport<HttpClientWorker>] error: unexpected server response: HTTP 401: {\n  \"error\": {}\n}";
    let private = "MCP client for `private` failed to start: Authorization: Bearer private";
    let claude = serde_json::json!([
        {"name":"claude.ai Google Drive","status":"needs-auth"},
        {"name":"github","status":"failed"},
        {"name":"claude.ai Gmail","status":"needs-auth"},
        {"name":"docs","status":"connected"},
        {"name":"slow","status":"pending"},
        {"name":"initd_browser","status":"failed"},
    ]);
    let codex = serde_json::json!([
        {"name":"codex_apps","status":"starting","error":null},
        {"name":"codex_apps","status":"failed","error":long},
        {"name":"old","status":"cancelled","error":null},
        {"name":"initd_code","status":"failed","error":"x"},
        {"threadId":"codex-thread","name":"private","status":"failed","error":private},
        {"threadId":"child","name":"elsewhere","status":"failed","error":"x"},
        {"threadId":"codex-thread","name":"linear","status":"failed",
            "error":"The linear MCP server is not logged in. Run `codex mcp login linear`."},
        {"threadId":"codex-thread","name":"notion","status":"failed","error":"Expired",
            "failureReason":"reauthenticationRequired"},
    ]);
    // All of them, whatever their state, without those that initd brings itself.
    let known = [
        vec![
            ("claude.ai Google Drive", Link::SignIn),
            ("github", Link::Failed),
            ("claude.ai Gmail", Link::SignIn),
            ("docs", Link::Connected),
            ("slow", Link::Starting),
        ],
        vec![
            ("codex_apps", Link::Failed),
            ("old", Link::Unclear),
            ("private", Link::Failed),
            ("linear", Link::SignIn),
            ("notion", Link::SignIn),
        ],
    ];
    let known = known.map(|all| {
        all.into_iter()
            .map(|(n, l)| (n.to_owned(), l))
            .collect::<Vec<_>>()
    });
    let use_mcp = "Run claude in a terminal and use /mcp.";
    let drives = "claude.ai Google Drive, claude.ai Gmail";
    for (p, mut servers, expected) in [
        (
            Provider::Claude,
            claude,
            vec![
                format!("MCP sign-in needed · {drives}. {use_mcp}"),
                format!("MCP did not start · github. {use_mcp}"),
            ],
        ),
        (
            Provider::Codex,
            codex,
            vec![
                "MCP did not start · codex_apps · unexpected server response: HTTP 401. Run codex in a terminal and use /mcp.".into(),
                "MCP did not start · private. Run codex in a terminal and use /mcp.".into(),
                "MCP sign-in needed · linear. Run codex mcp login linear in a terminal.".into(),
                "MCP sign-in needed · notion. Run codex mcp login notion in a terminal.".into(),
            ],
        ),
    ] {
        let route = Route::Single(p);
        for _chat in 0..2 {
            let mut s = Session::new(vec![f.root.clone()], route);
            for _turn in 0..2 {
                fs::write(f.root.join("servers"), servers.to_string())?;
                let mut job = f.launch(&mut s, route, "hello", &ctx)?;
                assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
                assert_eq!(s.history.last().unwrap().body, "hello");
                assert_eq!(remarks(&s), expected);
                assert_eq!(s.connectors[p as usize].as_deref(), Some(&known[p as usize][..]));
                assert_eq!(s.connectors[model::other(p) as usize], None);
            }
            // The same server with another problem is news.
            let before = servers.clone();
            servers[1] = serde_json::json!({"name":servers[1]["name"],"error":"mcp login",
                "status": if p == Provider::Claude { "needs-auth" } else { "failed" }});
            fs::write(f.root.join("servers"), servers.to_string())?;
            let mut job = f.launch(&mut s, route, "hello", &ctx)?;
            assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
            assert_eq!(remarks(&s).len(), expected.len() + 1);
            servers = before;
        }
    }
    Ok(())
}

#[test]
fn a_hook_that_stops_the_turn_says_why() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let route = Route::Single(Provider::Codex);
    for (prompt, said) in [
        ("hook-stop", Some(" · Save a checkpoint first.")),
        (
            "hook-private",
            Some(". It gave no reason that can be shown."),
        ),
        // Codex went on, as after a hook that holds back a tool's output.
        ("hook-tool", None),
    ] {
        let mut s = Session::new(vec![f.root.clone()], route);
        let mut job = f.launch(&mut s, route, prompt, &ctx)?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(s.paused, said.is_some());
        assert_eq!(s.history.last().unwrap().failed, said.is_some());
        let mut expected = vec!["Codex hook warning · Two files changed".to_owned()];
        expected.extend(said.map(|said| format!("Codex hook stopped the turn{said}")));
        assert_eq!(remarks(&s), expected);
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
        assert!(!s.history.iter().any(|e| e.body.contains("could not stop")));
        assert!(!s.paused);
    }
    Ok(())
}

#[test]
fn a_refused_stop_is_reported_while_the_agent_carries_on() -> Result<()> {
    for p in BOTH {
        let (f, ctx, mut s, mut job) = background_fixture(p, "bg-refused")?;
        let target = job.sides[p as usize].targets["worker"].clone();
        job.stop_agent(&target)?;
        assert!(!wait_for(&mut job, &mut s, &ctx, |_| f
            .root
            .join("held")
            .exists())?);
        // A second click asks nothing new.
        job.stop_agent(&target)?;
        fs::write(f.root.join("acted"), "")?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        let said: Vec<_> = s.history.iter().map(|e| e.body.as_str()).collect();
        assert!(said[1].contains("could not stop that agent"), "{said:?}");
        assert_eq!(said[2..], ["Totals verified.", "Review complete."]);
        assert_eq!(s.subsessions[0].status, "completed");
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
fn a_follow_up_waits_for_the_providers_own_reply_to_end() -> Result<()> {
    for p in BOTH {
        let (f, ctx, mut s, mut job) = background_fixture(p, "bg-busy")?;
        assert!(!wait_for(&mut job, &mut s, &ctx, |j| {
            j.sides[p as usize].answer == "Nothing to add." && f.root.join("held").exists()
        })?);
        s.push(Pending::plain(s.order.clone(), "Follow up now."))?;
        let next = s.take_turn().unwrap();
        job.follow_up(Prepared::from(&next, &s, &f.providers)?, &next)?;
        assert!(!job.begin(&mut s));
        fs::write(f.root.join("acted"), "")?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        let said: Vec<_> = s.history.iter().map(|e| e.body.as_str()).collect();
        assert!(
            said.ends_with(&["Review complete.", "Nothing to add.", "Same conversation."]),
            "{p:?} · {said:?}"
        );
    }
    Ok(())
}

#[test]
fn background_follow_up_rejected_before_send_is_kept_for_retry() -> Result<()> {
    for (p, moved) in BOTH.into_iter().flat_map(|p| [(p, false), (p, true)]) {
        let (f, ctx, mut s, mut job) = background_fixture(p, "bg-stay")?;
        let image = (!moved).then(|| f.root.join("vanished.png"));
        let task = Pending {
            order: s.order.clone(),
            draft: Draft {
                text: "Follow up now.".into(),
                images: image.into_iter().collect(),
                ..Draft::default()
            },
        };
        s.push(task.clone())?;
        let next = s.take_turn().unwrap();
        let prepared = Prepared::from(&next, &s, &f.providers)?;
        if moved {
            // The chosen folder now leads somewhere else.
            let away = f.root.with_extension("moved");
            fs::rename(&f.root, &away)?;
            std::os::unix::fs::symlink(&away, &f.root)?;
        }
        job.follow_up(prepared, &next)?;
        assert!(!job.begin(&mut s));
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
        s.push(Pending::plain(s.order.clone(), "Wait."))?;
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
        let said: Vec<_> = s.history.iter().map(|e| e.body.as_str()).collect();
        assert!(
            said.ends_with(&["Review complete.", "Nothing to add."]),
            "{said:?}"
        );
        assert!(!s.background.contains(&true) && !s.interrupted && !s.paused);
    }
    Ok(())
}

#[test]
fn codex_background_terminal_requires_a_matching_item_and_process() -> Result<()> {
    for prompt in [
        "bg-terminal",
        "bg-terminal-killed",
        "bg-terminal-exit",
        "bg-terminal-stale",
        "bg-terminal-old",
    ] {
        let (_f, ctx, mut s, mut job) = background_fixture(Provider::Codex, prompt)?;
        if matches!(prompt, "bg-terminal" | "bg-terminal-killed") {
            assert!(!wait_for(&mut job, &mut s, &ctx, |j| !j.sides[1]
                .targets
                .is_empty())?);
            assert_eq!(job.sides[1].targets.len(), 1);
            let target = job.sides[1].targets.values().next().unwrap();
            job.stop_agent(target)?;
            job.stop_agent(target)?;
        }
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(s.ledger.records.len(), 1);
        assert!(!s.history[0].failed && !s.background[1] && !s.interrupted);
        match prompt {
            "bg-terminal" => assert_eq!(s.subsessions[0].status, "stopped"),
            "bg-terminal-killed" => {
                assert_eq!(s.subsessions[0].status, "stopped");
                assert_eq!(s.history[1].body, "Background terminal stopped.");
                assert!(!s.history[1].failed);
            }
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
        s.queue.push_back(Pending::plain(s.order.clone(), "Next"));
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(s.paused && s.queue.pop_front().is_some());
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
fn claude_still_reports_on_a_task_that_ended_before_the_first_reply() -> Result<()> {
    for prompt in ["bg-early", "bg-early-list"] {
        let (_f, ctx, mut s, mut job) = background_fixture(Provider::Claude, prompt)?;
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(s.history.last().unwrap().body, "Review complete.");
        assert!(!s.interrupted && !s.background[0], "{prompt}");
    }
    Ok(())
}

#[test]
fn late_reply_after_stop_cannot_restart_a_background_turn() -> Result<()> {
    for p in BOTH {
        let (_f, ctx, mut s, mut job) = background_fixture(p, "bg-ask")?;
        let i = p as usize;
        assert!(!wait_for(&mut job, &mut s, &ctx, |j| !j.sides[i]
            .requests
            .is_empty())?);
        let mut stale = job.sides[i].requests.pop_front().unwrap();
        stale.questions[0].select(1);
        let answer = stale.answer().unwrap();
        job.stop();
        stale.respond(answer);
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert!(!s.background[i] && !job.background());
        assert_eq!(s.ledger.records.len(), 1);
        assert_eq!(s.history.last().unwrap().body, "Background work stopped.");
        assert_eq!(s.history.len(), 2);
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn an_agent_knows_the_app_and_whether_its_folder_is_temporary() -> Result<()> {
    use crate::app_tools::{LOOSE, NOTE, Offers};
    let f = Fixture::new()?;
    let data = f._temp.path().join("data");
    std::fs::create_dir_all(&data)?;
    let loose = crate::workspace::loose::create(&data)?;
    for p in BOTH {
        for (folder, temporary) in [(&f.root, false), (&loose, true)] {
            let mut s = Session::new(vec![folder.clone()], Route::Single(p));
            s.thread_mut(p, false).id = Some("earlier".into());
            let mut task = Pending::plain(s.order.clone(), "Hello");
            let plan = |task: &Pending| -> Result<_> {
                let plan = Prepared::from(task, &s, &f.providers)?;
                Ok(plan.with_app(&s.id, &Offers::default()))
            };
            let usual = plan(&task)?;
            assert!(usual.turn.guidance.contains(NOTE));
            assert_eq!(usual.turn.guidance.contains(LOOSE), temporary);
            let grant = usual.app.unwrap();
            assert!(!grant.at_once && grant.who == p && grant.chat == s.id);
            assert!(grant.folders.iter().eq([folder]));
            let free = if p == Provider::Claude {
                "bypassPermissions"
            } else {
                "danger-full-access"
            };
            task.order.profiles[p as usize].mode = free.into();
            assert!(plan(&task)?.app.unwrap().at_once);
            // Neither has use for it.
            task.order.compact = true;
            let compact = plan(&task)?;
            task.order.compact = false;
            task.order.profiles[p as usize].freehand = true;
            for plan in [compact, plan(&task)?] {
                assert!(plan.app.is_none() && !plan.turn.guidance.contains(NOTE));
            }
        }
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
        let mut task = Pending::plain(s.order.clone(), "code-and-browser");
        let plan = |task: &Pending| Prepared::from(task, &s, &f.providers);
        service.share(false);
        assert!(plan(&task)?.with_code(Some(&service)).code.is_none());
        service.share(true);
        task.order.profiles[provider as usize].freehand = true;
        let restricted = plan(&task)?.with_code(Some(&service));
        assert!(restricted.code.is_none() && restricted.browser.is_none());
        // The index may still cover folders that the session has left.
        let moved = Session::new(vec![f._temp.path().into()], Route::Single(provider));
        let moved = Prepared::from(
            &Pending::plain(moved.order.clone(), ""),
            &moved,
            &f.providers,
        )?;
        assert!(moved.with_code(Some(&service)).code.is_none());
        task.order.profiles[provider as usize].freehand = false;
        let shared = plan(&task)?.with_code(Some(&service));
        assert!(shared.code.is_some() && shared.browser.is_some());
        assert!(shared.turn.guidance.contains("initd_browser"));
        task.order.scheduled = true;
        let scheduled = plan(&task)?;
        assert!(scheduled.browser.is_none());
        assert!(
            scheduled
                .turn
                .guidance
                .contains("A schedule sent this prompt")
        );
        task.order.scheduled = false;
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
        let mut task = Pending::plain(s.order.clone(), "Review");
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
        for (participant, role) in [
            (&task, "You own the initial request"),
            (&task.guest().unwrap(), "You are the invited participant"),
        ] {
            let mut plan = Prepared::from(participant, &s, &f.providers)?;
            plan.coordinate(&room, p, true, &ctx);
            let hint = plan.turn.guidance;
            assert!(plan.chat.is_some() && hint.contains(role), "{hint}");
            assert!(hint.contains("chat_wait") && !hint.contains("Do not call chat_wait"));
            assert!(!hint.contains("CLI consultation"));
        }
    }
    Ok(())
}

fn replay(p: Provider, said: Vec<Signal>, s: &mut Session, ctx: &egui::Context) -> Job {
    let said = said.into_iter().map(|signal| (p, signal)).collect();
    Job::replay(Route::Single(p), said, Duration::ZERO, s, ctx)
}

#[test]
fn a_waiting_participant_gets_the_finished_reply_and_does_not_see_it_twice() -> Result<()> {
    let ctx = egui::Context::default();
    for p in BOTH {
        let peer = model::other(p);
        for error in [None, Some("Usage limit reached".to_owned())] {
            let ok = error.is_none();
            let mut s = Session::new(vec![], Route::Single(p));
            let room = crate::coordination::Room::default();
            let said = vec![Signal::Delta("Subtotal is €45.".into())];
            let mut first = replay(p, said, &mut s, &ctx);
            first.inbox = Some(room.join(p, true, &ctx).0);
            first.seen = 1;
            let mut guest = replay(peer, vec![], &mut s, &ctx);
            let (inbox, grant) = room.join(peer, true, &ctx);
            guest.inbox = Some(inbox);
            let (tx, reply) = mpsc::sync_channel(1);
            let open = Arc::new(());
            let wait = serde_json::json!({"name":"chat_wait"});
            grant.0.send((wait, tx, Arc::downgrade(&open)))?;
            assert!(!guest.drain(&mut s, &ctx) && guest.waiting_on_peer());
            assert!(first.working() && !guest.working());
            assert!(reply.try_recv().is_err());

            first.tx.send(Event::Finished(p, error))?;
            assert!(first.drain(&mut s, &ctx) && !guest.waiting_on_peer());
            let reply = reply.try_recv()?;
            assert_eq!(
                reply.is_ok_and(|text| text.contains("Subtotal is €45.")),
                ok
            );
            // A failed turn may not have read the chat.
            assert_eq!(s.thread(p, false).seen, usize::from(ok));
            assert!(guest.end(peer, &mut s, &ctx));
            assert_eq!(s.thread(peer, false).seen, if ok { 2 } else { 0 });
        }
    }
    Ok(())
}

#[test]
fn steering_only_takes_plain_text_for_the_running_turn() {
    type Change<'a> = &'a dyn Fn(&mut Session, &mut Job);
    let ctx = egui::Context::default();
    for p in BOTH {
        let refusal = |change: Change| {
            let mut s = Session::new(vec![], Route::Single(p));
            s.draft.text = "Use dry run".into();
            let mut job = replay(p, vec![Signal::SteerReady("turn".into())], &mut s, &ctx);
            change(&mut s, &mut job);
            job.steer_input(&s, None).err()
        };
        assert_eq!(refusal(&|_, _| ()), None);
        let peer = model::other(p);
        let group = "Send a group chat message as a new turn.";
        let same = "Steering requires the same provider and FreeHand mode as the running turn.";
        let text = "Steering accepts text only, without attachments or commands.";
        let request = || crate::provider::interaction::Request::questionnaire(vec![]);
        let cases: [(Change, &str); 11] = [
            (&|_, job| job.paired = true, group),
            (&|s, _| s.draft.address(p, None), group),
            (
                &|s, _| s.draft.text = format!("Ask @{} first", peer.name()),
                group,
            ),
            (&|s, _| s.order.route = Route::Single(peer), same),
            (&|s, _| s.order.profiles[p as usize].freehand = true, same),
            (&|s, _| s.draft.images.push("shot.png".into()), text),
            (&|s, _| s.draft.text = "/clear".into(), text),
            (&|s, _| s.draft.text = " ".into(), text),
            (
                &|s, _| s.steering = Some((String::new(), p, String::new())),
                "Waiting for the previous correction to be read.",
            ),
            (
                &|_, job| job.sides[p as usize].requests.push_back(request()),
                "Answer the pending request before steering.",
            ),
            (&|_, job| job.stop(), "The current turn is ending."),
        ];
        for (n, (change, reason)) in cases.into_iter().enumerate() {
            assert_eq!(refusal(change), Some(reason), "{p:?} case {n}");
        }
    }
}

#[test]
fn only_an_ordinary_prompt_pays_for_a_reply_hint() -> Result<()> {
    let f = Fixture::new()?;
    for p in BOTH {
        let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
        s.thread_mut(p, false).id = Some("thread".into());
        for (text, freehand, compact, asks) in [
            ("Review", false, false, true),
            (" /review", false, false, false),
            ("Review", true, false, false),
            ("", false, true, false),
        ] {
            let mut task = Pending::plain(s.order.clone(), text);
            task.order.compact = compact;
            task.order.profiles[p as usize].freehand = freehand;
            let mut plan = Prepared::from(&task, &s, &f.providers)?;
            plan.enable_suggestions();
            assert_eq!(plan.turn.suggest, asks, "{text:?}");
        }
    }
    Ok(())
}

#[test]
fn a_reply_hint_needs_an_idle_chat_and_an_empty_draft() {
    type Change<'a> = &'a dyn Fn(&mut Session);
    let ctx = egui::Context::default();
    let p = Provider::Claude;
    let changes: [(Change, bool); 6] = [
        (&|_| (), true),
        (&|s| s.paused = true, false),
        (
            &|s| s.queue.push_back(Pending::plain(s.order.clone(), "Next")),
            false,
        ),
        (&|s| s.draft.text = "My own words".into(), false),
        (&|s| s.order.route = Route::Single(Provider::Codex), false),
        (&|s| s.background[1] = true, false),
    ];
    for (n, (change, offered)) in changes.into_iter().enumerate() {
        let mut s = Session::new(vec![], Route::Single(p));
        let mut job = replay(p, vec![Signal::Delta("Done.".into())], &mut s, &ctx);
        change(&mut s);
        let (tx, slot) = mpsc::sync_channel(1);
        job.tx
            .send(Event::Stream(p, Signal::OfferSuggestion(tx)))
            .unwrap();
        // The turn is over either way. The hint is written afterwards.
        assert!(job.drain(&mut s, &ctx) && !s.interrupted, "case {n}");
        assert_eq!(s.history.last().unwrap().body, "Done.");
        assert_eq!(slot.try_recv().is_ok(), offered, "case {n}");
        assert_eq!(s.suggestion.is_some(), offered, "case {n}");
    }
}

#[test]
fn streamed_output_stays_with_its_own_command() {
    let ctx = egui::Context::default();
    let start = |id: &str| {
        Signal::Step(StepUpdate {
            id: id.into(),
            doing: format!("Running {id}"),
            done: format!("Ran {id}"),
            ..Default::default()
        })
    };
    let output = |id: &str, text: &str| Signal::ToolDelta {
        id: id.into(),
        text: text.into(),
    };
    let said = vec![
        start("build"),
        start("tests"),
        output("build", "Compiling"),
        output("tests", "3 passed"),
        // The provider leaves out what it already streamed.
        Signal::Step(StepUpdate {
            id: "build".into(),
            result: Some((false, String::new())),
            ..Default::default()
        }),
        output("build", " again"),
    ];
    let p = Provider::Codex;
    let mut s = Session::new(vec![], Route::Single(p));
    assert!(replay(p, said, &mut s, &ctx).end(p, &mut s, &ctx));
    let line = s.history.last().unwrap();
    assert_eq!(line.body, "Turn complete.");
    let work = line.work.as_ref().unwrap();
    let steps = [(false, "Ran build".into()), (true, "Running tests".into())];
    assert_eq!(work.steps, steps);
    assert_eq!(work.details[0].output, "Compiling");
    assert_eq!(work.details[1].output, "3 passed");
}

#[test]
fn background_reports_are_never_lost_or_repeated() {
    let ctx = egui::Context::default();
    let location = crate::locations::Location {
        path: "tax.rs".into(),
        line: 7,
        column: 1,
    };
    let list = vec![(model::Stage::Done, "Check the rates".to_owned())];
    let report = |name: &str, text: &str| {
        Signal::Report(Report {
            name: name.into(),
            text: text.into(),
            ..Default::default()
        })
    };
    let said = vec![
        report("Totals", "Checked."),
        report("Totals", "Checked."),
        report("Totals", "One mismatch."),
        report("Rules", "One mismatch."),
        // The same words again, but now with something to open.
        Signal::Report(Report {
            name: "Rules".into(),
            text: "One mismatch.".into(),
            files: vec!["rules.txt".into()],
            locations: vec![location.clone()],
            ..Default::default()
        }),
        // Failures count even without a word.
        Signal::Report(Report {
            name: "Rules".into(),
            failed: true,
            ..Default::default()
        }),
        // A notification turn can end without a word, or with only a summary.
        Signal::Wake(None),
        Signal::SummaryDelta("Compared both.".into()),
        Signal::Wake(None),
        // One that only kept a list, which the next one has nothing to do with.
        Signal::Todos(list.clone()),
        Signal::Wake(None),
        Signal::Delta("Done.".into()),
        Signal::Wake(None),
    ];
    let p = Provider::Claude;
    let mut s = Session::new(vec![], Route::Single(p));
    let mut job = replay(p, said, &mut s, &ctx);
    let rows: Vec<_> = s
        .history
        .iter()
        .map(|e| (e.author.as_str(), e.body.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Claude · Totals", "Checked."),
            ("Claude · Totals", "One mismatch."),
            ("Claude · Rules", "One mismatch."),
            ("Claude · Rules", "One mismatch."),
            ("Claude · Rules", ""),
            ("Claude · Background", ""),
            ("Claude · Background", ""),
            ("Claude · Background", "Done."),
        ]
    );
    assert_eq!(s.history[3].files, [PathBuf::from("rules.txt")]);
    assert_eq!(s.history[3].locations, [location]);
    assert_eq!(
        s.history[5].work.as_ref().unwrap().summary,
        "Compared both."
    );
    assert_eq!(s.history[6].work.as_ref().unwrap().todos, list);
    assert!(s.history[7].work.is_none());
    job.stop();
    assert!(job.end(p, &mut s, &ctx) && s.paused);
    assert_eq!(s.history.last().unwrap().body, "Stopped.");
}

#[test]
fn a_command_left_running_is_no_work_but_what_the_provider_adds_is() {
    let ctx = egui::Context::default();
    let target = |id: &str, command| {
        Signal::Target(Target {
            id: id.into(),
            run: "1".into(),
            command,
        })
    };
    for p in BOTH {
        let mut s = Session::new(vec![], Route::Single(p));
        let mut job = replay(p, vec![target("server", true)], &mut s, &ctx);
        assert!(job.working());
        let mut works_after = |signal| {
            job.tx.send(Event::Stream(p, signal)).unwrap();
            job.drain(&mut s, &ctx);
            job.working()
        };
        assert!(!works_after(Signal::Detached(None)));
        assert!(works_after(target("agent", false)));
        assert!(!works_after(Signal::Agent {
            id: "agent".into(),
            description: String::new(),
            status: "completed".into(),
        }));
        for reply in [
            Signal::Delta("The agent is done.".into()),
            Signal::SummaryDelta("Reading its report.".into()),
            Signal::ToolDelta {
                id: "tests".into(),
                text: "3 passed".into(),
            },
        ] {
            assert!(works_after(reply));
            assert!(!works_after(Signal::Wake(None)));
        }
    }
}

#[test]
fn a_background_result_leaves_nothing_in_the_foreground_reply() {
    let ctx = egui::Context::default();
    let p = Provider::Claude;
    let said = vec![
        Signal::Step(StepUpdate {
            id: "1".into(),
            doing: "Reading rules.txt".into(),
            ..Default::default()
        }),
        Signal::SummaryDelta("Checking the rules.".into()),
        Signal::Todos(vec![(model::Stage::Done, "Read the rules".into())]),
        Signal::Delta("The rules match.".into()),
        Signal::File("rules.txt".into()),
        Signal::Locations(vec![crate::locations::Location {
            path: "tax.rs".into(),
            line: 7,
            column: 1,
        }]),
        Signal::FollowUp(model::FollowUp {
            title: "Apply them?".into(),
            options: vec![],
        }),
        // Only now does Claude say that this was a background turn.
        Signal::BackgroundResult,
        Signal::Delta("Subtotal is €45.".into()),
    ];
    let mut s = Session::new(vec![], Route::Single(p));
    assert!(replay(p, said, &mut s, &ctx).end(p, &mut s, &ctx));
    let line = s.history.pop().unwrap();
    assert_eq!(line.body, "Subtotal is €45.");
    assert!(line.files.is_empty() && line.locations.is_empty() && line.questions.is_empty());
    let work = line.work.unwrap();
    assert!(work.steps.is_empty() && work.summary.is_empty() && work.todos.is_empty());
}

#[test]
fn a_resumed_codex_thread_is_charged_only_for_the_new_turn() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let p = Provider::Codex;
    let tokens = |input| {
        Some(crate::usage::Tokens {
            input,
            ..Default::default()
        })
    };
    for (thread, charged) in [(None, 500), (Some("codex-thread".to_owned()), 40)] {
        let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
        s.threads[1].id = thread;
        let mut job = f.launch(&mut s, Route::Single(p), "native-stop", &ctx)?;
        // Codex reports the total of the whole thread, not of this process.
        let (total, last) = (tokens(500), tokens(40));
        job.tx
            .send(Event::Stream(p, Signal::CodexUsage { total, last }))?;
        assert!(job.end(p, &mut s, &ctx));
        let charge = &s.ledger.records[0].charges[0];
        assert_eq!(charge.tokens.unwrap().total(), charged);
    }
    Ok(())
}

#[test]
fn background_turns_keep_the_model_price_and_mode_of_their_parent() {
    let ctx = egui::Context::default();
    let p = Provider::Codex;
    let mut s = Session::new(vec![], Route::Single(p));
    let mut job = replay(p, vec![], &mut s, &ctx);
    let meter = &mut job.sides[1].meter;
    (meter.fast, meter.freehand) = (true, true);
    meter.model = "sample".into();
    let count = |input| {
        Some(crate::usage::Tokens {
            input,
            ..Default::default()
        })
    };
    // The second total still includes the first turn.
    for (total, end) in [(100, Signal::Detached(None)), (140, Signal::Wake(None))] {
        let usage = Signal::CodexUsage {
            total: count(total),
            last: count(9),
        };
        for signal in [usage, Signal::Delta("Checked.".into()), end] {
            job.tx.send(Event::Stream(p, signal)).unwrap();
        }
        job.drain(&mut s, &ctx);
    }
    let rows = &s.ledger.records;
    assert_eq!(rows.len(), 2);
    for (row, tokens, background) in [(&rows[0], 100, false), (&rows[1], 40, true)] {
        assert!(row.fast && row.freehand && row.background == background);
        assert_eq!(row.charges[0].model, "sample");
        assert_eq!(row.charges[0].tokens.unwrap().total(), tokens);
    }
    assert!(s.history.len() == 2 && s.history.iter().all(|e| e.freehand));
}

#[test]
fn a_live_process_is_only_reused_with_the_settings_it_started_with() -> Result<()> {
    for p in BOTH {
        let (mut f, ctx, mut s, mut job) = background_fixture(p, "bg-stay")?;
        let i = p as usize;
        f.providers[i].models.push(model::Model {
            id: "sample".into(),
            ..Default::default()
        });
        let same = |change: &dyn Fn(&mut model::Profile), s: &Session| -> Result<bool> {
            let mut task = Pending::plain(s.order.clone(), "Next");
            change(&mut task.order.profiles[i]);
            Ok(job.compatible(&Prepared::from(&task, s, &f.providers)?))
        };
        assert!(same(&|_| (), &s)?);
        assert!(!same(&|o| o.mode = p.modes()[1].0.into(), &s)?);
        assert!(!same(&|o| o.compact = Some(200_000), &s)?);
        assert!(!same(&|o| o.freehand = true, &s)?);
        assert!(!same(&|o| o.model = "sample".into(), &s)?);
        let other = f.root.with_file_name("web");
        fs::create_dir(&other)?;
        let first = s.folders.clone();
        s.folders.push(other);
        assert!(!same(&|_| (), &s)?);
        s.folders = first;
        let task = Pending::plain(s.order.clone(), "Next");
        let shared = Prepared::from(&task, &s, &f.providers)?.with_shared_folders(&[1]);
        assert!(!job.compatible(&shared));
        job.stop();
        assert!(!job.compatible(&Prepared::from(&task, &s, &f.providers)?));
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
    }
    Ok(())
}

#[test]
fn a_prompt_the_provider_never_received_returns_to_the_paused_queue() {
    let ctx = egui::Context::default();
    for p in BOTH {
        let mut s = Session::new(vec![], Route::Single(p));
        let mut job = replay(p, vec![Signal::Detached(None)], &mut s, &ctx);
        let task = Pending::plain(s.order.clone(), "Follow up");
        s.queue.push_back(Pending::plain(s.order.clone(), "Later"));
        // Sent while the provider still had the turn, which then ended.
        s.interrupted = true;
        job.phase = Phase::Resuming(Box::new(task.clone()));
        job.tx.send(Event::Finished(p, None)).unwrap();
        assert!(job.drain(&mut s, &ctx));
        assert!(s.paused && !s.interrupted && s.queue.len() == 2);
        assert_eq!(s.queue[0], task);
        let note = &s.history.last().unwrap().body;
        assert!(note.contains("stopped before receiving the prompt"));
    }
}
