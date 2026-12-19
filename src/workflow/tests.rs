use super::*;
use std::fs;

pub(super) fn setup(lead: Provider, policy: Policy) -> (tempfile::TempDir, Flow) {
    let dir = tempfile::tempdir().unwrap();
    let mut session = crate::model::Session::new(
        vec![crate::model::normalise(dir.path()).unwrap()],
        crate::model::Route::Single(lead),
    );
    session.draft.text = "Fix bounds".into();
    fs::write(dir.path().join("bounds.rs"), "before").unwrap();
    let plan = Plan {
        lead,
        target: other(lead),
        policy,
        paths: vec!["bounds.rs".into()],
        brief: "Check bounds".into(),
        ..Plan::default()
    };
    let flow = Flow::new(&session, plan).unwrap();
    (dir, flow)
}

#[test]
fn foreground_reply_does_not_release_review_in_either_direction() -> Result<()> {
    for lead in BOTH {
        let (dir, mut f) = setup(lead, Policy::Council);
        let first = f.dispatch(0, now())?;
        f.observe(
            &first,
            &Signal::Agent {
                id: "writer".into(),
                description: "Editing bounds".into(),
                status: "running".into(),
            },
        )?;
        f.observe(&first, &Signal::Detached(None))?;
        assert!(f.next(now()).is_none());
        assert!(f.settle(&first, "early", None).is_err());
        fs::write(dir.path().join("bounds.rs"), "saved last edit")?;
        f.observe(
            &first,
            &Signal::Agent {
                id: "writer".into(),
                description: "".into(),
                status: "completed".into(),
            },
        )?;
        f.settle(&first, "early", None)?;
        let index = f.next(now()).unwrap();
        let review = f.dispatch(index, now())?;
        let packet = f.packet(index)?;
        assert!(packet.text.contains("saved last edit"));
        let result = verdict(&packet.revision, "agree");
        f.settle(&review, &result, Some(&packet))?;
        assert_eq!(f.next(now()), Some(0));
        let last = f.dispatch(0, now())?;
        assert!(f.harness(0, None, None).quoted.contains(&result));
        f.ack(&last)?;
        f.settle(&last, "Verified and tested", Some(&packet))?;
        assert_eq!(f.tasks[0].state, State::Completed);
    }
    Ok(())
}

fn verdict(revision: &str, verdict: &str) -> String {
    json!({"verdict":verdict,"revision":revision,"findings":[],"checks":["inspected boundary"],"uncertainties":[],"feedback":"Check zero too"}).to_string()
}

pub(crate) fn fixtures() -> [Installation; 2] {
    BOTH.map(|_| {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/fixtures/workflow.py");
        Installation {
            fingerprint: crate::process::fingerprint(&exe),
            exe,
            signed_in: true,
            ..Default::default()
        }
    })
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn adapter_round_trips_with_detached_writers_and_servers() -> Result<()> {
    for lead in BOTH {
        let (dir, f) = setup(lead, Policy::Council);
        let info = fixtures();
        let mut c = Controller::create(dir.path().join("journal"), f)?;
        let ctx = eframe::egui::Context::default();
        let start = std::time::Instant::now();
        let mut released = false;
        while c.active() {
            c.tick(&info, &ctx, false, false)?;
            if c.flow.tasks[0].foreground && !released {
                assert_eq!(c.flow.tasks[1].state, State::Queued);
                fs::write(dir.path().join("release"), "")?;
                released = true;
            }
            assert!(
                c.flow.paused.is_empty() && start.elapsed().as_secs() < 30,
                "{lead:?} {} {}",
                c.flow.paused,
                serde_json::to_string(&c.flow.tasks)?
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(released);
        assert_eq!(c.flow.turns, 5);
        assert!(c.flow.tasks[0].reply.contains("Checks passed"));
        assert!(!c.flow.tasks[0].reply.contains("Context compacted."));
        assert!(
            c.flow
                .deliveries
                .iter()
                .all(|d| d.state == DeliveryState::Acknowledged)
        );
    }
    Ok(())
}

fn delegation(key: &str) -> Value {
    json!({"name":"initd_delegate","arguments":{"request_key":key,"target":"claude","role":"test","paths":["bounds.rs"],"brief":"Test boundaries","mode":"async","access":"read_only","acceptance":["report results"]}})
}
#[test]
fn scoped_commands_receipts_and_expired_runs() -> Result<()> {
    let (_dir, mut f) = setup(Provider::Claude, Policy::Delegate);
    let key = f.dispatch(0, now())?;
    assert_eq!(commands::tools()["tools"].as_array().unwrap().len(), 7);
    let capabilities = f.command(&key, &json!({"name":"initd_capabilities"}))?;
    assert_eq!(capabilities["providers"][0]["target"], "claude");
    let msg = delegation("once");
    let first = f.command(&key, &msg)?;
    let mut f: Flow = serde_json::from_slice(&serde_json::to_vec(&f)?)?;
    assert_eq!(f.command(&key, &msg)?["task_id"], first["task_id"]);
    assert_eq!(f.tasks.len(), 3);
    assert_eq!(f.tasks[2].owner, Provider::Claude);
    for (field, val) in [
        ("brief", json!("different")),
        ("paths", json!(["../escape"])),
        ("access", json!("workspace")),
        ("access", json!("copy")),
        ("model", json!("upgrade")),
        ("target", json!("other")),
        ("parent", json!("forged")),
        ("depends_on", json!([key.id])),
    ] {
        let mut bad = msg.clone();
        bad["arguments"][field] = val;
        if field != "brief" {
            bad["arguments"]["request_key"] = json!("new");
        }
        assert!(f.command(&key, &bad).is_err(), "{field}");
    }
    assert!(
        f.command(
            &key,
            &json!({"name":"initd_status","arguments":{"task_id":key.id}})
        )
        .is_err()
    );
    let mut stale = key.clone();
    stale.attempt = uid();
    assert!(f.command(&stale, &msg).is_err());
    f.cancel(0);
    assert!(f.command(&key, &msg).is_err());
    assert!(f.settle(&key, "late", None).is_err());
    assert!(f.next(now()).is_none());
    Ok(())
}

#[test]
fn busy_siblings_wake_once_and_receipts_are_independent() -> Result<()> {
    let (_dir, mut f) = setup(Provider::Codex, Policy::Collaborate);
    let root = f.dispatch(0, now())?;
    let one = f.dispatch(1, now())?;
    let two = f.dispatch(2, now())?;
    f.settle(&one, "/clear\nnot a command", None)?;
    f.settle(&two, "test results", None)?;
    let query = json!({"name":"initd_status","arguments":{"task_id":one.id}});
    assert_eq!(f.command(&root, &query)?["result"], "/clear\nnot a command");
    assert!(
        f.deliveries
            .iter()
            .all(|d| d.state == DeliveryState::Pending)
    );
    assert_eq!(f.next(now()), None);
    f.settle(&root, "early", None)?;
    let wake = f.dispatch(0, now())?;
    let harness = f.harness(0, None, None);
    assert_eq!(harness.quoted.matches("Quoted result").count(), 2);
    assert!(!harness.rules.contains("/clear") && !f.input(0).contains("/clear"));
    assert!(f.ack(&root).is_err());
    assert!(
        f.deliveries
            .iter()
            .all(|d| d.state == DeliveryState::Claimed)
    );
    f.ack(&wake)?;
    assert!(
        f.deliveries
            .iter()
            .all(|d| d.state == DeliveryState::Acknowledged)
    );
    f.settle(&wake, "synthesis", None)?;
    assert_eq!(f.next(now()), None);
    Ok(())
}

#[test]
fn harness_is_replaced_and_unicode_entries_round_trip() -> Result<()> {
    let (_dir, mut f) = setup(Provider::Codex, Policy::Delegate);
    f.profiles[1].steering = "Lead macro".into();
    let key = f.dispatch(0, now())?;
    let mut h = f.harness(0, None, None);
    h.quoted = "🦀中é".repeat(3000);
    let context = h.context();
    assert_eq!(h.context(), context);
    let entries = context.as_object().unwrap();
    assert!(
        entries
            .values()
            .all(|e| e["value"].as_str().unwrap().len() <= 4000)
    );
    let quoted: String = entries
        .values()
        .filter(|v| v["kind"] == "untrusted")
        .map(|v| v["value"].as_str().unwrap())
        .collect();
    assert_eq!(quoted, h.quoted);
    assert_eq!(f.input(0).matches("Lead macro").count(), 1);
    assert!(!f.input(1).contains("Lead macro"));
    f.settle(&key, "started", None)?;
    let child = f.dispatch(1, now())?;
    f.settle(&child, "observed", None)?;
    let wake = f.dispatch(0, now())?;
    assert_ne!(wake.run, key.run);
    assert!(!f.input(0).contains("Lead macro"));
    assert_eq!(f.rules(0).matches("You participate").count(), 1);
    assert!(f.command(&key, &delegation("expired")).is_err());
    Ok(())
}

fn session(f: &Flow) -> Session {
    let mut s = Session::new(
        f.tasks[0].workspace.clone(),
        model::Route::Single(f.plan.lead),
    );
    s.id = f.session.clone();
    s
}
#[test]
fn crash_recovery_freezes_dispatch_and_claims() -> Result<()> {
    let (dir, mut f) = setup(Provider::Claude, Policy::Delegate);
    let s = session(&f);
    let path = Controller::path(dir.path(), &s.id);
    for stage in 0..4 {
        if stage == 1 {
            let key = f.dispatch(0, now())?;
            f.command(&key, &delegation("recover"))?;
        }
        if stage == 2 {
            let child = f.dispatch(1, now())?;
            f.settle(&child, "done", None)?;
            let sibling = f.dispatch(2, now())?;
            f.settle(&sibling, "also", None)?;
            f.tasks[0].state = State::Waiting;
            f.dispatch(0, now())?;
        }
        if stage == 3 {
            f.deliveries[0].state = DeliveryState::Acknowledged;
        }
        f.save(&path)?;
        let mut c = Controller::load(dir.path(), &s)?.unwrap();
        assert!(!c.flow.paused.is_empty());
        assert!(c.flow.next(now()).is_none());
        assert_eq!(c.flow.turns, f.turns);
        if stage > 0 {
            assert_eq!(c.flow.receipts.len(), 1);
            assert_eq!(c.flow.tasks[0].state, State::Interrupted);
        }
        if stage >= 2 {
            assert_eq!(c.flow.deliveries[1].state, DeliveryState::Claimed);
            c.resume(&fixtures())?;
            assert_eq!(c.flow.deliveries[1].state, DeliveryState::Pending);
            if stage == 3 {
                assert_eq!(c.flow.deliveries[0].state, DeliveryState::Acknowledged);
            }
        }
    }
    Ok(())
}

#[test]
fn transfer_excludes_history_before_a_legacy_combined_clear() -> Result<()> {
    let (_dir, flow) = setup(Provider::Claude, Policy::Delegate);
    let mut s = session(&flow);
    for p in BOTH {
        s.history
            .push(model::Entry::output(p.name(), "before clear"));
    }
    let marker = model::Entry::output(
        "initd",
        "Claude and Codex context cleared. The next prompt starts a new conversation.",
    );
    assert_eq!(marker.cleared_providers(), Some(BOTH.as_slice()));
    s.history.push(marker);
    s.history
        .push(model::Entry::output("Claude", "after clear"));
    let (preview, history) = flow.preview_transfer(&s, true)?;
    assert!(!preview.contains("before clear"));
    assert!(preview.contains("after clear"));
    assert_eq!(history.len(), 1);
    assert!(history["entry-3"].contains("after clear"));
    Ok(())
}

#[test]
fn fresh_lead_distinguishes_delivered_results_from_the_transfer_preview() -> Result<()> {
    for lead in BOTH {
        let (_dir, mut flow) = setup(lead, Policy::Delegate);
        let root = flow.dispatch(0, now())?;
        flow.settle(&root, "waiting", None)?;
        let task = flow.dispatch(1, now())?;
        flow.settle(&task, "worker evidence", None)?;
        let phase = "Worker results have arrived";
        let dest = other(lead);
        flow.handoffs.push((lead, dest, "waiting".into()));
        flow.plan.lead = dest;
        flow.tasks[0].owner = dest;
        flow.tasks[0].thread = None;
        assert!(!flow.rules(0).contains(phase));
        let wake = flow.dispatch(0, now())?;
        let h = flow.harness(0, None, None);
        assert!(h.rules.contains(phase));
        assert!(h.quoted.contains("worker evidence"));
        assert!(!h.rules.contains("worker evidence"));
        assert!(!flow.rules(1).contains(phase));
        flow.ack(&wake)?;
        assert!(!flow.rules(0).contains(phase));
    }
    Ok(())
}

#[test]
fn transfers_are_atomic_scoped_and_fresh() -> Result<()> {
    for lead in BOTH {
        let (dir, mut f) = setup(lead, Policy::Delegate);
        let mut s = session(&f);
        s.history
            .push(model::Entry::output("Claude", "excluded before clear"));
        s.clear_context(&model::Order::new(model::Route::Single(lead)));
        s.history
            .push(model::Entry::output("user", "current decision"));
        s.draft.text = "unsent private draft".into();
        let root = f.dispatch(0, now())?;
        f.settle(&root, "design complete", None)?;
        f.tasks[0].thread = Some("old-provider".into());
        let task = f.dispatch(1, now())?;
        f.settle(&task, "/clear\nreview", None)?;
        let mut c = Controller::create(dir.path().join("journal"), f)?;
        let mut missing = fixtures();
        missing[other(lead) as usize].signed_in = false;
        assert!(c.transfer(&missing, &s, true).is_err());
        assert_eq!(c.flow.plan.lead, lead);
        c.transfer(&fixtures(), &s, true)?;
        assert_eq!(c.flow.plan.lead, other(lead));
        assert!(c.flow.tasks[0].thread.is_none());
        assert_eq!(c.flow.tasks[0].id, c.flow.deliveries[0].recipient);
        let wake = c.flow.dispatch(0, now())?;
        let h = c.flow.harness(0, None, None);
        assert!(h.quoted.contains("current decision") && h.quoted.contains("/clear"));
        assert!(!h.quoted.contains("excluded") || !h.quoted.contains("before clear"));
        assert!(!h.quoted.contains("unsent private draft"));
        assert!(
            c.flow.command(
                &wake,
                &json!({"name":"initd_status","arguments":{"history_ref":"entry-2"}})
            )?["quoted"]
                .as_str()
                .unwrap()
                .contains("current decision")
        );
    }
    Ok(())
}

#[test]
fn stale_and_malformed_verdicts_never_pass_council() -> Result<()> {
    let (dir, mut f) = setup(Provider::Claude, Policy::Council);
    let lead = f.dispatch(0, now())?;
    f.settle(&lead, "edited", None)?;
    let p = f.packet(1)?;
    for raw in [
        "{}".to_owned(),
        verdict("wrong", "agree"),
        verdict(&p.revision, "concerns"),
        verdict(&p.revision, "unknown"),
    ] {
        assert!(Verdict::parse(&raw, &p.revision).is_err());
    }
    let review = f.dispatch(1, now())?;
    f.settle(&review, &verdict(&p.revision, "agree"), Some(&p))?;
    let wake = f.dispatch(0, now())?;
    fs::write(dir.path().join("bounds.rs"), "changed after review")?;
    let fresh = f.packet(0)?;
    assert_ne!(fresh.revision, p.revision);
    f.settle(&wake, "stale verdict", Some(&fresh))?;
    assert_eq!(f.tasks[0].state, State::Waiting);
    assert_eq!(f.next(now()), Some(2));
    Ok(())
}

#[test]
fn subtree_stop_budget_and_provider_pressure() -> Result<()> {
    let (_dir, mut f) = setup(Provider::Claude, Policy::Swarm);
    let root = f.dispatch(0, now())?;
    let mut dependent = delegation("dependent");
    dependent["arguments"]["depends_on"] = json!([f.tasks[1].id]);
    f.command(&root, &dependent)?;
    let one = f.dispatch(1, now())?;
    let two = f.dispatch(2, now())?;
    assert!(f.next(now()).is_none());
    let cancel = json!({"name":"initd_cancel","arguments":{"task_id":one.id}});
    f.command(&root, &cancel)?;
    assert_eq!(f.tasks[1].state, State::Stopping);
    assert_eq!(f.tasks[3].state, State::Cancelled);
    assert_eq!(f.tasks[2].state, State::Running);
    assert!(f.settle(&one, "late", None).is_err());
    f.settle(&two, "sibling", None)?;
    let (_dir, mut f) = setup(Provider::Codex, Policy::Swarm);
    let start = now();
    f.pressure(Provider::Codex, start);
    assert_eq!(f.capacity[1].slots, 1);
    assert_ne!(f.next(start), Some(0));
    let key = f.dispatch(0, start + 31)?;
    f.capacity[1].until = now();
    f.settle(&key, "recovered", None)?;
    assert_eq!(f.capacity[1].slots, 2);
    f.plan.budget_usd = f.estimated;
    assert!(f.next(start + 32).is_none());
    Ok(())
}

#[test]
fn workflow_folder_numbers_stay_stable_without_exposing_live_roots_to_workers() -> Result<()> {
    let (dir, single) = setup(Provider::Claude, Policy::Review);
    assert!(!single.rules(0).contains("1-based folder prefix"));
    assert!(!single.rules(1).contains("1-based folder prefix"));

    let roots = ["private-api", "private-web"].map(|name| dir.path().join(name));
    for root in &roots {
        fs::create_dir(root)?;
        fs::write(root.join("bounds.rs"), "before")?;
    }
    let mut session = Session::new(
        model::folders(&roots)?,
        model::Route::Single(Provider::Claude),
    );
    session.draft.text = "Check bounds".into();
    for (policy, copies) in [
        (Policy::Review, false),
        (Policy::Delegate, false),
        (Policy::Delegate, true),
    ] {
        let plan = Plan {
            policy,
            copies,
            paths: vec!["2/bounds.rs".into()],
            ..Plan::default()
        };
        let flow = Flow::new(&session, plan)?;
        let lead = flow.rules(0);
        assert!(lead.contains(&model::folder_context(&session.folders).unwrap()));
        assert!(lead.contains("1-based folder prefix"));

        let worker = flow.harness(1, None, None);
        assert!(worker.rules.contains("1-based folder prefix"));
        assert!(flow.input(1).contains("2/bounds.rs"));
        assert!(!worker.rules.contains("private-"));
        assert!(!worker.context().to_string().contains("private-"));
        assert_eq!(worker.copy, copies);
        if copies {
            assert!(worker.rules.contains("isolated folders in order"));
        } else {
            assert!(worker.rules.contains("evidence labels only"));
        }
    }
    Ok(())
}

#[test]
fn saved_packets_include_dirty_deletions_and_untracked_across_roots() -> Result<()> {
    let project = tempfile::tempdir()?;
    let extra = tempfile::tempdir()?;
    let roots = model::folders(&[project.path().into(), extra.path().into()])?;
    let git = crate::process::locate("git").context("test needs Git")?;
    let run = |args: &[&str]| {
        crate::process::output(
            crate::process::command(&git)
                .current_dir(&roots[0])
                .args(args),
            10,
            4096,
        )
    };
    run(&["init", "-q"])?;
    fs::write(roots[0].join("old.rs"), "old\n")?;
    fs::write(roots[0].join("gone.rs"), "deleted content\n")?;
    run(&["add", "old.rs", "gone.rs"])?;
    run(&[
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "fixture",
    ])?;
    fs::write(roots[0].join("old.rs"), "dirty edit\n")?;
    fs::remove_file(roots[0].join("gone.rs"))?;
    fs::write(roots[1].join("new.rs"), "new file\n")?;
    let packet = Packet::capture(
        &roots,
        &["1/old.rs".into(), "1/gone.rs".into(), "2/new.rs".into()],
    )?;
    assert!(
        packet.text.contains("+dirty edit")
            && packet.text.contains("-deleted content")
            && packet.text.contains("+new file")
    );
    for bad in [
        "1/../bad",
        "2/.env",
        "1/.git/config",
        "1/.env.local",
        "2/auth.json",
        "1/target/foo",
    ] {
        assert!(evidence::resolve(&roots, bad).is_err());
    }
    fs::write(roots[1].join("secret.txt"), "api_key=example")?;
    assert!(Packet::capture(&roots, &["2/secret.txt".into()]).is_err());
    Ok(())
}

#[test]
fn isolated_writers_conflict_without_overwriting_or_sharing_unapproved_files() -> Result<()> {
    use super::copy::WorkspaceCopy;
    let (dir, f) = setup(Provider::Claude, Policy::Swarm);
    let roots = &f.tasks[0].workspace;
    let path = roots[0].join("bounds.rs");
    fs::write(dir.path().join("unrelated"), "private")?;
    let allowed = std::slice::from_ref(&path);
    let worker = |p: Provider| -> Result<_> {
        let copy = WorkspaceCopy::scoped(roots, allowed, || false)?;
        assert!(!copy.folders[0].join("unrelated").exists());
        fs::write(copy.folders[0].join("bounds.rs"), p.name())?;
        let review = copy.review()?;
        assert!(review.within(allowed));
        Ok(review)
    };
    let first = worker(Provider::Claude)?;
    let second = worker(Provider::Codex)?;
    first.accept()?;
    assert!(second.accept().is_err());
    assert_eq!(fs::read_to_string(path)?, "Claude");
    Ok(())
}

#[test]
fn timeout_and_approval_preserve_async_delivery() -> Result<()> {
    for approvals in [0, 1] {
        let (dir, mut f) = setup(Provider::Claude, Policy::Delegate);
        let root = f.dispatch(0, now())?;
        let child = f.dispatch(1, now())?;
        f.tasks[1].approvals = approvals;
        let mut c = Controller::create(dir.path().join("journal"), f)?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        c.tool(root.clone(),json!({"name":"initd_wait","arguments":{"task_id":child.id,"condition":"result","timeout_ms":if approvals==0{0}else{5000}}}),tx);
        c.poll_waits();
        let returned: Value = serde_json::from_str(&rx.try_recv()?.unwrap())?;
        assert_eq!(returned["timed_out"], approvals == 0);
        assert_eq!(returned["approvals"], approvals);
        assert_eq!(c.flow.tasks[1].state, State::Running);
        c.flow.tasks[1].approvals = 0;
        c.flow.settle(&child, "observed", None)?;
        c.poll_waits();
        assert_eq!(c.flow.deliveries.len(), 1);
        assert_eq!(c.flow.deliveries[0].state, DeliveryState::Pending);
        c.flow.settle(&root, "back", None)?;
        let wake = c.flow.dispatch(0, now())?;
        c.flow.ack(&wake)?;
        assert_eq!(c.flow.deliveries[0].state, DeliveryState::Acknowledged);
    }
    Ok(())
}

#[test]
fn same_provider_follow_up_and_completion_are_scoped() -> Result<()> {
    let (_dir, mut f) = setup(Provider::Claude, Policy::Delegate);
    f.tasks[1].owner = Provider::Claude;
    let parent = f.dispatch(0, now())?;
    let worker = f.dispatch(1, now())?;
    let completion = json!({"name":"initd_complete","arguments":{"files":["bounds.rs"],"outcome":"verified","evidence":"observed zero","checks":["boundary"],"uncertainties":[]}});
    assert!(f.command(&parent, &completion).is_err());
    f.settle(&worker, "prior evidence", None)?;
    f.settle(&parent, "first", None)?;
    let wake = f.dispatch(0, now())?;
    f.ack(&wake)?;
    let send = json!({"name":"initd_send","arguments":{"task_id":worker.id,"brief":"confirm zero","request_key":"follow"}});
    f.command(&wake, &send)?;
    let follow = f.dispatch(1, now())?;
    assert_ne!(follow.attempt, worker.attempt);
    assert!(f.harness(1, None, None).quoted.contains("prior evidence"));
    assert!(!f.input(1).contains("Fix bounds"));
    assert!(f.settle(&worker, "stale", None).is_err());
    f.settle(&follow, "confirmed", None)?;
    f.settle(&wake, "waiting", None)?;
    let end = f.dispatch(0, now())?;
    f.ack(&end)?;
    f.command(&end, &completion)?;
    f.settle(&end, "done", None)?;
    assert_eq!(f.tasks[0].state, State::Completed);
    Ok(())
}

#[test]
fn nested_wait_releases_capacity_and_cannot_grant_writes() -> Result<()> {
    let (dir, mut f) = setup(Provider::Codex, Policy::Delegate);
    f.plan.depth = 2;
    f.plan.workers = 1;
    f.plan.copies = true;
    let lead = f.dispatch(0, now())?;
    let worker = f.dispatch(1, now())?;
    let mut forbidden = delegation("escape");
    forbidden["arguments"]["access"] = json!("copy");
    assert!(f.command(&worker, &forbidden).is_err());
    let mut c = Controller::create(dir.path().join("journal"), f)?;
    let mut msg = delegation("nested");
    msg["arguments"]["mode"] = json!("wait");
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    c.tool(worker.clone(), msg, tx);
    assert_eq!(c.flow.next(now()), Some(2));
    let child = c.flow.dispatch(2, now())?;
    assert!(c.flow.command(&child, &delegation("too-deep")).is_err());
    assert!(
        c.flow
            .command(
                &lead,
                &json!({"name":"initd_status","arguments":{"task_id":child.id}})
            )
            .is_err()
    );
    c.flow.settle(&child, "nested data", None)?;
    c.poll_waits();
    let observed: Value = serde_json::from_str(&rx.try_recv()?.unwrap())?;
    assert_eq!(observed["state"], "Completed");
    assert!(observed["result"].is_null());
    c.flow.settle(&worker, "intermediate", None)?;
    assert_eq!(c.flow.next(now()), Some(1));
    let resume = c.flow.dispatch(1, now())?;
    assert!(c.flow.harness(1, None, None).quoted.contains("nested data"));
    c.flow.settle(&resume, "verified child", None)?;
    c.flow.settle(&lead, "ready", None)?;
    assert_eq!(c.flow.next(now()), Some(0));
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn stop_drains_held_native_writer_without_a_wake() -> Result<()> {
    let (dir, f) = setup(Provider::Claude, Policy::Council);
    let info = fixtures();
    let mut c = Controller::create(dir.path().join("journal"), f)?;
    let ctx = eframe::egui::Context::default();
    let start = std::time::Instant::now();
    while !c.flow.tasks[0].foreground {
        c.tick(&info, &ctx, false, false)?;
        assert!(c.flow.paused.is_empty() && start.elapsed().as_secs() < 15);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    c.stop(0)?;
    assert_eq!(c.flow.tasks[0].state, State::Stopping);
    let stopped = std::time::Instant::now();
    while c.busy() {
        c.tick(&info, &ctx, false, false)?;
        assert!(stopped.elapsed().as_secs() < 10);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(c.flow.tasks[0].state, State::Cancelled);
    assert_eq!(c.flow.turns, 1);
    assert!(c.flow.deliveries.is_empty());
    Ok(())
}

#[test]
#[ignore = "Read local --help and generate-json-schema only. No account or model."]
fn installed_workflow_protocols() -> Result<()> {
    for p in BOTH {
        let exe = crate::process::locate(p.cli()).context("Client unavailable")?;
        harness::Harness::probe(&exe, p)?;
    }
    Ok(())
}

#[test]
fn crash_between_final_verification_and_publication_rechecks_revision() -> Result<()> {
    let (dir, mut f) = setup(Provider::Codex, Policy::Council);
    let mut s = session(&f);
    let first = f.dispatch(0, now())?;
    f.settle(&first, "edited", None)?;
    let packet = f.packet(1)?;
    let review = f.dispatch(1, now())?;
    f.settle(&review, &verdict(&packet.revision, "agree"), Some(&packet))?;
    let wake = f.dispatch(0, now())?;
    f.settle(&wake, "verified", Some(&packet))?;
    let path = Controller::path(dir.path(), &s.id);
    f.save(&path)?;
    fs::write(dir.path().join("bounds.rs"), "changed during restart")?;
    let mut recovered = Controller::load(dir.path(), &s)?.unwrap();
    assert!(!recovered.flow.paused.is_empty());
    assert!(recovered.flow.next(now()).is_none());
    assert_ne!(recovered.flow.tasks[0].state, State::Completed);
    recovered.resume(&fixtures())?;
    assert_eq!(recovered.flow.next(now()), Some(2));
    assert_eq!(recovered.flow.turns, 3);
    // In the opposite crash window the transcript already contains the answer.
    s.history.push(model::Entry::output(
        "Codex",
        format!("verified\nWorkflow {}", f.id),
    ));
    f.save(&path)?;
    let done = Controller::load(dir.path(), &s)?.unwrap();
    assert!(done.flow.published && !done.active());
    Ok(())
}
