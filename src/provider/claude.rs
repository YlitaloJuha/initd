use super::*;
use crate::usage::{Charge, Tokens};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::HashSet;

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
fn permission(v: &Value, events: &Events, duet: bool) -> Value {
    let request = &v["request"];
    let ok = !duet
        && request["subtype"] == "can_use_tool"
        && events.ask(format!(
            "{}\n{}",
            request["tool_name"].as_str().unwrap_or("Tool"),
            serde_json::to_string_pretty(&request["input"]).unwrap_or_default()
        ));
    let response = if ok {
        json!({"behavior":"allow","updatedInput":request["input"]})
    } else {
        json!({"behavior":"deny","message":"Permission declined"})
    };
    json!({"type":"control_response","response":{"request_id":v["request_id"],"subtype":"success","response":response}})
}
#[derive(Default)]
struct Stream {
    current: String,
    streamed: HashSet<String>,
    wrote: bool,
    usage: Usage,
    model: String,
    calls: std::collections::BTreeMap<String, Charge>,
}
impl Stream {
    fn text(&mut self, s: &str, events: &Events) {
        if !s.is_empty() {
            events.emit(Signal::Delta(s.into()));
            self.wrote = true;
        }
    }
    fn receive(&mut self, v: &Value, events: &Events) -> Result<bool> {
        let sub = v["subtype"].as_str().unwrap_or_default();
        let top = v["parent_tool_use_id"].is_null();
        match v["type"].as_str().unwrap_or_default() {
            "system" => match sub {
                "init" => {
                    if let Some(model) = v["model"].as_str() {
                        self.model = model.into();
                        events.emit(Signal::Model(model.into()));
                    }
                    if let Some(id) = v["session_id"].as_str() {
                        events.emit(Signal::Thread(id.into()));
                    }
                }
                "compact_boundary" => {
                    self.usage.used = v["compact_metadata"]["post_tokens"].as_u64();
                    events.emit(Signal::Usage(self.usage.clone()));
                    self.text("Context compacted.", events);
                }
                "local_command_output" => self.text(v["content"].as_str().unwrap_or(""), events),
                "task_started" | "task_progress" | "task_updated" | "task_notification" => {
                    if let Some(id) = v["task_id"].as_str() {
                        events.emit(Signal::Agent {
                            id: id.into(),
                            description: v["description"]
                                .as_str()
                                .or_else(|| v["summary"].as_str())
                                .unwrap_or_default()
                                .into(),
                            status: v["status"]
                                .as_str()
                                .or_else(|| v["patch"]["status"].as_str())
                                .unwrap_or(if sub == "task_notification" {
                                    "finished"
                                } else {
                                    "running"
                                })
                                .into(),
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
                        self.streamed.insert(self.current.clone());
                        self.text(e["delta"]["text"].as_str().unwrap_or(""), events);
                    }
                    _ => {}
                }
            }
            "user" => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] == "tool_result"
                        && let Some(output) = block["content"].as_str()
                    {
                        let paths = crate::locations::find(output, None);
                        if !paths.is_empty() {
                            events.emit(Signal::Locations(paths));
                        }
                    }
                }
            }
            "assistant" => {
                let msg = &v["message"];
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
                        .sum(),
                    );
                    events.emit(Signal::Usage(self.usage.clone()));
                }
                for part in msg["content"].as_array().into_iter().flatten() {
                    match part["type"].as_str() {
                        Some("text")
                            if top && !self.streamed.contains(msg["id"].as_str().unwrap_or("")) =>
                        {
                            self.text(part["text"].as_str().unwrap_or(""), events)
                        }
                        Some("tool_use") => {
                            let name = part["name"].as_str().unwrap_or("Tool");
                            events.emit(Signal::Activity(name.into()));
                            if matches!(name, "Write" | "Edit" | "MultiEdit" | "NotebookEdit")
                                && let Some(path) = part["input"]["file_path"].as_str()
                            {
                                events.emit(Signal::File(path.into()))
                            }
                            if matches!(name, "Agent" | "Task")
                                && let Some(id) = part["id"].as_str()
                            {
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
            "result" => {
                let mut charges = v["modelUsage"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(model, values)| Charge {
                        model: model.clone(),
                        tokens: Tokens::from_usage(Provider::Claude, values),
                        usd: values["costUSD"].as_f64().filter(|x| *x >= 0.),
                    })
                    .collect::<Vec<_>>();
                if charges.is_empty() || charges.iter().all(|c| c.tokens.is_none()) {
                    let mut tokens = Tokens::from_usage(Provider::Claude, &v["usage"]);
                    if tokens.is_none() && !self.calls.is_empty() {
                        let mut sum = Tokens::default();
                        for t in self.calls.values().filter_map(|c| c.tokens) {
                            sum.add(t);
                        }
                        tokens = Some(sum);
                    }
                    let model = charges
                        .first()
                        .map_or_else(|| self.model.clone(), |c| c.model.clone());
                    charges = vec![Charge {
                        model,
                        tokens,
                        usd: None,
                    }];
                }
                if charges.len() == 1 && charges[0].usd.is_none() {
                    charges[0].usd = v["total_cost_usd"].as_f64().filter(|n| *n >= 0.);
                }
                events.emit(Signal::ClaudeUsage(charges));
                let answer = v["result"].as_str().unwrap_or("");
                if v["is_error"] == true || sub != "success" {
                    bail!(
                        "{}",
                        if !answer.is_empty() {
                            answer.to_string()
                        } else {
                            format!("Claude stopped · {sub} {}", v["errors"])
                        }
                    )
                }
                if !self.wrote {
                    self.text(answer, events);
                }
                self.usage.limit = v["modelUsage"]
                    .as_object()
                    .and_then(|m| m.values().filter_map(|m| m["contextWindow"].as_u64()).max());
                events.emit(Signal::Usage(self.usage.clone()));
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
    pipe.send(&prompt(t)?)?;
    let mut stream = Stream::default();
    let mut deadline = Some(Instant::now() + Duration::from_secs(60));
    loop {
        let v = pipe.next(deadline, || events.stopped())?;
        if v["type"] == "system" && v["subtype"] == "init" {
            deadline = None;
        }
        if v["type"] == "control_request" {
            pipe.send(&permission(&v, events, t.duet))?;
        }
        if stream.receive(&v, events)? {
            pipe.close();
            return Ok(());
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
