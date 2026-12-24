//! Replay both transports through the real job and disk checkpoint, offline.
use super::*;
use crate::{engine::Job, model::Route, store::Store};
use std::cell::RefCell;

#[test]
fn public_summaries_and_full_results_survive_restart() -> Result<()> {
    for provider in crate::model::BOTH {
        let dir = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(dir.path().into())?;
        let expected = format!(
            "  start\n{}middle💬{}end  \r\n",
            "a".repeat(9000),
            "b".repeat(9000)
        );
        let signals = RefCell::new(Vec::new());
        let record = |event| signals.borrow_mut().push((provider, event));
        let cancel = AtomicBool::new(false);
        let events = Events::new(&record, &cancel);
        match provider {
            Provider::Codex => {
                let mut stream = codex::Stream::default();
                stream.root = "thread".into();
                let mut queue = Requests::default();
                let mut emit = |method: &str, mut body: Value| {
                    body["threadId"] = json!("thread");
                    body["turnId"] = json!("turn");
                    stream.receive(method, &body, &events, &mut queue)
                };
                emit("turn/started", json!({}))?;
                emit(
                    "item/reasoning/textDelta",
                    json!({"itemId":"think","delta":"excluded"}),
                )?;
                emit(
                    "item/reasoning/summaryTextDelta",
                    json!({"itemId":"think","summaryIndex":0,"delta":"draft"}),
                )?;
                emit(
                    "item/completed",
                    json!({"item":{"type":"reasoning","id":"think","summary":["Reviewed the tests.","Checked the result."],"content":["excluded"]}}),
                )?;
                emit(
                    "item/started",
                    json!({"item":{"type":"commandExecution","id":"step","command":"cargo test"}}),
                )?;
                emit(
                    "item/commandExecution/outputDelta",
                    json!({"itemId":"step","delta":&expected[..50]}),
                )?;
                emit(
                    "item/commandExecution/outputDelta",
                    json!({"itemId":"step","delta":&expected[50..]}),
                )?;
                let item = json!({"type":"commandExecution","id":"step","command":"cargo test","status":"failed","exitCode":1,"aggregatedOutput":"short"});
                emit("item/completed", json!({"item":item}))?;
                assert!(emit(
                    "turn/completed",
                    json!({"turn":{"status":"completed","items":[item,{"type":"agentMessage","id":"final","text":"Answer"}]}})
                )?);
            }
            Provider::Claude => {
                let mut stream = claude::Stream::default();
                for frame in [
                    json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"lost"}}}),
                    json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"abandoned"}}}),
                    json!({"type":"system","subtype":"api_retry"}),
                    json!({"type":"stream_event","event":{"type":"message_start","message":{"id":"m"}}}),
                    json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"draft"}}}),
                    json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"excluded"}}}),
                    json!({"type":"assistant","parent_tool_use_id":"other","message":{"content":[{"type":"thinking","thinking":"excluded"}]}}),
                    json!({"type":"assistant","uuid":"one","message":{"id":"m","content":[
                        {"type":"redacted_thinking","data":"excluded"},
                        {"type":"thinking","thinking":"Reviewed the tests.","signature":"excluded"},
                        {"type":"thinking","thinking":"Checked the result."},
                        {"type":"tool_use","id":"step","name":"Bash","input":{"command":"cargo test"}}]}}),
                    json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"step","is_error":true,
                        "content":[{"type":"text","text":expected},{"type":"image","data":"excluded"}]}]}}),
                    json!({"type":"assistant","uuid":"two","message":{"id":"n","content":[{"type":"text","text":"Answer"}]}}),
                    json!({"type":"assistant","uuid":"two","message":{"id":"n","content":[{"type":"text","text":"Answer"}]}}),
                ] {
                    stream.receive(&frame, &events)?;
                }
            }
        }
        events.flush();
        assert!(!format!("{signals:?}").contains("excluded"));
        let ctx = eframe::egui::Context::default();
        let s = desk.session_mut();
        let mut job = Job::replay(
            Route::Single(provider),
            signals.into_inner(),
            Duration::from_secs(8),
            s,
            &ctx,
        );
        let live = &job.sides[provider as usize];
        assert_eq!(live.answer, "Answer");
        assert_eq!(live.summary, "Reviewed the tests.\n\nChecked the result.");
        assert_eq!(live.steps[0].output, expected);
        assert!(job.end(provider, s, &ctx));
        store.save(&mut desk)?;
        store.save(&mut desk)?;
        drop(store);
        let (store, desk) = Store::open(dir.path().into())?;
        let entry = desk.session().history.last().unwrap();
        assert_eq!(entry.body, "Answer");
        let work = entry.work.as_ref().unwrap();
        assert_eq!(work.summary, "Reviewed the tests.\n\nChecked the result.");
        assert_eq!(work.steps.len(), 1);
        assert!(work.steps[0].0);
        let detail = &work.details[0];
        assert_eq!(detail.input, "cargo test");
        assert!(detail.output.is_empty());
        let key = detail.output_file.as_deref().unwrap();
        assert_eq!(Store::tool_output(&store.dir, key)?, expected);
        assert!(Store::tool_output(&store.dir, "../sessions.json").is_err());
    }
    Ok(())
}

#[test]
fn retries_remove_provisional_summaries_and_mcp_results_keep_text() -> Result<()> {
    let events = RefCell::new(Vec::new());
    let record = |event| events.borrow_mut().push(event);
    let cancel = AtomicBool::new(false);
    let sink = Events::new(&record, &cancel);
    let mut stream = codex::Stream::default();
    stream.root = "t".into();
    let mut queue = Requests::default();
    for (name, mut params) in [
        ("turn/started", json!({})),
        (
            "item/reasoning/summaryTextDelta",
            json!({"itemId":"a","delta":"retrying"}),
        ),
        ("error", json!({"willRetry":true})),
        (
            "item/completed",
            json!({"item":{"type":"mcpToolCall","id":"b","tool":"read","result":{"content":[{"type":"text","text":"one"},{"type":"text","text":"two"}],"structuredContent":{"code":3}}}}),
        ),
    ] {
        params["threadId"] = json!("t");
        params["turnId"] = json!("1");
        stream.receive(name, &params, &sink, &mut queue)?;
    }
    let frames = events.into_inner();
    assert!(
        frames
            .iter()
            .any(|e| matches!(e, Signal::SummaryReplace(t) if t.is_empty()))
    );
    assert!(frames.iter().any(
        |e| matches!(e, Signal::Step(s) if s.result.as_ref().unwrap().1 == "one\ntwo\n{\"code\":3}")
    ));
    Ok(())
}

#[test]
fn late_terminal_output_stays_with_its_background_report() -> Result<()> {
    for (status, code) in [("completed", 0), ("failed", 2)] {
        let events = RefCell::new(Vec::new());
        let record = |event| events.borrow_mut().push((Provider::Codex, event));
        let cancel = AtomicBool::new(false);
        let sink = Events::new(&record, &cancel);
        let mut stream = codex::Stream::default();
        stream.root = "root".into();
        let mut queue = Requests::default();
        let mut emit = |method: &str, mut params: Value| {
            params["threadId"] = json!("root");
            params["turnId"] = json!("one");
            stream.receive(method, &params, &sink, &mut queue)
        };
        emit("turn/started", json!({}))?;
        emit(
            "item/started",
            json!({"item":{"type":"commandExecution","id":"cmd","command":"test"}}),
        )?;
        emit("turn/completed", json!({"turn":{"status":"completed"}}))?;
        emit(
            "item/completed",
            json!({"item":{"type":"commandExecution","id":"cmd","command":"test","aggregatedOutput":"late output","exitCode":code,"status":status}}),
        )?;
        let ctx = eframe::egui::Context::default();
        let mut desk = crate::store::Desk::default();
        let job = Job::replay(
            Route::Single(Provider::Codex),
            events.into_inner(),
            Duration::ZERO,
            desk.session_mut(),
            &ctx,
        );
        let entry = desk.session().history.last().unwrap();
        let work = entry.work.as_ref().unwrap();
        assert_eq!(work.details[0].output, "late output");
        assert_eq!(entry.body, format!("Background terminal {status}."));
        assert_eq!((entry.failed, work.steps[0].0), (code != 0, code != 0));
        assert!(
            job.sides[Provider::Codex as usize].steps[0]
                .output
                .is_empty()
        );
    }
    Ok(())
}

#[test]
fn an_unfinished_claude_turn_keeps_the_context_meter() -> Result<()> {
    let known = crate::model::Usage {
        used: Some(60_000),
        limit: Some(200_000),
    };
    // Every turn starts a new process. Only its result names the window. A
    // refused request and Claude Code's own messages measure nothing.
    for (frame, used) in [
        (
            json!({"type":"assistant","local_command_source":"Not enough messages to compact.",
                "message":{"id":"local","model":"<synthetic>","content":[{"type":"text",
                "text":"Not enough messages to compact."}],"usage":{"input_tokens":0,
                "cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":0}}}),
            60_000,
        ),
        (
            json!({"type":"assistant","message":{"id":"m","model":"claude","content":[],
                "usage":{"input_tokens":2,"cache_read_input_tokens":60_998}}}),
            61_000,
        ),
        (
            json!({"type":"system","subtype":"compact_boundary",
                "compact_metadata":{"pre_tokens":60_000,"post_tokens":9_000}}),
            9_000,
        ),
        (
            json!({"type":"result","subtype":"success","is_error":true,"api_error_status":429,
                "terminal_reason":"api_error","usage":{"input_tokens":0},"modelUsage":{}}),
            60_000,
        ),
    ] {
        let signals = RefCell::new(vec![]);
        let record = |signal| signals.borrow_mut().push((Provider::Claude, signal));
        let cancel = AtomicBool::new(false);
        let events = Events::new(&record, &cancel);
        let _ = claude::Stream::default().receive(&frame, &events);
        let route = Route::Single(Provider::Claude);
        let mut s = crate::model::Session::new(vec![], route);
        s.threads[0].usage = known.clone();
        let ctx = eframe::egui::Context::default();
        Job::replay(route, signals.take(), Duration::ZERO, &mut s, &ctx);
        let usage = &s.threads[0].usage;
        assert_eq!((usage.used, usage.limit), (Some(used), known.limit));
    }
    Ok(())
}

#[test]
fn a_command_orphaned_by_an_earlier_process_keeps_its_name() -> Result<()> {
    let signals = RefCell::new(vec![]);
    let record = |signal| signals.borrow_mut().push((Provider::Claude, signal));
    let cancel = AtomicBool::new(false);
    // Claude Code reports it on the next resume, without the description.
    claude::Stream::default().receive(
        &json!({"type":"system","subtype":"task_notification","task_id":"b6hcbdfjd",
            "tool_use_id":"toolu_1","status":"stopped","output_file":"",
            "summary":"Orphaned by a previous Claude Code process exit and reported in an aggregate summary."}),
        &Events::new(&record, &cancel),
    )?;
    let route = Route::Single(Provider::Claude);
    let mut s = crate::model::Session::new(vec![], route);
    s.subsessions.push_back(crate::model::Subsession {
        provider: Provider::Claude,
        id: "b6hcbdfjd".into(),
        description: "Run dev server".into(),
        status: "disconnected".into(),
    });
    let ctx = eframe::egui::Context::default();
    let mut job = Job::replay(route, signals.take(), Duration::ZERO, &mut s, &ctx);
    assert!(job.end(Provider::Claude, &mut s, &ctx));
    assert_eq!(s.subsessions.len(), 1);
    assert_eq!(s.subsessions[0].status, "stopped");
    assert_eq!(s.subsessions[0].description, "Run dev server");
    Ok(())
}

#[test]
fn a_claude_command_without_a_reply_shows_what_it_said() -> Result<()> {
    // The result of a local command is an empty success either way.
    for (mut said, shown) in [
        (
            json!({"subtype":"status","status":null,"compact_result":"failed",
                "compact_error":"Not enough messages to compact."}),
            "Context was not compacted. Not enough messages to compact.",
        ),
        (
            json!({"subtype":"local_command_output","content":"3 files changed"}),
            "3 files changed",
        ),
    ] {
        let signals = RefCell::new(vec![]);
        let record = |signal| signals.borrow_mut().push((Provider::Claude, signal));
        let cancel = AtomicBool::new(false);
        let events = Events::new(&record, &cancel);
        let mut stream = claude::Stream::default();
        said["type"] = json!("system");
        for frame in [
            json!({"type":"system","subtype":"status","status":"working"}),
            said,
            json!({"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"",
                "local_command":"compact"}),
        ] {
            stream.receive(&frame, &events)?;
        }
        let route = Route::Single(Provider::Claude);
        let mut s = crate::model::Session::new(vec![], route);
        let ctx = eframe::egui::Context::default();
        let mut job = Job::replay(route, signals.take(), Duration::ZERO, &mut s, &ctx);
        assert!(job.end(Provider::Claude, &mut s, &ctx));
        assert_eq!(s.history[0].body, shown);
    }
    Ok(())
}
