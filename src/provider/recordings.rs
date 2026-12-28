//! Optional replay of public, recorded T3 frames. Nothing in that checkout
//! is launched. The adapters see only incoming JSON from the selected files.
use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

fn frames(provider: Provider, name: &str) -> Result<Vec<Value>> {
    let path =
        PathBuf::from(std::env::var_os("INITD_T3_SOURCE").context("Missing INITD_T3_SOURCE")?)
            .join("apps/server/testkit/fixtures")
            .join(name)
            .join(format!("{}_transcript.ndjson", provider.cli()));
    let file = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
    file.lines()
        .map(|line| Ok(serde_json::from_str(line)?))
        .collect()
}

#[derive(Default)]
struct Observed {
    body: String,
    requests: usize,
    usage: usize,
    notices: Vec<String>,
    models: Vec<String>,
    agents: BTreeMap<String, String>,
    todos: Vec<Vec<crate::model::Todo>>,
}

impl Observed {
    fn record(&mut self, signal: Signal) {
        match signal {
            Signal::Delta(text) => self.body.push_str(&text),
            Signal::Replace(text) => self.body = text,
            Signal::BackgroundResult => {
                self.body.clear();
                self.agents.clear();
            }
            Signal::Model(name) => self.models.push(name),
            Signal::Notice(notice) => self.notices.push(notice),
            Signal::AgentMoved(old, _) => {
                self.agents.remove(&old);
            }
            Signal::Agent { id, status, .. } => {
                self.agents.insert(id, status);
            }
            Signal::Ask(_) => self.requests += 1,
            Signal::Todos(list) => self.todos.push(list),
            Signal::ClaudeUsage(_) | Signal::CodexUsage { .. } => self.usage += 1,
            _ => {}
        }
    }
}

#[test]
#[ignore = "Reads public T3 Code recordings from INITD_T3_SOURCE"]
fn claude_recordings() -> Result<()> {
    for (name, turns) in [
        ("simple", 1),
        ("multi_turn", 2),
        ("multi_turn_restart", 2),
        ("claude_idle_resume", 2),
        ("subagent", 1),
        ("claude_result_is_error", 2),
        ("claude_compact_after_peer_turn", 2),
        ("claude_background_wake_before_queued_prompt", 4),
        ("claude_background_wake_before_queued_prompt_no_echo", 3),
        ("claude_compact_after_peer_turn_no_echo", 1),
        ("claude_auto_mode", 1),
        ("claude_auto_mode_unavailable", 1),
        ("claude_compact_after_resume_wake", 2),
        ("claude_local_bash_task", 1),
        ("claude_mcp_tool_presentation", 1),
        ("claude_nested_subagent_model", 1),
        ("claude_subagent_resume_after_restart", 2),
        ("queued_turn", 2),
        ("turn_interrupt_restart", 1),
        ("claude_background_task_interrupt", 0),
        ("tool_call_denied_write", 1),
        ("tool_call_read_only", 1),
        ("tool_call_read_only_on_request", 1),
        ("tool_call_workspace_never", 1),
        ("command_output_streaming", 1),
        ("usage_limit", 1),
        ("web_search", 1),
    ] {
        let frames = frames(Provider::Claude, name)?;
        let cancel = AtomicBool::new(false);
        let observed = RefCell::new(Observed::default());
        let record = |event| observed.borrow_mut().record(event);
        let events = Events::new(&record, &cancel);
        let mut active = None;
        let mut finished = 0;
        let mut interrupted = 0;
        let mut stopping = false;
        for row in &frames {
            let frame = &row["frame"];
            if frame["type"] == "query.interrupt" {
                stopping = true;
            }
            if row["type"] == "runtime_exit" && stopping {
                // This recording ends mid-tool without a final result or
                // usage report. A restarted stream must begin cleanly.
                events.flush();
                assert!(
                    active.take().is_some(),
                    "{name} · completed before interrupt"
                );
                assert_eq!(observed.borrow().usage, 0, "{name}");
                interrupted += 1;
                stopping = false;
                continue;
            }
            if frame["type"] == "prompt.offer" {
                assert!(active.is_none(), "{name} · previous prompt did not finish");
                let mut stream = claude::Stream::default();
                stream.requested_auto = name.starts_with("claude_auto_mode");
                stream.prompt = frame["message"]["uuid"].as_str().unwrap_or("").to_string();
                active = Some(stream);
                *observed.borrow_mut() = Observed::default();
                continue;
            }
            if row["type"] != "emit_inbound" {
                continue;
            }
            let Some(s) = &mut active else { continue };
            let result = s.receive(frame, &events);
            if matches!(result, Ok(false)) {
                continue;
            }
            assert_eq!(frame["type"], "result", "{name} · {result:?}");
            assert!(frame["origin"].is_null(), "{name} · settled another prompt");
            events.flush();
            let obs = observed.borrow();
            assert_eq!(obs.usage, 1, "{name}");
            assert_eq!(
                obs.notices.len(),
                usize::from(name == "claude_auto_mode_unavailable"),
                "{name}"
            );
            assert_eq!(result.is_err(), frame["is_error"] == true, "{name}");
            if let Some(text) = frame["result"].as_str().filter(|s| !s.is_empty())
                && result.is_ok()
            {
                assert!(obs.body.ends_with(text), "{name} · incomplete answer");
                assert_eq!(
                    obs.body.matches(text).count(),
                    1,
                    "{name} · duplicated answer"
                );
            }
            assert!(
                !obs.body.contains("PEER_ACK"),
                "{name} · leaked a peer response"
            );
            if name == "subagent" {
                assert_eq!(obs.agents.len(), 2);
                assert!(obs.agents.values().all(|s| s == "completed"));
            }
            finished += 1;
            active = None;
        }
        let unfinished = name.ends_with("_no_echo");
        assert_eq!(active.is_some(), unfinished, "{name}");
        if unfinished {
            // The final result is from a peer. Closing stdout here must
            // fail our pending prompt, with no background answer attached.
            assert!(observed.borrow().body.is_empty(), "{name}");
        }
        assert_eq!(finished, turns, "{name}");
        assert_eq!(
            interrupted,
            usize::from(matches!(
                name,
                "turn_interrupt_restart" | "claude_background_task_interrupt"
            )),
            "{name}"
        );
        println!(
            "Claude · {name} · {finished} turns · {} records",
            frames.len()
        );
    }
    Ok(())
}

// Exercise the actual process boundary and turn handoff, including provider
// notifications between prompts and multiple runs of the same native task.
#[cfg(unix)]
#[test]
#[ignore = "Reads public T3 Code recordings from INITD_T3_SOURCE"]
fn claude_background_recordings() -> Result<()> {
    use crate::{
        engine::{Prepared, tests::Fixture},
        model::{Order, Pending, Route, Session},
    };
    for (name, expected) in [
        ("claude_background_monitor_wake", 2),
        ("claude_background_subagent_after_root", 2),
        ("claude_background_task_after_root", 2),
        ("claude_background_task_wake", 3),
        ("claude_background_subagent_lifecycle", 7),
        ("claude_nested_background_subagent_wake", 2),
    ] {
        let rows = frames(Provider::Claude, name)?;
        let mut batches: Vec<(&Value, Vec<&Value>)> = vec![];
        for row in &rows {
            let frame = &row["frame"];
            if frame["type"] == "prompt.offer" {
                batches.push((&frame["message"]["uuid"], vec![]));
            } else if row["type"] == "emit_inbound"
                && let Some((_, batch)) = batches.last_mut()
            {
                batch.push(frame);
            }
        }
        let f = Fixture::new()?;
        std::fs::write(f.root.join("frames.json"), serde_json::to_vec(&batches)?)?;
        let route = Route::Single(Provider::Claude);
        let mut s = Session::new(vec![f.root.clone()], route);
        let ctx = eframe::egui::Context::default();
        let prompt = "replay-background";
        let mut job = f.launch(&mut s, route, prompt, &ctx)?;
        let mut finished = 0;
        let mut ended = false;
        let deadline = Instant::now() + Duration::from_secs(120);
        for (i, (_, batch)) in batches.iter().enumerate() {
            if i > 0 {
                assert!(job.background() && !s.interrupted && !s.paused, "{name}");
                s.push(Pending {
                    order: Order::new(route),
                    draft: Draft {
                        text: prompt.into(),
                        ..Default::default()
                    },
                })?;
                let pending = s.take_turn().unwrap();
                job.follow_up(Prepared::from(&pending, &s, &f.providers)?, &pending)?;
                job.begin(&mut s);
            }
            for result in batch.iter().filter(|v| v["type"] == "result") {
                let author = if result["origin"].is_null() {
                    "Claude"
                } else {
                    "Claude · Background"
                };
                let text = result["result"]
                    .as_str()
                    .context("Missing recorded response")?;
                finished += 1;
                while s.ledger.records.len() < finished {
                    ensure!(
                        !ended && Instant::now() < deadline,
                        "{name} · stalled at {text} · {:?}",
                        s.history
                    );
                    ended = job.drain(&mut s, &ctx) && !job.background();
                    std::thread::sleep(Duration::from_millis(3));
                }
                assert_eq!(
                    s.history
                        .iter()
                        .filter(|line| line.author == author
                            && line.body.ends_with(text)
                            && !line.failed)
                        .count(),
                    1,
                    "{name} · {text} · {:?}",
                    s.history
                );
            }
        }
        while !ended {
            ensure!(Instant::now() < deadline, "{name} · never settled");
            ended = job.drain(&mut s, &ctx) && !job.background();
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(finished, expected, "{name}");
        assert_eq!(s.ledger.records.len(), expected, "{name}");
        assert!(
            !s.history.iter().any(|e| e.failed),
            "{name} · {:?}",
            s.history
        );
        assert!(
            !s.interrupted && !s.background.contains(&true) && !s.paused,
            "{name}"
        );
        assert!(
            !s.subsessions.is_empty()
                && s.subsessions
                    .iter()
                    .all(|a| !crate::model::agent_active(&a.status)),
            "{name}"
        );
        println!(
            "Claude · {name} · {finished} turns · {} records",
            rows.len()
        );
    }
    Ok(())
}

#[test]
#[ignore = "Reads public T3 Code recordings from INITD_T3_SOURCE"]
#[cfg(unix)]
fn codex_children_with_an_earlier_parent_completion() -> Result<()> {
    use crate::{
        engine::tests::{Fixture, wait_for},
        model::{Route, Session},
    };
    // The originals settle the parent last. Vary only the arrival order of
    // its completion to exercise the same descendants on a retained process.
    for (name, count) in [
        ("subagent", 2),
        ("subagent_v2", 1),
        ("subagent_v2_approval", 1),
        ("subagent_v2_nested", 3),
        ("subagent_v2_nested_approval", 2),
    ] {
        let mut frames: Vec<_> = frames(Provider::Codex, name)?
            .into_iter()
            .filter(|r| r["type"] == "emit_inbound" && r["frame"]["method"].is_string())
            .map(|mut r| r["frame"].take())
            .skip_while(|v| v["method"] != "turn/started")
            .collect();
        let root = &frames[0]["params"]["threadId"];
        let mut expected = BTreeMap::new();
        for frame in &frames {
            let p = &frame["params"];
            if frame["method"] == "item/completed"
                && p["threadId"] != *root
                && p["item"]["type"] == "agentMessage"
            {
                expected.insert(
                    p["threadId"].as_str().unwrap(),
                    p["item"]["text"].as_str().unwrap(),
                );
            }
        }
        let mut messages: Vec<_> = expected.into_values().map(str::to_owned).collect();
        messages.sort();
        assert_eq!(messages.len(), count, "{name}");
        let last = frames
            .iter()
            .position(|v| v["method"] == "turn/completed" && v["params"]["threadId"] == *root)
            .unwrap();
        let end = frames.remove(last);
        let started = frames
            .iter()
            .rposition(|v| v["method"] == "turn/started")
            .unwrap();
        frames.insert(started + 1, end);
        let f = Fixture::new()?;
        std::fs::write(f.root.join("frames.json"), serde_json::to_vec(&frames)?)?;
        let route = Route::Single(Provider::Codex);
        let mut s = Session::new(vec![f.root.clone()], route);
        let ctx = eframe::egui::Context::default();
        let mut job = f.launch(&mut s, route, "replay-codex-children", &ctx)?;
        assert!(
            wait_for(&mut job, &mut s, &ctx, |_| false)? && job.background(),
            "{name}"
        );
        if name.ends_with("_approval") {
            assert!(
                !wait_for(&mut job, &mut s, &ctx, |j| !j.sides[1].requests.is_empty())?,
                "{name}"
            );
            let request = job.sides[1].requests.pop_front().unwrap();
            assert!(request.detail.contains("Subagent"), "{name}");
            request.respond(Reply::Decline);
        }
        assert!(wait_for(&mut job, &mut s, &ctx, |_| false)?);
        assert_eq!(s.subsessions.len(), count, "{name}");
        assert!(
            s.subsessions.iter().all(|a| a.status == "completed"),
            "{name} · {:?}",
            s.subsessions
        );
        let mut reports: Vec<_> = s.history.iter().skip(1).map(|e| e.body.clone()).collect();
        reports.sort();
        assert_eq!(reports, messages, "{name}");
        assert_eq!(s.ledger.records.len(), 1);
        assert!(!s.interrupted && !s.background.contains(&true) && !s.paused);
    }
    Ok(())
}

#[test]
#[ignore = "Reads public T3 Code recordings from INITD_T3_SOURCE"]
fn codex_recordings() -> Result<()> {
    let task = tests::sample_turn(Provider::Codex);
    for (name, turns, prompts) in [
        ("simple", 1, 0),
        ("multi_turn", 2, 0),
        ("queued_turn", 2, 0),
        ("proposed_plan", 1, 0),
        ("plan_questions", 1, 1),
        ("subagent_v2_approval", 1, 1),
        ("subagent_v2_nested_approval", 1, 1),
        ("tool_call_read_only_on_request", 1, 1),
        ("turn_interrupt", 1, 0),
        ("codex_model_reroute", 2, 0),
        ("command_output_streaming", 1, 0),
        ("provider_thread_resume", 2, 0),
        ("subagent", 1, 0),
        ("subagent_continue", 2, 0),
        ("subagent_v2", 1, 0),
        ("subagent_v2_nested", 1, 0),
        ("todo_list", 1, 0),
        ("tool_call_restricted_granular", 1, 1),
        ("tool_call_workspace_never", 1, 0),
        ("turn_interrupt_mid_tool", 1, 0),
        ("web_search", 1, 0),
    ] {
        let frames = frames(Provider::Codex, name)?;
        let observed = RefCell::new(Observed::default());
        let cancel = AtomicBool::new(false);
        let record = |event| observed.borrow_mut().record(event);
        let events = Events::new(&record, &cancel);
        let mut stream = codex::Stream::default();
        let mut queue = Requests::default();
        let mut expected = Vec::new();
        let mut finished = 0;
        for row in &frames {
            if row["type"] != "emit_inbound" {
                continue;
            }
            let v = &row["frame"];
            let Some(method) = v["method"].as_str() else {
                continue;
            };
            let p = &v["params"];
            if method == "turn/started" && stream.root.is_empty() {
                stream.root = p["threadId"].as_str().context("missing thread")?.into();
            }
            if stream.root.is_empty() {
                continue;
            }
            if !v["id"].is_null() {
                let response = stream.respond(&task, v, &events, &mut queue)?;
                assert!(response.is_none(), "{name} · unexpectedly refused {method}");
                continue;
            }
            if method == "item/completed"
                && p["threadId"] == stream.root
                && matches!(p["item"]["type"].as_str(), Some("agentMessage" | "plan"))
                && let Some(s) = p["item"]["text"].as_str().filter(|s| !s.is_empty())
            {
                expected.push(s);
            }
            let result = stream.receive(method, p, &events, &mut queue);
            if matches!(result, Ok(false)) {
                continue;
            }
            assert_eq!(method, "turn/completed", "{name}");
            assert_eq!(p["threadId"], stream.root, "{name}");
            assert_eq!(
                result.is_err(),
                name.starts_with("turn_interrupt"),
                "{name}"
            );
            if result.is_ok() {
                assert_eq!(observed.borrow().body, expected.join("\n\n"), "{name}");
            }
            stream = codex::Stream::default();
            observed.borrow_mut().body.clear();
            expected.clear();
            finished += 1;
        }
        let obs = observed.borrow();
        assert_eq!(finished, turns, "{name}");
        assert_eq!(obs.requests, prompts, "{name}");
        if name == "codex_model_reroute" {
            assert_eq!(obs.models.len(), 1);
            assert_eq!(obs.notices.len(), 1);
        }
        if name == "todo_list" {
            use crate::model::Stage::{Current, Done, Left};
            let stages = |list: &Vec<_>| list.iter().map(|t: &(_, String)| t.0).collect::<Vec<_>>();
            assert_eq!(stages(&obs.todos[0]), [Current, Left, Left]);
            assert_eq!(stages(obs.todos.last().unwrap()), [Done; 3]);
        }
        if name == "subagent_v2_nested_approval" {
            assert_eq!(obs.agents.len(), 2);
        }
        println!(
            "Codex · {name} · {finished} turns · {} records",
            frames.len()
        );
    }
    Ok(())
}

// Additional offline tests for recovery and provider event handling.
mod harness_probe {
    use super::*;
    use serde_json::json;

    fn codex_frames(items: &[(&str, Value)], status: &str, final_items: Value) -> Result<Observed> {
        let observed = RefCell::new(Observed::default());
        let cancel = AtomicBool::new(false);
        let record = |event| observed.borrow_mut().record(event);
        let events = Events::new(&record, &cancel);
        let mut stream = codex::Stream::default();
        stream.root = "thread".into();
        let mut queue = Requests::default();
        let mut send = |method: &str, mut p: Value| {
            p["threadId"] = json!("thread");
            p["turnId"] = json!("t");
            stream.receive(method, &p, &events, &mut queue)
        };
        assert!(!send("turn/started", json!({"turn":{"id":"t"}}))?);
        for (method, p) in items {
            assert!(!send(method, p.clone())?);
        }
        let turn = json!({"id":"t","status":status,"items":final_items});
        let result = send("turn/completed", json!({"turn":turn}));
        if status == "completed" {
            assert!(result?);
        } else {
            assert!(result.is_err());
        }
        events.flush();
        Ok(observed.take())
    }

    fn answer(id: &str, text: &str) -> Value {
        json!({"type":"agentMessage","id":id,"phase":"final_answer","text":text})
    }

    #[test]
    fn the_final_snapshot_can_fill_or_correct_a_completed_message() -> Result<()> {
        for earlier in ["", "Wrong answer", "Final answer"] {
            let items = [
                ("item/completed", json!({"item":answer("a", earlier)})),
                (
                    "item/agentMessage/delta",
                    json!({"itemId":"a","delta":"late"}),
                ),
            ];
            let full = answer("a", "Final answer");
            assert_eq!(
                codex_frames(&items, "completed", json!([full]))?.body,
                "Final answer"
            );
        }
        Ok(())
    }

    #[test]
    fn snapshot_only_messages_follow_turn_order() -> Result<()> {
        let progress =
            json!({"id":"c","type":"agentMessage","phase":"commentary","text":"Checking"});
        let plan = json!({"id":"p","type":"plan","text":"Run the tests"});
        let items = json!([progress, plan, answer("f", "All passed")]);
        let expected = "Checking\n\nRun the tests\n\nAll passed";
        assert_eq!(
            codex_frames(&[], "completed", items.clone())?.body,
            expected
        );

        // The snapshot includes messages already delivered individually.
        let first = [("item/completed", json!({"item":progress}))];
        assert_eq!(
            codex_frames(&first, "completed", items.clone())?.body,
            expected
        );
        let last = [
            ("item/started", json!({"item":answer("f", "")})),
            (
                "item/agentMessage/delta",
                json!({"itemId":"f","delta":"All"}),
            ),
        ];
        assert_eq!(codex_frames(&last, "completed", items)?.body, expected);
        Ok(())
    }

    #[test]
    fn a_late_abandoned_draft_cannot_follow_a_confirmed_answer() -> Result<()> {
        let progress =
            json!({"type":"agentMessage","id":"c","phase":"commentary","text":"Checking"});
        let items = [
            ("item/completed", json!({"item":progress})),
            ("item/started", json!({"item":answer("a", "")})),
            (
                "item/agentMessage/delta",
                json!({"itemId":"a","delta":"First"}),
            ),
            ("item/started", json!({"item":answer("b", "")})),
            (
                "item/agentMessage/delta",
                json!({"itemId":"b","delta":"Other"}),
            ),
        ];
        let full = answer("a", "First answer");
        assert_eq!(
            codex_frames(&items, "completed", json!([full]))?.body,
            "Checking\n\nFirst answer"
        );
        // Without a final snapshot, the last draft is the only answer left.
        assert_eq!(
            codex_frames(&items, "completed", json!([]))?.body,
            "Checking\n\nOther"
        );
        Ok(())
    }

    fn claude_reply(delta: &str, block: Option<&str>, result: &str) -> Result<String> {
        let observed = RefCell::new(Observed::default());
        let cancel = AtomicBool::new(false);
        let record = |event| observed.borrow_mut().record(event);
        let events = Events::new(&record, &cancel);
        let mut stream = claude::Stream::default();
        if !delta.is_empty() {
            let start = json!({"type":"message_start","message":{"id":"m"}});
            let part = json!({"type":"content_block_delta","index":0,
                "delta":{"type":"text_delta","text":delta}});
            for frame in [start, part] {
                assert!(!stream.receive(&json!({"type":"stream_event","event":frame}), &events)?);
            }
            events.flush();
            assert_eq!(observed.borrow().body, delta);
        }
        if let Some(text) = block {
            let message = json!({"id":"m","content":[{"type":"text","text":text}]});
            assert!(!stream.receive(&json!({"type":"assistant","message":message}), &events)?);
        }
        let result = json!({"type":"result","subtype":"success","result":result});
        assert!(stream.receive(&result, &events)?);
        events.flush();
        Ok(observed.take().body)
    }

    #[test]
    fn a_claude_result_can_finish_an_interrupted_text_stream() -> Result<()> {
        assert_eq!(
            claude_reply("Partia", None, "Partial no longer.")?,
            "Partial no longer."
        );
        // Unrelated result text must not replace the assistant's own reply.
        assert_eq!(claude_reply("Done", Some("Done."), "Status")?, "Done.");
        assert_eq!(claude_reply("Partial", None, "")?, "Partial");
        Ok(())
    }

    #[test]
    fn an_empty_assistant_block_cannot_hide_the_claude_result() -> Result<()> {
        for text in ["", "  ", "Complete"] {
            assert_eq!(
                claude_reply("", Some(text), "Complete")?,
                "Complete",
                "{text:?}"
            );
            assert_eq!(
                claude_reply(text, Some(text), "Complete")?,
                "Complete",
                "{text:?}"
            );
        }
        Ok(())
    }

    fn codex_case(status: &str, notice: bool) -> Result<Observed> {
        let mut frames = vec![];
        // The run id names the hook, which fires again for a steered message.
        for text in ["Check configuration", "Check configuration", "Use dry run"] {
            frames.push((
                "hook/completed",
                json!({"run":{"id":"user-prompt-submit:0:/w/.codex/hooks.json","eventName":"userPromptSubmit",
                "status":"completed","entries":[{"kind":"warning","text":format!("\u{1b}[33m{text}\u{1b}[0m")}]}}),
            ));
        }
        frames.push((
            "item/completed",
            json!({"item":{"type":"agentMessage","id":"c",
            "phase":"commentary","text":"Checking"}}),
        ));
        for (id, delta) in [("a", "Draft A"), ("b", "Draft B")] {
            frames.push(("item/started", json!({"item":answer(id, "")})));
            frames.push((
                "item/agentMessage/delta",
                json!({"itemId":id,"delta":delta}),
            ));
            if notice {
                frames.push((
                    "error",
                    json!({"willRetry":true,"error":{"message":"Reconnecting"}}),
                ));
            }
        }
        let mut items = vec![];
        if status == "completed" {
            let item = answer("f", "Final");
            // Some servers name the final message only when the turn ends.
            if notice {
                frames.push(("item/completed", json!({"item":item})));
            }
            items.push(item);
        }
        codex_frames(&frames, status, Value::Array(items))
    }

    #[test]
    fn explicit_retry_control() -> Result<()> {
        assert_eq!(codex_case("completed", true)?.body, "Checking\n\nFinal");
        Ok(())
    }

    #[test]
    fn silent_retry_success() -> Result<()> {
        assert_eq!(codex_case("completed", false)?.body, "Checking\n\nFinal");
        Ok(())
    }

    #[test]
    fn silent_retry_failure() -> Result<()> {
        assert_eq!(codex_case("failed", false)?.body, "Checking\n\nDraft B");
        Ok(())
    }

    #[test]
    fn each_hook_warning_is_visible_once() -> Result<()> {
        let notices = codex_case("completed", true)?.notices;
        assert_eq!(
            notices,
            [
                "Codex hook warning · Check configuration",
                "Codex hook warning · Use dry run"
            ]
        );
        Ok(())
    }

    #[test]
    fn session_model_fallback_is_visible() -> Result<()> {
        let observed = RefCell::new(Observed::default());
        let cancel = AtomicBool::new(false);
        let record = |event| observed.borrow_mut().record(event);
        let events = Events::new(&record, &cancel);
        let mut stream = claude::Stream::default();
        stream.receive(
            &json!({"type":"system","subtype":"init","session_id":"s","model":"original"}),
            &events,
        )?;
        for (scope, session) in [("local", "s"), ("session", "other")] {
            stream.receive(&json!({"type":"system","subtype":"model_refusal_fallback",
                "scope":scope,"session_id":session,"original_model":"original","fallback_model":"unrelated"}),&events)?;
        }
        assert_eq!(observed.borrow().models, ["original"]);
        assert!(observed.borrow().notices.is_empty());
        stream.receive(&json!({"type":"system","subtype":"model_refusal_fallback",
            "scope":"session","direction":"retry","trigger":"refusal","session_id":"s",
            "original_model":"original","fallback_model":"replacement","content":"Switched to replacement"}), &events)?;
        events.flush();
        let o = observed.take();
        assert_eq!(o.models, ["original", "replacement"]);
        assert_eq!(
            o.notices,
            ["Claude switched from original to replacement for this session."]
        );
        Ok(())
    }
}
