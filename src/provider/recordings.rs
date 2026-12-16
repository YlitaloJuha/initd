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
        ("tool_call_denied_write", 1),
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
        for row in &frames {
            let frame = &row["frame"];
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
        println!(
            "Claude · {name} · {finished} turns · {} records",
            frames.len()
        );
    }
    Ok(())
}

#[test]
#[ignore = "Reads public T3 Code recordings from INITD_T3_SOURCE"]
fn codex_recordings() -> Result<()> {
    let task = Turn {
        provider: Provider::Codex,
        exe: PathBuf::new(),
        folders: vec![],
        profile: Profile::new(Provider::Codex),
        fast: None,
        resume: None,
        compact: false,
        draft: Draft::default(),
        duet: false,
    };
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
                let response = stream.respond(&task, v, &stream.root, &events, &mut queue)?;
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
