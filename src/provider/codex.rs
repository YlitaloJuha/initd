use super::*;
use std::collections::{HashMap, HashSet};
pub(super) const SERVER: &[&str] = &["app-server", "--listen", "stdio://"];

pub(super) fn models(v: &Value) -> Vec<Model> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["hidden"] != true)
        .filter_map(|m| {
            let id = m["model"].as_str()?;
            let tiers = m["serviceTiers"].as_array();
            let fast = tiers
                .into_iter()
                .flatten()
                .find(|t| {
                    t["id"] == "priority"
                        || t["id"] == "fast"
                        || t["name"]
                            .as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case("fast"))
                })
                .and_then(|t| t["id"].as_str())
                .or_else(|| {
                    m["additionalSpeedTiers"]
                        .as_array()?
                        .iter()
                        .filter_map(Value::as_str)
                        .find(|s| matches!(*s, "priority" | "fast"))
                });
            Some(Model {
                id: id.into(),
                name: m["displayName"].as_str().unwrap_or(id).into(),
                efforts: m["supportedReasoningEfforts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|i| i["reasoningEffort"].as_str().map(str::to_owned))
                    .collect(),
                fast: fast.map(str::to_owned),
                auto: false,
                images: m["inputModalities"]
                    .as_array()
                    .is_none_or(|a| a.iter().any(|v| v == "image")),
            })
        })
        .collect()
}
pub(super) fn request(id: u8, method: &str, params: Value) -> Value {
    json!({"id":id,"method":method,"params":params})
}
pub(super) fn init() -> Value {
    request(
        1,
        "initialize",
        json!({"clientInfo":{"name":"initd","version":env!("CARGO_PKG_VERSION"),"title":"initd"}}),
    )
}
pub fn limits(exe: &Path) -> Result<Vec<crate::usage::Window>> {
    let dir = tempfile::tempdir()?;
    let mut pipe = Pipe::spawn(cli(exe).current_dir(dir.path()).args(SERVER))?;
    let deadline = Some(Instant::now() + Duration::from_secs(30));
    pipe.send(&init())?;
    loop {
        let v = pipe.next(deadline, || false)?;
        if let Some(msg) = v["error"]["message"].as_str() {
            bail!("{msg}")
        }
        match v["id"].as_u64() {
            Some(1) => {
                pipe.send(&json!({"method":"initialized"}))?;
                pipe.send(&request(2, "account/rateLimits/read", json!({})))?;
            }
            Some(2) => {
                let result = &v["result"];
                let now = chrono::Utc::now().timestamp();
                let mut windows = vec![];
                if let Some(map) = result["rateLimitsByLimitId"].as_object() {
                    for snapshot in map.values() {
                        crate::usage::merge_windows(
                            &mut windows,
                            crate::usage::codex_windows(snapshot, now),
                        );
                    }
                }
                if windows.is_empty() {
                    windows = crate::usage::codex_windows(&result["rateLimits"], now);
                }
                ensure!(
                    !windows.is_empty(),
                    "Codex returned no subscription windows"
                );
                return Ok(windows);
            }
            _ => {}
        }
    }
}

fn policy(t: &Turn) -> (&'static str, &str) {
    if t.duet {
        return ("workspace-write", "never");
    }
    match t.profile.mode.as_str() {
        "read-only" => ("read-only", "never"),
        "danger-full-access" => ("danger-full-access", "never"),
        other => ("workspace-write", other),
    }
}
fn thread(t: &Turn, config: &Value) -> Value {
    let (sandbox, approval) = policy(t);
    let mut params = json!({"cwd":t.folders[0],"modelProvider":"openai","approvalPolicy":approval,"approvalsReviewer":"user","sandbox":sandbox});
    if !t.profile.model.is_empty() {
        params["model"] = json!(t.profile.model);
    }
    params["serviceTier"] = json!(t.fast);
    if let Some(tokens) = t.profile.compact {
        params["config"]["model_auto_compact_token_limit"] = json!(tokens);
    }
    if sandbox == "workspace-write" {
        params["config"]["sandbox_workspace_write"] = json!({"writable_roots":t.folders[1..],"exclude_slash_tmp":true,"exclude_tmpdir_env_var":true,"network_access":false});
    }
    if t.duet {
        params["ephemeral"] = json!(true);
        params["config"]["notify"] = json!([]);
        if let Some(servers) = config["mcp_servers"].as_object() {
            for name in servers.keys() {
                params["config"]["mcp_servers"][name]["enabled"] = json!(false);
            }
        }
    }
    if let Some(id) = &t.resume {
        params["threadId"] = json!(id);
        params["excludeTurns"] = json!(true);
        request(3, "thread/resume", params)
    } else {
        request(3, "thread/start", params)
    }
}
fn start(t: &Turn, id: &str) -> Value {
    if t.compact {
        return request(4, "thread/compact/start", json!({"threadId":id}));
    }
    let mut input: Vec<_> = t
        .draft
        .images
        .iter()
        .map(|p| json!({"type":"localImage","path":p}))
        .collect();
    if !t.draft.text.is_empty() {
        input.push(json!({"type":"text","text":t.draft.text}));
    }
    let (sandbox, approval) = policy(t);
    let policy = match sandbox {
        "read-only" => json!({"type":"readOnly","networkAccess":false}),
        "danger-full-access" => json!({"type":"dangerFullAccess"}),
        _ => {
            json!({"type":"workspaceWrite","writableRoots":t.folders[1..],"networkAccess":false,"excludeTmpdirEnvVar":true,"excludeSlashTmp":true})
        }
    };
    let mut params = json!({"threadId":id,"input":input,"approvalPolicy":approval,"approvalsReviewer":"user","sandboxPolicy":policy,"serviceTierForTurn":t.fast.as_deref().unwrap_or("default")});
    if !t.profile.effort.is_empty() {
        params["effort"] = json!(t.profile.effort);
    }
    if !t.profile.model.is_empty() {
        params["model"] = json!(t.profile.model);
    }
    request(4, "turn/start", params)
}
fn verify_duet(t: &Turn, result: &Value) -> Result<()> {
    let sb = &result["sandbox"];
    ensure!(
        result["approvalPolicy"] == "never"
            && sb["type"] == "workspaceWrite"
            && sb["networkAccess"] == false
            && sb["excludeSlashTmp"] == true
            && sb["excludeTmpdirEnvVar"] == true,
        "Codex did not confirm Duet limits"
    );
    let cwd = result["cwd"]
        .as_str()
        .context("Codex did not confirm its working folder")?;
    ensure!(
        crate::model::normalise(Path::new(cwd))? == t.folders[0],
        "Codex changed the Duet working folder"
    );
    let mut confirmed = HashSet::new();
    for root in sb["writableRoots"]
        .as_array()
        .context("Missing sandbox roots")?
    {
        let dir = crate::model::normalise(Path::new(root.as_str().context("Invalid root")?))?;
        ensure!(
            t.folders.contains(&dir),
            "Codex requested an extra writable folder"
        );
        confirmed.insert(dir);
    }
    ensure!(
        t.folders.iter().skip(1).all(|d| confirmed.contains(d)),
        "Codex did not confirm all Duet folders"
    );
    Ok(())
}
fn respond(t: &Turn, v: &Value, id: &str, events: &Events) -> Value {
    let params = &v["params"];
    let method = v["method"].as_str().unwrap_or("");
    let allowed = !t.duet && params["threadId"] == id && policy(t).1 != "never";
    let result = match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            let description = json!({"command":params["command"],"folder":params["cwd"],"reason":params["reason"],"root":params["grantRoot"],"permissions":params["additionalPermissions"]});
            let yes = allowed
                && events.ask(format!(
                    "{method}\n{}",
                    serde_json::to_string_pretty(&description).unwrap_or_default()
                ));
            json!({"decision":if yes {"accept"} else {"decline"}})
        }
        "item/permissions/requestApproval" => {
            let yes = allowed
                && events.ask(format!(
                    "Extra permissions for this turn\n{}",
                    params["permissions"]
                ));
            json!({"permissions":if yes {params["permissions"].clone()}else{json!({})},"scope":"turn"})
        }
        _ => return json!({"id":v["id"],"error":{"code":-32601,"message":"Unsupported request"}}),
    };
    json!({"id":v["id"],"result":result})
}

#[derive(Default)]
struct Stream {
    text: HashMap<String, String>,
    done: HashSet<String>,
    turn: Option<String>,
}
impl Stream {
    fn receive(&mut self, method: &str, p: &Value, events: &Events) -> Result<bool> {
        if let Some(turn) = &self.turn
            && (p["turnId"].as_str().is_some_and(|id| id != turn)
                || p["turn"]["id"].as_str().is_some_and(|id| id != turn))
        {
            return Ok(false);
        }
        let item = &p["item"];
        let id = p["itemId"]
            .as_str()
            .or_else(|| item["id"].as_str())
            .unwrap_or_default();
        match method {
            "turn/started" => self.turn = p["turn"]["id"].as_str().map(str::to_owned),
            "turn/completed" => {
                let t = &p["turn"];
                ensure!(
                    t["status"] == "completed",
                    "{}",
                    t["error"]["message"]
                        .as_str()
                        .unwrap_or("Codex stopped before completing the turn")
                );
                return Ok(true);
            }
            "thread/tokenUsage/updated" => {
                let u = &p["tokenUsage"];
                events.emit(Signal::CodexUsage {
                    total: crate::usage::Tokens::from_usage(Provider::Codex, &u["total"]),
                    last: crate::usage::Tokens::from_usage(Provider::Codex, &u["last"]),
                });
                events.emit(Signal::Usage(Usage {
                    used: u["last"]["totalTokens"].as_u64(),
                    limit: u["modelContextWindow"].as_u64(),
                }));
            }
            "thread/compacted" => events.emit(Signal::Delta("Context compacted.".into())),
            "item/agentMessage/delta" | "item/plan/delta" if !self.done.contains(id) => {
                if let Some(text) = p["delta"].as_str() {
                    self.text.entry(id.into()).or_default().push_str(text);
                    events.emit(Signal::Delta(text.into()));
                }
            }
            "item/started" | "item/completed" if !self.done.contains(id) => {
                let completed = method == "item/completed";
                if completed {
                    self.done.insert(id.into());
                }
                match item["type"].as_str().unwrap_or("") {
                    "agentMessage" | "plan" if completed => {
                        let previous = self.text.remove(id).unwrap_or_default();
                        if let Some(s) = item["text"]
                            .as_str()
                            .and_then(|s| s.strip_prefix(&previous))
                            && !s.is_empty()
                        {
                            events.emit(Signal::Delta(s.into()));
                        }
                    }
                    "subAgentActivity" => {
                        if let Some(sub) = item["agentThreadId"].as_str() {
                            events.emit(Signal::Agent {
                                id: sub.to_owned(),
                                description: item["agentPath"].as_str().unwrap_or_default().into(),
                                status: item["kind"].as_str().unwrap_or("running").into(),
                            });
                        }
                    }
                    "collabAgentToolCall" => {
                        for sub in item["receiverThreadIds"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                        {
                            events.emit(Signal::Agent {
                                id: sub.into(),
                                description: item["prompt"]
                                    .as_str()
                                    .or_else(|| item["model"].as_str())
                                    .unwrap_or_default()
                                    .chars()
                                    .take(120)
                                    .collect(),
                                status: item["agentsStates"][sub]["status"]
                                    .as_str()
                                    .unwrap_or("running")
                                    .into(),
                            });
                        }
                    }
                    "fileChange" if completed && item["status"] == "completed" => {
                        for file in item["changes"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|f| f["path"].as_str())
                        {
                            events.emit(Signal::File(file.into()));
                        }
                    }
                    "imageGeneration" if completed => {
                        if let Some(file) = item["savedPath"].as_str() {
                            events.emit(Signal::File(file.into()));
                        }
                    }
                    "commandExecution" if completed => {
                        if let Some(output) = item["aggregatedOutput"].as_str() {
                            let paths =
                                crate::locations::find(output, item["cwd"].as_str().map(Path::new));
                            if !paths.is_empty() {
                                events.emit(Signal::Locations(paths));
                            }
                        }
                    }
                    "commandExecution" | "webSearch" | "mcpToolCall" | "fileChange"
                        if !completed =>
                    {
                        events.emit(Signal::Activity(
                            item["command"]
                                .as_str()
                                .or_else(|| item["type"].as_str())
                                .unwrap_or("Working")
                                .chars()
                                .take(160)
                                .collect(),
                        ))
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(false)
    }
}

fn configure(t: &Turn, cmd: &mut Command) {
    cmd.args(SERVER);
    if t.duet {
        for feature in ["apps", "hooks", "plugins", "computer_use", "in_app_browser"] {
            cmd.args(["--disable", feature]);
        }
    }
}
pub(super) fn run(t: &Turn, mut cmd: Command, events: &Events) -> Result<()> {
    configure(t, &mut cmd);
    let mut pipe = Pipe::spawn(&mut cmd)?;
    let mut stream = Stream::default();
    let mut id = String::new();
    pipe.send(&init())?;
    let mut deadline = Some(Instant::now() + Duration::from_secs(60));
    loop {
        let v = pipe.next(deadline, || events.stopped())?;
        if let Some(method) = v["method"].as_str() {
            if method == "account/rateLimits/updated" {
                events.emit(Signal::Limits(crate::usage::codex_windows(
                    &v["params"]["rateLimits"],
                    chrono::Utc::now().timestamp(),
                )));
            }
            if method == "thread/started" && !id.is_empty() {
                let child = &v["params"]["thread"];
                let spawn = &child["source"]["subAgent"]["thread_spawn"];
                if (child["parentThreadId"] == id || spawn["parent_thread_id"] == id)
                    && let Some(sub) = child["id"].as_str()
                {
                    events.emit(Signal::Agent {
                        id: sub.into(),
                        description: child["agentNickname"]
                            .as_str()
                            .or_else(|| spawn["agent_nickname"].as_str())
                            .unwrap_or_default()
                            .into(),
                        status: "started".into(),
                    });
                }
            }
            if !v["id"].is_null() {
                pipe.send(&respond(t, &v, &id, events))?;
                continue;
            }
            if !id.is_empty()
                && v["params"]["threadId"] == id
                && stream.receive(method, &v["params"], events)?
            {
                pipe.close();
                return Ok(());
            }
            continue;
        }
        if let Some(msg) = v["error"]["message"].as_str() {
            bail!("Codex · {msg}")
        }
        let r = &v["result"];
        match v["id"].as_u64() {
            Some(1) => {
                pipe.send(&json!({"method":"initialized"}))?;
                if t.duet {
                    pipe.send(&request(2, "config/read", json!({})))?;
                } else {
                    pipe.send(&thread(t, &Value::Null))?;
                }
            }
            Some(2) => {
                ensure!(r["config"].is_object(), "Cannot inspect Codex settings");
                pipe.send(&thread(t, &r["config"]))?;
            }
            Some(3) => {
                if t.duet {
                    verify_duet(t, r)?;
                }
                id = r["thread"]["id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context("Missing thread ID")?
                    .into();
                events.emit(Signal::Thread(id.clone()));
                if let Some(model) = r["model"].as_str() {
                    events.emit(Signal::Model(model.into()));
                }
                pipe.send(&start(t, &id))?;
            }
            Some(4) => {
                deadline = None;
                if let Some(tid) = r["turn"]["id"].as_str() {
                    stream.turn = Some(tid.into());
                }
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Uses installed Codex app-server for a no-prompt sandbox handshake"]
    fn installed_duet_handshake() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = [tempfile::tempdir()?, tempfile::tempdir()?];
        let folders = roots
            .iter()
            .map(|d| crate::model::normalise(d.path()))
            .collect::<Result<Vec<_>>>()?;
        let t = Turn {
            provider: Provider::Codex,
            exe: process::locate("codex").context("Codex missing")?,
            folders,
            profile: Profile::new(Provider::Codex),
            fast: None,
            resume: None,
            draft: Draft::default(),
            compact: false,
            duet: true,
        };
        let mut cmd = cli(&t.exe);
        cmd.current_dir(&t.folders[0])
            .env("CODEX_HOME", home.path());
        configure(&t, &mut cmd);
        let mut pipe = Pipe::spawn(&mut cmd)?;
        let deadline = Some(Instant::now() + Duration::from_secs(30));
        pipe.send(&init())?;
        loop {
            let v = pipe.next(deadline, || false)?;
            if let Some(msg) = v["error"]["message"].as_str() {
                bail!("{msg}")
            }
            let r = &v["result"];
            match v["id"].as_u64() {
                Some(1) => {
                    pipe.send(&json!({"method":"initialized"}))?;
                    pipe.send(&request(2, "config/read", json!({})))?;
                }
                Some(2) => pipe.send(&thread(&t, &r["config"]))?,
                Some(3) => {
                    verify_duet(&t, r)?;
                    ensure!(
                        r["sandbox"]["writableRoots"] == json!(t.folders[1..]),
                        "Second folder not writable"
                    );
                    return Ok(());
                }
                _ => {}
            }
        }
    }
    #[test]
    fn exact_model_capabilities() {
        let m = models(
            &json!({"data":[{"model":"a","serviceTiers":[{"name":"Fast","id":"priority"}],"supportedReasoningEfforts":[{"reasoningEffort":"persistent"}]},{"model":"b","inputModalities":["text"]},{"model":"c","hidden":true}]}),
        );
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].efforts, ["persistent"]);
        assert_eq!(m[0].fast.as_deref(), Some("priority"));
        assert!(!m[1].images && m[1].fast.is_none());
    }
    #[test]
    fn no_instructions_and_explicit_turn_sandbox() {
        let mut t = Turn {
            provider: Provider::Codex,
            exe: "codex".into(),
            folders: vec!["a".into(), "b".into()],
            profile: Profile::new(Provider::Codex),
            fast: Some("priority".into()),
            resume: Some("resume".into()),
            draft: Draft {
                text: "user\n".into(),
                ..Draft::default()
            },
            compact: false,
            duet: false,
        };
        let j = thread(&t, &Value::Null);
        assert!(j["params"].get("developerInstructions").is_none());
        assert_eq!(j["params"]["excludeTurns"], true);
        let req = start(&t, "resume");
        let bytes = serde_json::to_vec(&req).unwrap().len() + 1;
        println!("Codex turn/start · {bytes} bytes including newline");
        assert!(bytes < 512);
        assert_eq!(req["params"]["input"][0]["text"], "user\n");
        assert_eq!(
            req["params"]["sandboxPolicy"]["writableRoots"],
            json!(["b"])
        );
        assert_eq!(req["params"]["serviceTierForTurn"], "priority");
        t.profile.mode = "danger-full-access".into();
        t.duet = true;
        t.resume = None;
        assert_eq!(policy(&t), ("workspace-write", "never"));
        assert!(
            verify_duet(
                &t,
                &json!({"approvalPolicy":"never","sandbox":{"type":"dangerFullAccess"}})
            )
            .is_err()
        );
    }
}
