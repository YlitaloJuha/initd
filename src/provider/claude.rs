use super::*;
use crate::usage::{Charge, Tokens};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::{HashMap, HashSet, VecDeque};

pub(super) const STREAM: &[&str] = &[
    "--print",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--permission-prompt-tool",
    "stdio",
];

pub(super) fn models(v: &Value) -> Vec<Model> {
    v["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["value"].as_str()?;
            Some(Model {
                id: id.into(),
                name: m["displayName"].as_str().unwrap_or(id).into(),
                efforts: m["supportedEffortLevels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect(),
                fast: (m["supportsFastMode"] == true).then(|| "fastMode".into()),
                default_effort: None,
                auto: m["supportsAutoMode"] == true,
                images: true,
            })
        })
        .collect()
}

fn configure(t: &Turn, cmd: &mut Command) {
    cmd.args(STREAM).arg("--include-partial-messages");
    if t.duet {
        // Restricted CLI file tools with no shell, plugins, hooks or external MCP.
        // On unsupported versions the command must fail rather than retry unrestricted.
        cmd.args([
            "--restricted",
            "--strict-mcp-config",
            "--no-session-persistence",
            "--disable-slash-commands",
            "--tools",
            "Read,Write,Edit,Glob,Grep",
            "--permission-mode",
            "acceptEdits",
        ]);
    } else {
        cmd.args(["--permission-mode", &t.profile.mode]);
        if let Some(id) = &t.resume {
            cmd.args(["--resume", id]);
        }
    }
    for dir in t.folders.iter().skip(1) {
        cmd.arg("--add-dir").arg(dir);
    }
    if !t.profile.model.is_empty() && t.profile.model != "default" {
        cmd.args(["--model", &t.profile.model]);
    }
    if !t.profile.effort.is_empty() {
        cmd.args(["--effort", &t.profile.effort]);
    }
    if let Some(tokens) = t.profile.compact {
        cmd.arg("--autocompact").arg(tokens.to_string());
    }
    cmd.arg("--settings")
        .arg(json!({"fastMode":t.fast.is_some()}).to_string());
}

fn prompt(t: &Turn) -> Result<Value> {
    let mut content = vec![];
    for file in &t.draft.images {
        let data = std::fs::read(file).context("Could not load a queued image")?;
        ensure!(
            data.len() <= 5 * 1024 * 1024 && data.starts_with(b"\x89PNG"),
            "Invalid attachment"
        );
        content.push(json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":STANDARD.encode(data)}}));
    }
    let text = if t.compact { "/compact" } else { &t.draft.text };
    if !text.is_empty() {
        content.push(json!({"type":"text","text":text}));
    }
    let body = if t.draft.images.is_empty() {
        json!(text)
    } else {
        Value::Array(content)
    };
    Ok(
        json!({"type":"user","uuid":uuid::Uuid::new_v4().to_string(),"message":{"role":"user","content":body}}),
    )
}
fn control(t: &Turn, v: &Value, requests: &mut Requests, events: &Events) -> Result<Option<Value>> {
    let request = &v["request"];
    let id = v["request_id"].clone();
    let tool = request["tool_name"].as_str().unwrap_or("Tool");
    let mut input = request["input"].clone();
    let is_question = tool == "AskUserQuestion";
    let questions = if is_question {
        Question::parse(Provider::Claude, &input["questions"])
    } else {
        Some(vec![])
    };
    let detail = if is_question {
        String::new()
    } else {
        format!("{tool}\n{}", serde_json::to_string_pretty(&input)?)
    };
    let action = match tool {
        "AskUserQuestion" => "Send answers",
        "ExitPlanMode" => "Approve plan and exit plan mode",
        _ => "Allow once",
    };
    let tool_id = request["tool_use_id"].clone();
    let elicitation = request["subtype"] == "elicitation";
    let valid = !t.duet
        && t.profile.mode != "dontAsk"
        && request["subtype"] == "can_use_tool"
        && request["tool_name"]
            .as_str()
            .is_some_and(|name| !name.trim().is_empty())
        && input.is_object()
        && questions.is_some();
    let encode = move |reply| {
        let mut response = match reply {
            Reply::Answers(answers) if is_question => {
                let values = answers
                    .into_iter()
                    .map(|(key, picks)| (key, Value::String(picks.join(", "))))
                    .collect::<serde_json::Map<_, _>>();
                input["answers"] = Value::Object(values);
                json!({"behavior":"allow","updatedInput":input})
            }
            Reply::Approve if !is_question => json!({"behavior":"allow","updatedInput":input}),
            _ if elicitation => json!({"action":"cancel"}),
            _ => json!({"behavior":"deny","message":"Request declined"}),
        };
        if tool_id.is_string() && !elicitation {
            response["toolUseID"] = tool_id;
        }
        json!({"type":"control_response","response":{"request_id":id,"subtype":"success","response":response}})
    };
    if !valid {
        return Ok(Some(encode(Reply::Decline)));
    }
    requests.ask(
        events,
        ("", &v["request_id"]),
        detail,
        action,
        questions.unwrap(),
        encode,
    )?;
    Ok(None)
}

fn check_result(v: &Value) -> Result<()> {
    let reason = v["terminal_reason"].as_str().unwrap_or_default();
    match (reason, v["api_error_status"].as_u64()) {
        ("aborted_tools" | "aborted_streaming", _) => bail!("Claude interrupted the turn"),
        (_, Some(401)) => bail!("Claude sign-in expired. Sign in again and check Providers."),
        (_, Some(403)) => bail!("Claude denied access. Check the account and model in Providers."),
        (_, Some(429)) => bail!("Claude reached a usage limit. Check Usage before retrying."),
        (_, Some(529)) => bail!("Claude is busy. Try again later."),
        ("prompt_too_long" | "rapid_refill_breaker", _) => {
            bail!("Claude ran out of context. Try /compact or a new session.")
        }
        ("blocking_limit", _) => {
            bail!("Claude reached a limit. Check Usage and the context meter.")
        }
        ("image_error", _) => bail!("Claude could not process an image."),
        ("budget_exhausted", _) => bail!("Claude exhausted the turn budget."),
        (
            "malformed_tool_use_exhausted"
            | "structured_output_retry_exhausted"
            | "tool_deferred_unavailable"
            | "turn_setup_failed"
            | "model_error",
            _,
        ) => bail!("Claude stopped · {}", reason.replace('_', " ")),
        ("api_error", _) | (_, Some(400..=599)) => {
            let hint = v["result"].as_str().unwrap_or("").to_ascii_lowercase();
            if hint.contains("prompt is too long") || hint.contains("prompt too long") {
                bail!("Claude ran out of context. Try /compact or a new session.")
            }
            bail!("Claude reported an API error. Check Providers and Usage.")
        }
        _ => {}
    }
    if v["is_error"] == true || v["subtype"] != "success" {
        let detail = v["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|s| !s.starts_with("[ede_diagnostic]"))
            .or_else(|| v["result"].as_str().filter(|s| !s.is_empty()))
            .or_else(|| v["subtype"].as_str())
            .unwrap_or("No result");
        bail!("Claude stopped · {}", process::failure_detail(detail))
    }
    Ok(())
}
#[derive(Default)]
pub(super) struct Stream {
    pub(super) prompt: String,
    pub(super) requested_auto: bool,
    started: bool,
    queued: bool,
    current: String,
    parts: HashMap<String, VecDeque<String>>,
    frames: HashSet<String>,
    transcript: Transcript,
    serial: usize,
    tools: HashMap<String, PathBuf>,
    running: HashSet<String>,
    agents: HashMap<String, String>,
    settled: HashSet<String>,
    runs: HashSet<String>,
    resume: Option<String>,
    version: String,
    usage: Usage,
    model: String,
    calls: std::collections::BTreeMap<String, Charge>,
}
impl Stream {
    fn notice(&mut self, s: &str, events: &Events) {
        self.serial += 1;
        let key = format!("notice:{}", self.serial);
        self.transcript.complete(&key, s, events);
    }
    fn matches_result(&self, v: &Value) -> bool {
        if let Some(ids) = v["user_message_uuids"].as_array().filter(|a| !a.is_empty()) {
            return ids.iter().any(|id| id == &self.prompt);
        }
        if let Some(id) = v["user_message_uuid"].as_str() {
            return id == self.prompt;
        }
        !matches!(
            v["origin"]["kind"].as_str(),
            Some("peer" | "task-notification")
        )
    }

    fn background_result(&self, v: &Value) -> bool {
        !self.started
            && !self.queued
            && v["type"] == "result"
            && v["parent_tool_use_id"].is_null()
            && !self.matches_result(v)
    }

    pub(super) fn receive(&mut self, v: &Value, events: &Events) -> Result<bool> {
        let sub = v["subtype"].as_str().unwrap_or_default();
        let top = v["parent_tool_use_id"].is_null();
        if self.background_result(v) {
            // Older streams can identify a background wake only on its
            // result. Discard its provisional text, attachments and counters.
            *self = Self {
                prompt: std::mem::take(&mut self.prompt),
                requested_auto: self.requested_auto,
                resume: self.resume.take(),
                version: std::mem::take(&mut self.version),
                model: std::mem::take(&mut self.model),
                ..Self::default()
            };
            events.emit(Signal::BackgroundResult);
            return Ok(false);
        }
        if self.queued && !self.started && v["type"] != "command_lifecycle" {
            // A peer or a background task can run while our prompt is queued.
            if v["type"] == "result" && top && self.matches_result(v) {
                check_result(v)?;
            }
            return Ok(false);
        }
        match v["type"].as_str().unwrap_or_default() {
            "command_lifecycle" if v["command_uuid"] == self.prompt => match v["state"].as_str() {
                Some("queued") => self.queued = true,
                Some("started") => self.started = true,
                Some("completed") if !self.started => bail!(
                    "Claude did not start this prompt. Check the conversation before retrying."
                ),
                Some("cancelled" | "canceled" | "dropped") => bail!("Claude cancelled the prompt"),
                _ => {}
            },
            "system" => match sub {
                "init" if top => {
                    if self.requested_auto
                        && matches!(v["permissionMode"].as_str(), Some("default" | "manual"))
                    {
                        self.requested_auto = false;
                        events.emit(Signal::Notice(
                            "Claude Auto is unavailable for this turn. Claude will ask before proceeding.".into()
                        ));
                    }
                    self.version = v["claude_code_version"].as_str().unwrap_or_default().into();
                    if let Some(model) = v["model"].as_str() {
                        self.model = model.into();
                        events.emit(Signal::Model(model.into()));
                    }
                    if let Some(id) = v["session_id"].as_str().filter(|id| !id.is_empty()) {
                        ensure!(
                            self.resume.as_deref().is_none_or(|expected| id == expected),
                            "Claude returned a different conversation. Check the original session before retrying."
                        );
                        events.emit(Signal::Thread(id.into()));
                    }
                }
                "compact_boundary" if top => {
                    self.usage.used = v["compact_metadata"]["post_tokens"].as_u64();
                    events.emit(Signal::Usage(self.usage.clone()));
                    self.notice("Context compacted.", events);
                }
                "local_command_output" if top => {
                    self.notice(v["content"].as_str().unwrap_or(""), events)
                }
                "api_retry" if top => {
                    self.transcript.retry(events);
                    self.parts.clear();
                    events.emit(Signal::Activity("Claude is retrying".into()));
                }
                "task_started" | "task_progress" | "task_updated" | "task_notification" => {
                    if let Some(id) = v["task_id"].as_str() {
                        if sub == "task_started" {
                            self.settled.remove(id);
                        } else if self.settled.contains(id) {
                            return Ok(false);
                        }
                        if let Some(call) = v["tool_use_id"].as_str() {
                            self.agents.insert(call.into(), id.into());
                            if self.runs.remove(call) && call != id {
                                events.emit(Signal::AgentMoved(call.into(), id.into()));
                            }
                        }
                        let status = v["status"]
                            .as_str()
                            .or_else(|| v["patch"]["status"].as_str())
                            .unwrap_or(if sub == "task_notification" {
                                "finished"
                            } else {
                                "running"
                            });
                        if sub == "task_notification"
                            || matches!(status, "completed" | "failed" | "stopped" | "cancelled")
                        {
                            self.settled.insert(id.into());
                        }
                        events.emit(Signal::Agent {
                            id: id.into(),
                            description: v["description"]
                                .as_str()
                                .or_else(|| v["summary"].as_str())
                                .unwrap_or_default()
                                .into(),
                            status: status.into(),
                        });
                    }
                }
                "status" | "notification" => {
                    if let Some(s) = v["text"].as_str().or_else(|| v["status"].as_str()) {
                        events.emit(Signal::Activity(s.into()));
                    }
                }
                _ => {}
            },
            "rate_limit_event" => events.emit(Signal::Limits(crate::usage::claude_windows(
                &v["rate_limit_info"],
                chrono::Utc::now().timestamp(),
            ))),
            "stream_event" if top => {
                let e = &v["event"];
                match e["type"].as_str().unwrap_or_default() {
                    "message_start" => {
                        self.current = e["message"]["id"].as_str().unwrap_or("").into()
                    }
                    "content_block_delta" if e["delta"]["type"] == "text_delta" => {
                        let key = format!("{}:{}", self.current, e["index"].as_u64().unwrap_or(0));
                        let parts = self.parts.entry(self.current.clone()).or_default();
                        if parts.back() != Some(&key) {
                            parts.push_back(key.clone());
                        }
                        self.transcript.delta(
                            &key,
                            e["delta"]["text"].as_str().unwrap_or(""),
                            events,
                        );
                    }
                    _ => {}
                }
            }
            "user" => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    if let Some(id) = block["tool_use_id"].as_str() {
                        if top {
                            self.running.remove(id);
                        }
                        let error = block["is_error"] == true;
                        if let Some(file) = self.tools.remove(id)
                            && !error
                        {
                            events.emit(Signal::File(file));
                        }
                        if self.runs.remove(id) && !self.agents.contains_key(id) {
                            events.emit(Signal::Agent {
                                id: id.into(),
                                description: String::new(),
                                status: if error { "failed" } else { "completed" }.into(),
                            });
                        }
                    }
                    if let Some(output) = block["content"].as_str() {
                        let paths = crate::locations::find(output, None);
                        if !paths.is_empty() {
                            events.emit(Signal::Locations(paths));
                        }
                    }
                }
            }
            "assistant" => {
                let msg = &v["message"];
                if let Some(uuid) = v["uuid"].as_str()
                    && !self.frames.insert(uuid.to_owned())
                {
                    return Ok(false);
                }
                if v["error"].is_string() {
                    // The matching result carries the terminal status. Do not
                    // store a raw API error as part of the assistant answer.
                    return Ok(false);
                }
                if top && let Some(model) = msg["model"].as_str().filter(|s| !s.starts_with('<')) {
                    self.model = model.into();
                    events.emit(Signal::Model(self.model.clone()));
                }
                let usage = &msg["usage"];
                if let (Some(id), Some(tokens)) = (
                    msg["id"].as_str(),
                    Tokens::from_usage(Provider::Claude, usage),
                ) {
                    self.calls.insert(
                        id.into(),
                        Charge {
                            model: msg["model"].as_str().unwrap_or(&self.model).into(),
                            tokens: Some(tokens),
                            usd: None,
                        },
                    );
                }
                if top && usage["input_tokens"].is_number() {
                    self.usage.used = Some(
                        [
                            "input_tokens",
                            "cache_read_input_tokens",
                            "cache_creation_input_tokens",
                            "output_tokens",
                        ]
                        .iter()
                        .filter_map(|k| usage[k].as_u64())
                        .fold(0, u64::saturating_add),
                    );
                    events.emit(Signal::Usage(self.usage.clone()));
                }
                for part in msg["content"].as_array().into_iter().flatten() {
                    match part["type"].as_str() {
                        Some("text") if top => {
                            let id = msg["id"].as_str().unwrap_or("");
                            if let Some(key) =
                                self.parts.get_mut(id).and_then(|parts| parts.pop_front())
                            {
                                self.transcript.complete(
                                    &key,
                                    part["text"].as_str().unwrap_or(""),
                                    events,
                                );
                            } else {
                                self.notice(part["text"].as_str().unwrap_or(""), events);
                            }
                        }
                        Some("tool_use") => {
                            if top && let Some(id) = part["id"].as_str() {
                                self.running.insert(id.to_owned());
                            }
                            let name = part["name"].as_str().unwrap_or("Tool");
                            events.emit(Signal::Activity(name.into()));
                            if matches!(name, "Write" | "Edit" | "MultiEdit" | "NotebookEdit")
                                && let Some(id) = part["id"].as_str()
                                && let Some(path) = part["input"]["file_path"]
                                    .as_str()
                                    .or_else(|| part["input"]["notebook_path"].as_str())
                            {
                                self.tools.insert(id.into(), path.into());
                            }
                            if matches!(name, "Agent" | "Task")
                                && let Some(id) = part["id"].as_str()
                                && !self.agents.contains_key(id)
                            {
                                self.runs.insert(id.into());
                                events.emit(Signal::Agent {
                                    id: id.into(),
                                    description: part["input"]["description"]
                                        .as_str()
                                        .unwrap_or(name)
                                        .into(),
                                    status: "running".into(),
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            "result" if top && self.matches_result(v) => {
                let totals = v["modelUsage"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(model, values)| Charge {
                        model: model.clone(),
                        tokens: Tokens::from_usage(Provider::Claude, values),
                        usd: values["costUSD"].as_f64().filter(|x| *x >= 0.),
                    })
                    .collect::<Vec<_>>();
                let restored = self.resume.is_some()
                    && semver::Version::parse(&self.version)
                        .is_ok_and(|ver| ver >= semver::Version::new(2, 1, 280));
                let mut turn = Tokens::from_usage(Provider::Claude, &v["usage"]);
                if turn.is_none() && !self.calls.is_empty() {
                    let mut sum = Tokens::default();
                    for t in self.calls.values().filter_map(|c| c.tokens) {
                        sum.add(t);
                    }
                    turn = Some(sum);
                }
                let models = &v["modelUsage"];
                let name = self.model.trim_end_matches("[1m]").trim_end_matches("[1M]");
                self.usage.limit = models[&self.model]["contextWindow"]
                    .as_u64()
                    .or_else(|| models[name]["contextWindow"].as_u64())
                    .or_else(|| {
                        if totals.len() == 1 {
                            models[&totals[0].model]["contextWindow"].as_u64()
                        } else {
                            None
                        }
                    })
                    .filter(|n| *n > 0);
                events.emit(Signal::ClaudeUsage(crate::usage::ClaudeReport {
                    restored,
                    totals,
                    turn,
                    usd: v["total_cost_usd"].as_f64().filter(|n| *n >= 0.),
                }));
                events.emit(Signal::Usage(self.usage.clone()));
                check_result(v)?;
                if self.transcript.is_empty() {
                    self.notice(v["result"].as_str().unwrap_or(""), events);
                }
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }
}
fn verify_duet(pipe: &mut Pipe, cancelled: impl Fn() -> bool) -> Result<()> {
    let deadline = Some(Instant::now() + Duration::from_secs(30));
    pipe.send(
        &json!({"type":"control_request","request_id":"duet","request":{"subtype":"initialize"}}),
    )?;
    loop {
        let v = pipe.next(deadline, &cancelled)?;
        let response = &v["response"];
        if response["request_id"] == "duet" {
            ensure!(
                response["subtype"] == "success"
                    && response["response"]["current_permission_mode"] == "acceptEdits",
                "Claude did not confirm Duet permissions"
            );
            return Ok(());
        }
    }
}

pub(super) fn run(t: &Turn, mut cmd: Command, events: &Events) -> Result<()> {
    configure(t, &mut cmd);
    let mut pipe = Pipe::spawn(&mut cmd)?;
    if t.duet {
        verify_duet(&mut pipe, || events.stopped())?;
    }
    let message = prompt(t)?;
    let mut stream = Stream {
        prompt: message["uuid"].as_str().unwrap().into(),
        requested_auto: !t.duet && t.profile.mode == "auto",
        resume: t.resume.clone(),
        ..Default::default()
    };
    ensure!(!events.stopped(), "Stopped");
    pipe.send_owned(message)?;
    let mut requests = Requests::default();
    loop {
        let v = match requests.next(&mut pipe, events) {
            Err(_) if events.stopped() => {
                pipe.interrupt(
                    json!({"type":"control_request","request_id":"stop","request":{"subtype":"interrupt"}}),
                    |v| v["type"] == "result" || v["response"]["request_id"] == "stop",
                );
                bail!("Stopped");
            }
            other => other?,
        };
        match v["type"].as_str() {
            Some("control_cancel_request") => {
                requests.withdraw(events, "", Some(&v["request_id"]));
                continue;
            }
            Some("control_request") => {
                if let Some(response) = control(t, &v, &mut requests, events)? {
                    pipe.send_owned(response)?;
                }
                continue;
            }
            _ => {}
        }
        if stream.background_result(&v) {
            requests.withdraw(events, "", None);
            requests.waiting_for_model(true);
        }
        if stream.receive(&v, events)? {
            events.flush();
            pipe.close();
            return Ok(());
        }
        let progress = match v["type"].as_str() {
            Some("system") => {
                matches!(
                    v["subtype"].as_str(),
                    Some("init" | "api_retry" | "compact_boundary")
                ) || (v["subtype"] == "status" && v["status"] == "requesting")
            }
            Some("stream_event" | "user" | "assistant") => true,
            _ => false,
        };
        if progress && v["parent_tool_use_id"].is_null() {
            requests.waiting_for_model(stream.running.is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prompt_size_and_permissions() -> Result<()> {
        let mut t = Turn {
            provider: Provider::Claude,
            exe: "claude".into(),
            folders: vec!["a".into(), "b".into()],
            profile: Profile::new(Provider::Claude),
            fast: None,
            resume: Some("previous".into()),
            draft: Draft {
                text: "user\n".into(),
                ..Default::default()
            },
            compact: false,
            duet: false,
        };
        let wire = prompt(&t)?;
        assert_eq!(wire["message"]["content"], "user\n");
        let bytes = serde_json::to_vec(&wire)?.len() + 1;
        println!("Claude user · {bytes} bytes including newline");
        assert!(bytes < 160);
        for &(mode, _) in Provider::Claude.modes() {
            t.profile.mode = mode.into();
            let mut cmd = cli(&t.exe);
            configure(&t, &mut cmd);
            let args = cmd
                .get_args()
                .map(|arg| arg.to_string_lossy())
                .collect::<Vec<_>>();
            assert!(args.windows(2).any(|s| s == ["--permission-mode", mode]));
            assert!(args.windows(2).any(|s| s == ["--add-dir", "b"]));
            assert!(args.windows(2).any(|s| s == ["--resume", "previous"]));
            assert!(!args.iter().any(|arg| arg.contains("system-prompt")));
        }
        Ok(())
    }
    #[test]
    #[ignore = "Uses installed Claude for a no-prompt restricted-mode handshake"]
    fn installed_duet_handshake() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = [tempfile::tempdir()?, tempfile::tempdir()?];
        let folders = roots
            .iter()
            .map(|d| crate::model::normalise(d.path()))
            .collect::<Result<Vec<_>>>()?;
        let t = Turn {
            provider: Provider::Claude,
            exe: process::locate("claude").context("Claude missing")?,
            folders,
            profile: Profile::new(Provider::Claude),
            fast: None,
            resume: None,
            draft: Draft::default(),
            compact: false,
            duet: true,
        };
        let mut cmd = cli(&t.exe);
        cmd.current_dir(&t.folders[0])
            .env("CLAUDE_CONFIG_DIR", home.path())
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
        configure(&t, &mut cmd);
        let mut pipe = Pipe::spawn(&mut cmd)?;
        verify_duet(&mut pipe, || false)
    }
    #[test]
    fn catalogue_is_per_model() {
        let m = models(
            &json!({"models":[{"value":"opus","supportedEffortLevels":["xhigh","max"],"supportsFastMode":true},{"value":"other"}]}),
        );
        assert_eq!(m[0].efforts, ["xhigh", "max"]);
        assert!(m[0].fast.is_some());
        assert!(m[1].fast.is_none());
        let mut p = Profile::new(Provider::Claude);
        p.model = "other".into();
        p.effort = "max".into();
        assert!(p.check(Provider::Claude, &m, false).is_err());
    }
}
