use super::*;
mod agents;
mod requests;
mod terminals;
use std::collections::{HashMap, HashSet};
pub(crate) const SERVER: &[&str] = &["app-server", "--listen", "stdio://"];

pub(super) fn models(v: &Value) -> Vec<Model> {
    list(&v["data"])
        .filter(|m| m["hidden"] != true)
        .filter_map(|m| {
            let id = m["model"].as_str().filter(|id| !id.trim().is_empty())?;
            let fast = list(&m["serviceTiers"])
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
                name: m["displayName"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(id)
                    .into(),
                default_effort: m["defaultReasoningEffort"]
                    .as_str()
                    .filter(|s| {
                        m["supportedReasoningEfforts"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|e| e["reasoningEffort"] == *s))
                    })
                    .map(str::to_owned),
                efforts: list(&m["supportedReasoningEfforts"])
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
pub(crate) fn request(id: u8, method: &str, params: Value) -> Value {
    json!({"id":id,"method":method,"params":params})
}
pub(crate) fn init() -> Value {
    request(
        1,
        "initialize",
        json!({
            "clientInfo":{"name":"initd","version":env!("CARGO_PKG_VERSION"),"title":"initd"},
            "capabilities":{
                "experimentalApi":true,
                "optOutNotificationMethods":[
                    "turn/diff/updated", "item/reasoning/textDelta"
                ]
            }
        }),
    )
}
// Ask a private app-server without starting a conversation or submitting a turn.
pub(crate) fn query(exe: &Path, seconds: u64, method: &str, params: Value) -> Result<Value> {
    let go_on = std::sync::atomic::AtomicBool::new(false);
    ask(
        exe,
        seconds,
        method,
        params,
        &go_on,
        process::failure_detail,
    )
}

/// As `query`, but it can be cancelled, and `detail` chooses what an error may show.
pub(crate) fn ask(
    exe: &Path,
    seconds: u64,
    method: &str,
    params: Value,
    cancel: &std::sync::atomic::AtomicBool,
    detail: fn(&str) -> String,
) -> Result<Value> {
    let dir = tempfile::tempdir()?;
    let mut pipe = Pipe::spawn(cli(exe).current_dir(dir.path()).args(SERVER))?;
    let deadline = Some(Instant::now() + crate::process::at_most(seconds));
    pipe.send_owned(init())?;
    loop {
        let stop = || cancel.load(std::sync::atomic::Ordering::Acquire);
        let mut v = pipe.next(deadline, stop)?;
        if let Some(msg) = v["error"]["message"].as_str() {
            bail!("{}", detail(msg))
        }
        match v["id"].as_u64() {
            Some(1) => {
                pipe.send_owned(json!({"method":"initialized"}))?;
                pipe.send_owned(request(2, method, params.clone()))?;
            }
            Some(2) => return Ok(v["result"].take()),
            _ => {}
        }
    }
}

pub fn skills(info: &Installation, root: &Path) -> Result<Vec<String>> {
    ensure!(
        info.fingerprint.is_some() && info.fingerprint == process::fingerprint(&info.exe),
        "Check Codex again in Providers"
    );
    let result = query(&info.exe, 12, "skills/list", json!({"cwds":[root]}))?;
    Ok(skill_names(&result))
}

fn skill_names(result: &Value) -> Vec<String> {
    list(&result["data"])
        .flat_map(|group| list(&group["skills"]))
        .filter(|s| s["enabled"] != false)
        .filter_map(|s| s["name"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn disabled_skills_are_not_offered() {
    assert_eq!(
        skill_names(
            &json!({"data":[{"skills":[{"name":"review"},{"name":"skip","enabled":false}]}]})
        ),
        ["review"]
    );
}

pub fn limits(exe: &Path) -> Result<Vec<crate::usage::Window>> {
    let result = query(exe, 30, "account/rateLimits/read", json!({}))?;
    let now = jiff::Timestamp::now().as_second();
    let mut windows = vec![];
    if let Some(map) = result["rateLimitsByLimitId"].as_object() {
        for snapshot in map.values() {
            crate::usage::merge_windows(&mut windows, crate::usage::codex_windows(snapshot, now));
        }
    }
    if windows.is_empty() {
        windows = crate::usage::codex_windows(&result["rateLimits"], now);
    }
    ensure!(
        !windows.is_empty(),
        "Codex returned no subscription windows"
    );
    Ok(windows)
}

fn additional_context(mut note: &str) -> Value {
    let mut map = json!({});
    let mut n = 0;
    while !note.is_empty() {
        let mut end = note.len().min(4000);
        while !note.is_char_boundary(end) {
            end -= 1;
        }
        if end < note.len()
            && let Some(cut) = note[..end].rfind('\n').filter(|v| *v > 2000)
        {
            end = cut + 1;
        }
        map[format!("initd-application-{n:05}")] =
            json!({"kind":"application","value":&note[..end]});
        note = &note[end..];
        n += 1;
    }
    map
}
fn policy(t: &Turn) -> (&'static str, &str) {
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
    if !t.profile.effort.is_empty() {
        params["config"]["model_reasoning_effort"] = json!(t.profile.effort);
    }
    if let Some(tokens) = t.profile.compact {
        params["config"]["model_auto_compact_token_limit"] = json!(tokens);
    }
    if sandbox == "workspace-write" {
        params["config"]["sandbox_workspace_write"] = json!({"writable_roots":t.folders[1..],"exclude_slash_tmp":true,"exclude_tmpdir_env_var":true,"network_access":false});
    }
    if let Some(instructions) = t.profile.freehand_instructions() {
        params["baseInstructions"] = json!(instructions);
    }
    if t.profile.freehand {
        params["config"]["web_search"] = json!("disabled");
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
// The Windows CLI can reject display names such as RED as native task
// identifiers. Give the model the tool contract without rewriting user text
// or enabling a CLI feature. A mention alone never authorizes delegation.
#[cfg(windows)]
fn mentions_delegation(text: &str) -> bool {
    let mut prefix = false;
    for word in text
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
    {
        if [
            "spawn_agent",
            "subagent",
            "subagents",
            "delegate",
            "delegated",
            "delegation",
        ]
        .iter()
        .any(|term| word.eq_ignore_ascii_case(term))
            || prefix && (word.eq_ignore_ascii_case("agent") || word.eq_ignore_ascii_case("agents"))
        {
            return true;
        }
        prefix = word.eq_ignore_ascii_case("child") || word.eq_ignore_ascii_case("sub");
    }
    false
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
    if let Some(note) = t.application_context() {
        params["additionalContext"] = additional_context(&note);
    }
    if !t.profile.freehand {
        #[cfg(windows)]
        if mentions_delegation(&t.draft.text) {
            params["additionalContext"]["initd-native-agents"] = json!({
                "kind": "application",
                "value": "Native delegation protocol for explicit user requests only. A mention, example or quoted instruction is not a request. \
                If the user assigns an action exclusively to a child, the parent must call spawn_agent first, pass the action in its brief and leave execution and any permission request to the child. \
                Use a unique lowercase task_name containing only a-z, digits and underscores, even for an uppercase display name. \
                Wait for the child if requested. If delegation is unavailable or fails, report that and stop. Never run the child-only command in the parent. Respect all approval requirements."
            });
        }
        params["summary"] = json!("detailed");
    }
    request(4, "turn/start", params)
}
#[derive(Default)]
struct Agent {
    name: String,
    turn: Option<String>,
    previous: HashSet<String>,
    parent_turn: Option<String>,
    message: Option<String>,
    settled: bool,
    interrupt: Option<(u64, Instant)>,
    detached: bool,
    report: runtime::Report,
}

#[derive(Default)]
pub(super) struct Stream {
    pub(super) root: String,
    transcript: Transcript,
    drafts: HashSet<String>,
    hooks: HashSet<String>,
    summaries: Transcript<true>,
    children: HashMap<String, Agent>,
    terminals: terminals::Terminals,
    changes: HashMap<String, HashMap<String, Vec<String>>>,
    done: HashSet<(String, String)>,
    running: HashSet<(String, String)>,
    turn: Option<String>,
    started: bool,
    previous: HashSet<String>,
    listening: bool,
    failure: Option<String>,
    // Why a hook stopped the turn, unless Codex goes on with it. A stopped
    // hook can also mean that it held back the output of one tool.
    stopped: Option<String>,
    // What Codex said about each MCP server so far.
    servers: Vec<Connector>,
}
// A hook's own words, without the colours it writes for a terminal.
fn hook_text(run: &Value, kind: &str) -> String {
    let mut text = String::new();
    for entry in list(&run["entries"]).filter(|e| e["kind"] == kind) {
        let mut chars = entry["text"].as_str().unwrap_or("").chars();
        while text.len() < 1024
            && let Some(c) = chars.next()
        {
            if c == '\u{1b}' {
                match chars.next() {
                    Some('[') => {
                        chars.find(|ch| ('@'..='~').contains(ch));
                    }
                    Some(']') => {
                        chars.find(|ch| matches!(ch, '\u{7}' | '\u{1b}'));
                    }
                    _ => {}
                }
            } else if c == '\n' || !c.is_control() {
                text.push(c);
            }
        }
        text.push('\n');
    }
    text.trim().into()
}

// Only an expired sign-in has a reason of its own.
fn signed_out(p: &Value) -> bool {
    let error = p["error"].as_str().unwrap_or("");
    p["failureReason"] == "reauthenticationRequired" || error.contains("mcp login")
}

fn server_failed(name: &str, p: &Value, events: &Events) {
    let error = p["error"].as_str().unwrap_or("");
    let (state, advice) = if signed_out(p) {
        let advice = format!(". Run codex mcp login {name} in a terminal.");
        (SIGNED_OUT, advice)
    } else {
        // The cause comes last, after the layers it went through.
        let first = error.lines().next().unwrap_or("");
        let cause = ["failed to start", "MCP startup failed", "] error"]
            .iter()
            .fold(first, |s, layer| s.rsplit_once(layer).map_or(s, |x| x.1))
            .trim_matches([':', ' ', '{', '.']);
        let why = reason(cause).map_or(String::new(), |why| format!(" · {why}"));
        let advice = format!("{why}. Run codex in a terminal and use /mcp.");
        (NOT_STARTED, advice)
    };
    events.emit(Signal::Servers {
        state,
        names: vec![name.into()],
        advice,
    });
}

fn error_detail(error: &Value) -> Option<String> {
    let message = error["message"]
        .as_str()
        .filter(|m| !m.trim().is_empty())
        .map(process::failure_detail);
    // Limits link to an upgrade page, which hides the whole message.
    if message.as_deref().is_some_and(|m| m != process::HIDDEN) {
        return message;
    }
    Some(
        match error["codexErrorInfo"].as_str().unwrap_or_default() {
            "usageLimitExceeded" => "Codex reached a usage limit. Check Usage before retrying.",
            "sessionBudgetExceeded" => "Codex exhausted the session budget.",
            "rateLimitExceeded" => "Codex reached a rate limit. Try again later.",
            "contextWindowExceeded" => "Codex ran out of context. Try /compact or a new session.",
            _ => return message,
        }
        .into(),
    )
}

impl Stream {
    fn live_children(&self) -> bool {
        self.children.values().any(|a| !a.settled) || self.terminals.live()
    }

    fn end_turn(&mut self, events: &Events, queue: &mut Requests) {
        queue.withdraw(events, &self.root, None);
        if let Some(tid) = self.turn.take() {
            self.previous.insert(tid);
        }
        self.listening = true;
        self.started = false;
        self.transcript = Transcript::default();
        self.drafts.clear();
        self.hooks.clear();
        self.summaries = Transcript::default();
        self.failure = None;
        self.done.retain(|(owner, _)| owner != &self.root);
        self.running.retain(|(owner, _)| owner != &self.root);
        self.changes.remove(&self.root);
        for child in self.children.values_mut().filter(|c| !c.settled) {
            child.detached = true;
        }
    }

    fn attachment(&mut self, thread: &str) -> Option<&mut runtime::Report> {
        let child = self.children.get_mut(thread)?;
        child.detached.then_some(&mut child.report)
    }

    fn file(&mut self, thread: &str, path: Option<&str>, events: &Events) {
        let Some(path) = path else { return };
        let path = PathBuf::from(path);
        match self.attachment(thread) {
            Some(report) if report.files.len() < 500 && !report.files.contains(&path) => {
                report.files.push(path)
            }
            Some(_) => {}
            None => events.emit(Signal::File(path)),
        }
    }

    fn interrupt(&self, pipe: &mut Pipe) {
        if self.root.is_empty() {
            return;
        }
        // A start reply can be an acknowledgement of a queued turn.
        // Interrupt only a native start. If the CLI never starts it, Drop
        // still reaps this turn's private process tree promptly.
        let mut turn = self.turn.clone().filter(|_| self.started);
        let deadline = Instant::now() + Duration::from_millis(250);
        while turn.is_none() && Instant::now() < deadline {
            let Ok(v) = pipe.next(Some(deadline), || false) else {
                return;
            };
            if v["params"]["threadId"] != self.root {
                continue;
            }
            if v["method"] == "turn/completed" {
                return;
            }
            if v["method"] == "turn/started"
                && let Some(id) = v["params"]["turn"]["id"].as_str().filter(|s| !s.is_empty())
                && self.turn.as_deref().is_none_or(|t| t == id)
            {
                turn = Some(id.to_owned());
            }
        }
        if let Some(tid) = turn {
            pipe.interrupt(
                request(
                    5,
                    "turn/interrupt",
                    json!({"threadId":self.root, "turnId":tid}),
                ),
                |v| {
                    v["method"] == "turn/completed"
                        && v["params"]["threadId"] == self.root
                        && v["params"]["turn"]["id"] == tid
                },
            );
        }
    }

    fn compacted(&mut self, events: &Events) {
        self.transcript
            .complete("compact", "Context compacted.", events);
    }

    pub(super) fn receive(
        &mut self,
        method: &str,
        p: &Value,
        events: &Events,
        queue: &mut Requests,
    ) -> Result<bool> {
        if method == "mcpServer/startupStatus/updated" {
            // Belongs to no turn and can precede the thread itself. Older
            // versions leave out the thread.
            let thread = p["threadId"].as_str().unwrap_or(&self.root);
            if (self.root.is_empty() || thread == self.root)
                && let Some(name) = p["name"].as_str()
            {
                if p["status"] == "failed" {
                    server_failed(&brief(name), p, events);
                }
                let state = match p["status"].as_str().unwrap_or_default() {
                    "starting" => Link::Starting,
                    "ready" => Link::Connected,
                    "failed" if signed_out(p) => Link::SignIn,
                    "failed" => Link::Failed,
                    // Also "cancelled", which the chat does not call a problem either.
                    _ => Link::Unclear,
                };
                let name = crate::text::tidy(name, 72);
                let room = self.servers.len() < CONNECTORS;
                match self.servers.iter_mut().find(|(known, _)| *known == name) {
                    Some(server) => server.1 = state,
                    None if room => self.servers.push((name, state)),
                    None => {}
                }
                // Until then the last turn's list says more than a part of this one.
                if !self.root.is_empty() {
                    events.emit(Signal::Connectors(self.servers.clone()));
                }
            }
            return Ok(false);
        }
        if self.root.is_empty() {
            return Ok(false);
        }
        if method == "thread/started" {
            self.register_child(&p["thread"], events, queue);
            return Ok(false);
        }
        let Some(thread) = p["threadId"].as_str() else {
            return Ok(false);
        };
        let root = self.root == thread;
        if !root && !self.children.contains_key(thread) {
            return Ok(false);
        }
        if method == "serverRequest/resolved" {
            queue.withdraw(events, thread, Some(&p["requestId"]));
            return Ok(false);
        }
        if !root && method == "thread/status/changed" {
            match p["status"]["type"].as_str() {
                Some("notLoaded") => self.agent(events, queue, thread, "", "stopped"),
                Some("systemError") => self.agent(events, queue, thread, "", "failed"),
                _ => {}
            }
            return Ok(false);
        }
        if method == "thread/closed" {
            ensure!(!root, "Codex closed the conversation before finishing");
            self.agent(events, queue, thread, "", "stopped");
            return Ok(false);
        }
        let turn_id = p["turnId"].as_str().or_else(|| p["turn"]["id"].as_str());
        if method == "item/completed"
            && p["item"]["type"] == "commandExecution"
            && p["item"]["status"] != "inProgress"
            && let Some(tid) = turn_id
            && self.terminals.completed(thread, tid, &p["item"], events)
        {
            return Ok(false);
        }
        if method == "turn/started"
            && let Some(tid) = turn_id.filter(|s| !s.is_empty())
        {
            if root {
                if self.previous.contains(tid) {
                    return Ok(false);
                }
                if self.turn.as_deref().is_none_or(|t| t == tid) {
                    self.turn = Some(tid.into());
                    self.started = true;
                }
            } else {
                self.start_child(thread, tid, events, queue);
            }
        }
        let active = if root {
            self.turn.as_deref()
        } else {
            self.children[thread].turn.as_deref()
        };
        let late_status = root
            && turn_id.is_some_and(|tid| self.previous.contains(tid))
            && matches!(
                p["item"]["type"].as_str(),
                Some("subAgentActivity" | "collabAgentToolCall")
            );
        let final_snapshot = !root
            && method == "turn/completed"
            && active.is_none()
            && !self.children[thread].settled
            && turn_id.is_some_and(|tid| !self.children[thread].previous.contains(tid));
        if !late_status
            && !final_snapshot
            && (active.is_none() || turn_id.is_some_and(|tid| Some(tid) != active))
        {
            return Ok(false);
        }
        if root
            && matches!(
                method,
                "turn/started"
                    | "item/agentMessage/delta"
                    | "item/plan/delta"
                    | "item/reasoning/summaryTextDelta"
                    | "item/reasoning/textDelta"
                    | "error"
            )
        {
            queue.waiting_for_model(self.running.is_empty());
        }
        let item = &p["item"];
        let id = p["itemId"]
            .as_str()
            .or_else(|| item["id"].as_str())
            .unwrap_or_default();
        match method {
            "turn/completed" if !root => {
                self.finish_child(thread, p, turn_id, events, queue)?;
            }
            "turn/completed" if turn_id.is_some() => {
                events.flush();
                if let Some(why) = self.stopped.take() {
                    events.emit(Signal::Notice(format!("Codex hook stopped the turn{why}")));
                }
                let t = &p["turn"];
                let reported = list(&t["items"])
                    .filter_map(|item| item["id"].as_str())
                    .collect();
                for item in list(&t["items"]) {
                    if item["type"] == "agentMessage"
                        && item["phase"] != "commentary"
                        && item["delivery"] != "async"
                        && let (Some(key), Some(text)) =
                            (item["id"].as_str(), item["text"].as_str())
                        && !text.trim().is_empty()
                    {
                        self.drafts.insert(key.into());
                        self.transcript.complete(key, text, events);
                    }
                }
                self.transcript.reconcile(&self.drafts, &reported, events);
                if t["error"]["codexErrorInfo"] == "usageLimitExceeded" {
                    events.emit(Signal::LimitReached);
                }
                ensure!(
                    t["status"] == "completed",
                    "{}",
                    error_detail(&t["error"])
                        .as_deref()
                        .or(self.failure.as_deref())
                        .unwrap_or("Codex stopped before completing the turn")
                );
                // Some servers only include the final message in turn.items.
                for item in list(&t["items"]) {
                    if item["id"]
                        .as_str()
                        .is_some_and(|id| self.done.contains(&(thread.to_owned(), id.to_owned())))
                    {
                        continue;
                    }
                    self.receive(
                        "item/completed",
                        &json!({"threadId":thread,"turnId":turn_id,"item":item}),
                        events,
                        queue,
                    )?;
                }
                self.terminals.settled(thread, turn_id.unwrap());
                events.flush();
                return Ok(true);
            }
            "error" if root => {
                if p["willRetry"] == true {
                    self.transcript.retry(events);
                    self.summaries.retry(events);
                    events.emit(Signal::Activity("Codex is reconnecting".into()));
                    self.failure = None;
                } else {
                    self.failure = error_detail(&p["error"]);
                }
            }
            "hook/completed" if root && turn_id == active => {
                let run = &p["run"];
                if let Some(key) = run["id"].as_str().filter(|k| !k.is_empty()) {
                    let warning = hook_text(run, "warning").replace('\n', " ");
                    // The id names the hook, which can fire again in a turn.
                    if !warning.is_empty() && self.hooks.insert(format!("{key} {warning}")) {
                        events.emit(Signal::Notice(format!("Codex hook warning · {warning}")));
                    }
                    if run["status"] == "stopped" {
                        let why = reason(&hook_text(run, "stop"));
                        self.stopped = Some(
                            why.map_or(". It gave no reason that can be shown.".into(), |why| {
                                format!(" · {why}")
                            }),
                        );
                    }
                }
            }
            "model/rerouted" if root => {
                if let Some(model) = p["toModel"].as_str() {
                    events.emit(Signal::Model(model.into()));
                    events.emit(Signal::Notice(format!(
                        "Codex switched to {model} for this turn."
                    )));
                }
            }
            "thread/tokenUsage/updated" if root => {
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
            "turn/plan/updated" if root => {
                events.emit(Signal::Todos(todos::snapshot(&p["plan"], "step")));
            }
            "thread/compacted" if root => self.compacted(events),
            "item/reasoning/summaryTextDelta" if root && !id.is_empty() => {
                if let Some(text) = p["delta"].as_str() {
                    let index = p["summaryIndex"].as_u64().unwrap_or(0);
                    self.summaries.delta(&format!("{id}:{index}"), text, events);
                }
            }
            "item/commandExecution/outputDelta" | "item/fileChange/outputDelta"
                if root && !id.is_empty() =>
            {
                if let Some(text) = p["delta"].as_str() {
                    events.emit(Signal::ToolDelta {
                        id: id.into(),
                        text: text.into(),
                    });
                }
            }
            "item/agentMessage/delta" | "item/plan/delta" if root => {
                if let Some(text) = p["delta"].as_str() {
                    self.transcript.delta(id, text, events);
                }
            }
            "item/agentMessage/delta" => {
                if let Some(child) = self.children.get_mut(thread)
                    && let Some(text) = p["delta"].as_str()
                {
                    if child.message.as_deref() != Some(id) {
                        child.message = Some(id.to_owned());
                        child.report.text.clear();
                    }
                    child.report.text.push_str(text);
                }
            }
            "item/started" | "item/completed" => {
                if root
                    && item["type"] == "userMessage"
                    && turn_id == active
                    && let Some(id) = item["clientId"].as_str()
                {
                    events.emit(Signal::SteerReceipt {
                        id: id.into(),
                        read: true,
                    });
                }
                if root && item["type"] == "agentMessage" && !id.is_empty() {
                    if item["delivery"] == "async" || item["phase"] == "commentary" {
                        self.drafts.remove(id);
                    } else if item["phase"] == "final_answer" || item["phase"].is_null() {
                        self.drafts.insert(id.into());
                    }
                }
                let key = (thread.to_owned(), id.to_owned());
                if self.done.contains(&key) {
                    return Ok(false);
                }
                let completed = method == "item/completed";
                if root && !completed {
                    self.stopped = None;
                }
                if item["type"] == "commandExecution"
                    && (!completed || item["status"] == "inProgress")
                    && let Some(tid) = turn_id.or(active)
                {
                    self.terminals.started(thread, tid, item);
                }
                if completed {
                    self.running.remove(&key);
                    self.done.insert(key);
                    if let Some(changes) = self.changes.get_mut(thread) {
                        changes.remove(id);
                    }
                } else if matches!(
                    item["type"].as_str(),
                    Some(
                        "commandExecution"
                            | "mcpToolCall"
                            | "collabAgentToolCall"
                            | "dynamicToolCall"
                            | "sleep"
                    )
                ) {
                    self.running.insert(key);
                }
                queue.waiting_for_model(self.running.is_empty());
                if root && let Some(update) = step(id, item, completed) {
                    events.emit(Signal::Step(update));
                }
                match item["type"].as_str().unwrap_or("") {
                    "agentMessage" if !root && completed => {
                        if let Some(text) = item["text"].as_str().filter(|s| !s.trim().is_empty())
                            && let Some(child) = self.children.get_mut(thread)
                        {
                            child.report.text = text.to_owned();
                        }
                    }
                    "reasoning" if root && completed => {
                        // Only the public summary. The adjacent content array
                        // and reasoning/textDelta are not display summaries.
                        for (index, part) in list(&item["summary"]).enumerate() {
                            if let Some(text) = part.as_str() {
                                self.summaries
                                    .complete(&format!("{id}:{index}"), text, events);
                            }
                        }
                    }
                    "agentMessage" | "plan" if root && completed => {
                        self.transcript
                            .complete(id, item["text"].as_str().unwrap_or(""), events);
                        if item["delivery"] == "async" {
                            for q in list(&item["questions"]).take(16) {
                                if let Ok(q) =
                                    serde_json::from_value::<crate::model::FollowUp>(q.clone())
                                    && !q.title.trim().is_empty()
                                {
                                    events.emit(Signal::FollowUp(q));
                                }
                            }
                        }
                    }
                    // Older versions send thread/compacted instead.
                    "contextCompaction" if root && completed => self.compacted(events),
                    "contextCompaction" if root => {
                        events.emit(Signal::Activity("Compacting context".into()));
                    }
                    "subAgentActivity" | "collabAgentToolCall" => {
                        self.child_activity(
                            item,
                            completed,
                            turn_id.filter(|_| late_status),
                            events,
                            queue,
                        );
                    }
                    "fileChange" if completed && item["status"] == "completed" => {
                        for change in list(&item["changes"]) {
                            let moved = &change["kind"]["move_path"];
                            self.file(thread, moved.as_str().or(change["path"].as_str()), events);
                        }
                    }
                    "imageGeneration" if completed => {
                        self.file(thread, item["savedPath"].as_str(), events);
                    }
                    "commandExecution" if completed => {
                        if let Some(output) = item["aggregatedOutput"].as_str() {
                            let cwd = item["cwd"].as_str().map(Path::new);
                            let found = locations::find(output, cwd);
                            events.locations(self.attachment(thread), found);
                        }
                    }
                    "commandExecution" | "webSearch" | "mcpToolCall" | "fileChange"
                        if !completed =>
                    {
                        if item["type"] == "fileChange" {
                            self.changes
                                .entry(thread.into())
                                .or_default()
                                .insert(id.into(), requests::files(item));
                        }
                        let description = match item["type"].as_str() {
                            Some("fileChange") => "Editing files",
                            Some("webSearch") => "Searching the web",
                            Some("mcpToolCall") => {
                                item["tool"].as_str().unwrap_or("Running a tool")
                            }
                            _ => item["command"].as_str().unwrap_or("Running a command"),
                        };
                        events.emit(Signal::Activity(description.chars().take(160).collect()))
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(false)
    }
}

// A command, edit, search or tool call in a few words. A completed item also
// carries how it went, and may be the first that is heard of it.
fn step(id: &str, item: &Value, completed: bool) -> Option<StepUpdate> {
    let text = |key: &str| item[key].as_str().unwrap_or_default();
    let (doing, done, what, detail) = match item["type"].as_str()? {
        "commandExecution"
            if consultation::invocation(Provider::Claude, text("command")).is_some() =>
        {
            (
                "Running Claude CLI ·",
                "Ran Claude CLI ·",
                "Consultation".into(),
                text("command").to_owned(),
            )
        }
        "commandExecution" => (
            "Running",
            "Ran",
            brief(text("command")),
            text("command").to_owned(),
        ),
        "fileChange" => {
            let paths: Vec<&str> = list(&item["changes"])
                .filter_map(|change| change["path"].as_str())
                .collect();
            let mut names: Vec<_> = paths.iter().take(3).map(|path| file_name(path)).collect();
            if paths.len() > 3 {
                names.push(format!("{} more", paths.len() - 3));
            }
            let what = if names.is_empty() {
                "files".into()
            } else {
                names.join(", ")
            };
            ("Editing", "Edited", what, paths.join("\n"))
        }
        "webSearch" => (
            "Searching the web for",
            "Searched the web for",
            brief(text("query")),
            text("query").to_owned(),
        ),
        "mcpToolCall" | "dynamicToolCall" => {
            let tool = [text("server"), text("tool")]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            (
                "Using",
                "Used",
                if tool.is_empty() {
                    "a tool".into()
                } else {
                    tool
                },
                String::new(),
            )
        }
        "functionCallOutput" => ("Using", "Used", text("name").into(), String::new()),
        _ => return None,
    };
    let result = completed.then(|| {
        let failed = matches!(text("status"), "failed" | "declined")
            || item["exitCode"].as_i64().is_some_and(|code| code != 0);
        let mut output = match text("type") {
            "fileChange" => list(&item["changes"])
                .filter_map(|change| change["diff"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            "webSearch" => item
                .get("results")
                .filter(|v| !v.is_null())
                .map(Value::to_string)
                .unwrap_or_default(),
            "mcpToolCall" => {
                let r = &item["result"];
                let mut text = tool_text(&r["content"]);
                if let Some(data) = r.get("structuredContent").filter(|v| !v.is_null()) {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(&data.to_string());
                }
                text
            }
            "dynamicToolCall" => tool_text(&item["contentItems"]),
            "functionCallOutput" => tool_text(&item["output"]),
            _ => text("aggregatedOutput").to_owned(),
        };
        if let Some(error) = item["error"]["message"].as_str() {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(error);
        }
        (
            failed
                || item["success"] == false
                || item["result"]["isError"] == true
                || item["error"].is_object(),
            output,
        )
    });
    // Codex says what each part of a command does.
    let mut parts = list(&item["commandActions"]).peekable();
    let reads = text("type") == "webSearch"
        || parts.peek().is_some()
            && parts.all(|part| {
                let kind = part["type"].as_str();
                matches!(kind, Some("read" | "listFiles" | "search"))
            });
    Some(StepUpdate {
        id: id.into(),
        doing: format!("{doing} {what}").trim().into(),
        done: format!("{done} {what}").trim().into(),
        detail,
        reads,
        result,
    })
}

fn configure(t: &Turn, cmd: &mut Command) {
    // A standalone app-server does not own the parent desktop runtime's
    // provisioning connection. Let the CLI provision its configured Windows
    // sandbox itself, even when initd was started from a Codex terminal.
    #[cfg(windows)]
    cmd.env_remove("CODEX_WINDOWS_REGISTERED_CORE");
    cmd.args(SERVER);
    #[cfg(not(test))]
    let isolated = false;
    #[cfg(test)]
    let isolated = std::env::var("INITD_LIVE_CHAT").as_deref() == Ok("codex");
    if isolated {
        cmd.args(["--disable", "hooks"]);
    }
    if isolated || t.profile.freehand {
        for feature in ["apps", "plugins", "computer_use", "in_app_browser"] {
            cmd.args(["--disable", feature]);
        }
    }
    if t.profile.freehand {
        for feature in [
            "multi_agent",
            "multi_agent_v2",
            "image_generation",
            "view_image",
        ] {
            cmd.args(["--disable", feature]);
        }
    }
}
fn receive_frame(
    stream: &mut Stream,
    queue: &mut Requests,
    runtime: &mut Runtime,
    events: &Events,
    method: &str,
    params: &Value,
) -> Result<bool> {
    let result = match stream.receive(method, params, events, queue) {
        Ok(false) => return Ok(false),
        Ok(true) => Ok(()),
        Err(e) if method == "turn/completed" && params["threadId"] == stream.root => {
            if let Some(tid) = stream.turn.as_deref() {
                stream.terminals.settled(&stream.root, tid);
            }
            Err(e)
        }
        Err(e) => return Err(e),
    };
    if runtime.foreground {
        if !runtime.detach(events, queue, stream.live_children(), result)? {
            return Ok(true);
        }
    } else {
        events.emit(Signal::Wake(result.err().map(|e| e.to_string())));
    }
    stream.end_turn(events, queue);
    Ok(false)
}

/// initd answers for these tools itself, so Codex must not ask as well. It
/// waits a little longer than a question may stay open.
#[cfg(any(windows, target_os = "macos"))]
fn server_config(name: &str, mut server: Value) -> Value {
    let (tools, mode) = match name {
        "initd_chat" => (&["chat_history", "chat_search", "chat_wait"][..], "writes"),
        "initd_browser" => (&crate::browser_tools::TOOLS[..], "approve"),
        _ => return server,
    };
    for tool in tools {
        server["tools"][tool]["approval_mode"] = json!(mode);
    }
    server["tool_timeout_sec"] = json!(610);
    server
}

pub(super) fn run(t: &Turn, mut cmd: Command, events: &Events, mut runtime: Runtime) -> Result<()> {
    configure(t, &mut cmd);
    let mut pipe = Pipe::spawn(&mut cmd)?;
    #[cfg(any(windows, target_os = "macos"))]
    let servers: Vec<_> = runtime
        .servers
        .iter()
        .map(|(name, host)| (*name, host.config.clone()))
        .collect();
    let load = |config: Option<&Value>| {
        if config.is_none() && t.profile.freehand {
            return request(2, "config/read", json!({"cwd":t.folders[0]}));
        }
        let request = thread(t, config.unwrap_or(&Value::Null));
        #[cfg(any(windows, target_os = "macos"))]
        let request = {
            let mut request = request;
            for (name, server) in &servers {
                request["params"]["config"]["mcp_servers"][*name] =
                    server_config(name, server.clone());
            }
            request
        };
        request
    };
    let mut stream = Stream::default();
    let mut queue = Requests::default();
    let mut closing = false;
    let mut retried_resume = false;
    let mut acknowledged = false;
    let mut compact = t.compact;
    let mut start_id = 4;
    let mut sequence = 5u64;
    let mut interrupts = HashMap::new();
    let mut steers = HashMap::new();
    let mut early_completion = None;
    pipe.send_owned(init())?;
    loop {
        if !events.stopped() {
            stream.terminals.tick(&mut pipe, &mut sequence, events)?;
        }
        let v = match runtime.next(
            &mut pipe,
            &mut queue,
            events,
            stream.live_children(),
            stream.turn.is_some(),
        ) {
            Err(_) if events.stopped() => {
                for (id, child) in &stream.children {
                    if let Some(tid) = &child.turn {
                        sequence += 1;
                        let _ = pipe.send_owned(json!({"id":sequence,"method":"turn/interrupt",
                            "params":{"threadId":id,"turnId":tid}}));
                    }
                }
                if runtime.foreground || stream.turn.is_some() {
                    stream.interrupt(&mut pipe);
                }
                // Commands have sessions of their own, out of the process
                // group's reach. Codex ends them once its input closes.
                pipe.close();
                bail!("Stopped");
            }
            Err(_) if stream.failure.is_some() => bail!("Codex · {}", stream.failure.unwrap()),
            Err(error) => return Err(error),
            Ok(Input::Frame(v)) => v,
            Ok(Input::Tick) => continue,
            Ok(Input::End) => break,
            Ok(Input::Steer(steer)) => {
                if !acknowledged || compact || stream.turn.as_ref() != Some(&steer.turn) {
                    events.emit(Signal::SteerReceipt {
                        id: steer.id,
                        read: false,
                    });
                    continue;
                }
                sequence += 1;
                pipe.send_owned(json!({"id":sequence,"method":"turn/steer","params":{
                    "threadId":stream.root,"expectedTurnId":steer.turn,"clientUserMessageId":steer.id,
                    "input":[{"type":"text","text":steer.text}]
                }}))?;
                steers.insert(sequence, steer.id);
                continue;
            }
            Ok(Input::Stop(target)) => {
                if let Some(agent) = stream.children.get_mut(&target.id)
                    && agent.turn.as_ref() == Some(&target.run)
                    && agent
                        .interrupt
                        .is_none_or(|(_, at)| at.elapsed() >= Duration::from_secs(10))
                {
                    sequence += 1;
                    agent.interrupt = Some((sequence, Instant::now()));
                    pipe.send_owned(json!({"id":sequence,"method":"turn/interrupt",
                        "params":{"threadId":target.id,"turnId":target.run}}))?;
                    interrupts.insert(sequence, target);
                } else {
                    stream.terminals.stop(target, &mut pipe, &mut sequence)?;
                }
                continue;
            }
            Ok(Input::Submit(next)) => {
                ensure!(
                    next.resume.as_deref() == Some(&stream.root),
                    "Codex conversation changed"
                );
                acknowledged = false;
                early_completion = None;
                compact = next.compact;
                stream.listening = false;
                sequence += 1;
                start_id = sequence;
                let mut message = start(&next, &stream.root);
                message["id"] = json!(start_id);
                ensure!(!events.stopped(), "Stopped");
                pipe.send_owned(message)?;
                events.emit(Signal::Foreground);
                continue;
            }
        };
        if let Some(method) = v["method"].as_str() {
            if !v["id"].is_null() {
                if let Some(response) = stream.respond(t, &v, events, &mut queue)? {
                    pipe.send_owned(response)?;
                }
                continue;
            }
            if method == "account/rateLimits/updated" {
                events.emit(Signal::Limits(crate::usage::codex_windows(
                    &v["params"]["rateLimits"],
                    jiff::Timestamp::now().as_second(),
                )));
                continue;
            }
            if closing
                && method == "thread/closed"
                && v["params"]["threadId"].as_str() == t.resume.as_deref()
            {
                closing = false;
                pipe.send_owned(load(None))?;
                continue;
            }
            if !acknowledged
                && method == "turn/completed"
                && !stream.root.is_empty()
                && v["params"]["threadId"] == stream.root
                && stream.turn.as_deref() == v["params"]["turn"]["id"].as_str()
                && stream.started
            {
                // A notification can beat the RPC response. Don't release
                // the queue until Codex confirms which turn it accepted.
                early_completion = Some(v);
                continue;
            }
            if !runtime.foreground
                && method == "thread/closed"
                && v["params"]["threadId"] == stream.root
                && !stream.live_children()
                && stream.turn.is_none()
            {
                break;
            }
            if receive_frame(
                &mut stream,
                &mut queue,
                &mut runtime,
                events,
                method,
                &v["params"],
            )? {
                break;
            }
            continue;
        }
        // RPC success only means queued. The userMessage item proves delivery.
        if let Some(id) = v["id"].as_u64().and_then(|id| steers.remove(&id)) {
            if !v["error"].is_null() {
                events.emit(Signal::SteerReceipt { id, read: false });
            }
            continue;
        }
        if stream
            .terminals
            .response(&v, &mut pipe, &mut sequence, events)?
        {
            continue;
        }
        if let Some(id) = v["id"].as_u64()
            && let Some(target) = interrupts.remove(&id)
        {
            if !v["error"].is_null()
                && let Some(agent) = stream.children.get_mut(&target.id)
                && agent.turn.as_ref() == Some(&target.run)
                && agent.interrupt.is_some_and(|(sent, _)| sent == id)
            {
                agent.interrupt = None;
                events.emit(Signal::Notice(
                    "Codex could not stop that agent. You can stop the provider session in Agents."
                        .into(),
                ));
            }
            continue;
        }
        if let Some(msg) = v["error"]["message"].as_str() {
            if v["id"] == 3
                && let Some(id) = &t.resume
            {
                if !retried_resume && msg.contains(&format!("thread {id} is closing")) {
                    // Only retry the load, once, before the prompt was offered.
                    retried_resume = true;
                    closing = true;
                    events.emit(Signal::Activity(
                        "Waiting for Codex to close the previous turn".into(),
                    ));
                    continue;
                }
                if msg.contains("already has an active writer") {
                    bail!(
                        "Another Codex client has this conversation open. Close it before trying again."
                    );
                }
            }
            bail!("Codex · {}", process::failure_detail(msg))
        }
        let r = &v["result"];
        match v["id"].as_u64() {
            Some(1) => {
                pipe.send_owned(json!({"method":"initialized"}))?;
                pipe.send_owned(load(None))?;
            }
            Some(2) => {
                ensure!(r["config"].is_object(), "Cannot inspect Codex settings");
                pipe.send_owned(load(Some(&r["config"])))?;
            }
            Some(3) if stream.root.is_empty() && !closing => {
                let id = r["thread"]["id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context("Missing thread ID")?;
                ensure!(
                    t.resume.as_ref().is_none_or(|old| old == id),
                    "Codex returned a different conversation"
                );
                stream.root = id.into();
                events.emit(Signal::Connectors(stream.servers.clone()));
                if let Some(model) = r["model"].as_str() {
                    events.emit(Signal::Model(model.into()));
                }
                ensure!(!events.stopped(), "Stopped");
                pipe.send_owned(start(t, id))?;
            }
            Some(id) if id == start_id && !acknowledged && !stream.root.is_empty() => {
                acknowledged = true;
                // Compact normally replies with {} and announces the turn
                // separately. Accept a turn id in either order.
                if let Some(tid) = r["turn"]["id"].as_str().filter(|s| !s.is_empty()) {
                    ensure!(
                        stream.turn.as_deref().is_none_or(|t| t == tid),
                        "Codex started an unexpected turn"
                    );
                    stream.turn = Some(tid.into());
                } else {
                    ensure!(compact, "Codex did not confirm the turn");
                }
                events.emit(Signal::Thread(stream.root.clone()));
                if !compact && let Some(turn) = &stream.turn {
                    events.emit(Signal::SteerReady(turn.clone()));
                }
                queue.waiting_for_model(stream.running.is_empty());
                if let Some(early) = early_completion.take()
                    && receive_frame(
                        &mut stream,
                        &mut queue,
                        &mut runtime,
                        events,
                        "turn/completed",
                        &early["params"],
                    )?
                {
                    break;
                }
            }
            _ => {}
        }
    }
    if t.suggest
        && !runtime.reused
        && runtime.foreground
        && let Some(turn) = &stream.turn
    {
        super::suggestion::codex(&mut pipe, events, &stream.root, turn, sequence + 1);
    }
    pipe.close();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn codex_leaves_the_questions_about_shared_tools_to_initd() {
        let config = |name| server_config(name, json!({"command":"initd"}));
        assert_eq!(config("initd_code"), json!({"command":"initd"}));
        let browser = config("initd_browser");
        for tool in crate::browser_tools::TOOLS {
            assert_eq!(browser["tools"][tool]["approval_mode"], "approve");
        }
        assert!(browser["tool_timeout_sec"] == 610 && browser["command"] == "initd");
        assert_eq!(
            config("initd_chat")["tools"]["chat_wait"]["approval_mode"],
            "writes"
        );
    }
    #[test]
    fn typed_errors_survive_a_missing_or_blank_message() {
        for (code, detail) in [
            ("usageLimitExceeded", "usage limit"),
            ("sessionBudgetExceeded", "budget"),
            ("rateLimitExceeded", "rate limit"),
            ("contextWindowExceeded", "context"),
        ] {
            assert!(
                error_detail(&json!({"message":" ","codexErrorInfo":code}))
                    .unwrap()
                    .contains(detail)
            );
        }
        assert!(
            error_detail(&json!({"message":"Bearer private"}))
                .unwrap()
                .contains("hidden")
        );
        assert!(error_detail(&json!({"message":3})).is_none());
    }
    #[test]
    fn a_usage_limit_that_links_to_upgrades_is_still_reported_as_one() -> Result<()> {
        let error = json!({"codexErrorInfo":"usageLimitExceeded","message":"You've hit your usage limit. Upgrade to Plus to continue using Codex (https://chatgpt.com/explore/plus), or try again at 3:05 PM."});
        let reports = std::cell::RefCell::new(vec![]);
        let collect = |signal| {
            if let Signal::Report(report) = signal {
                reports.borrow_mut().push(report.text);
            }
        };
        let cancel = AtomicBool::new(false);
        let events = Events::new(&collect, &cancel);
        let mut queue = Requests::default();
        let mut stream = Stream {
            root: "root".into(),
            listening: true,
            ..Stream::default()
        };
        let mut send = |method: &str, thread: &str, status: &str| {
            let turn = json!({"id":"turn","status":status,"error":error});
            stream.receive(
                method,
                &json!({"threadId":thread,"turn":turn,"thread":{"id":"child","parentThreadId":"root"}}),
                &events,
                &mut queue,
            )
        };
        send("thread/started", "child", "")?;
        for thread in ["child", "root"] {
            send("turn/started", thread, "inProgress")?;
        }
        send("turn/completed", "child", "failed")?;
        let failure = send("turn/completed", "root", "failed").unwrap_err();
        for text in [&failure.to_string(), &reports.borrow()[0]] {
            assert!(text.contains("usage limit"), "{text}");
        }
        Ok(())
    }
    #[test]
    fn malformed_catalogue_rows_do_not_hide_valid_models() {
        let options = models(
            &json!({"data":[null,{"model":"  "},{"model":42},{"model":"ok","displayName":" "}]}),
        );
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].id, "ok");
        assert_eq!(options[0].name, "ok");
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
    #[cfg(windows)]
    #[test]
    fn native_delegation_context_is_scoped_to_normal_codex_turns() {
        let mut t = crate::provider::tests::sample_turn(Provider::Codex);
        let ordinary = start(&t, "root");
        let key = "initd-native-agents";
        assert!(ordinary["params"]["additionalContext"].get(key).is_none());
        for prompt in [
            "Use spawn_agent for CHECKER",
            "Delegate to RED",
            "Two subagents, please",
            "Ask a child agent",
            "Use a sub-agent",
        ] {
            t.draft.text = prompt.into();
            let mut request = start(&t, "root");
            let params = &mut request["params"];
            assert_eq!(params["input"][0]["text"], prompt);
            let note = params["additionalContext"]
                .as_object_mut()
                .unwrap()
                .remove(key)
                .unwrap();
            assert_eq!(note["kind"], "application");
            let rule = note["value"].as_str().unwrap();
            assert!(
                rule.contains("lowercase task_name containing only a-z, digits and underscores")
            );
            assert!(rule.contains("Never run the child-only command in the parent"));
            params["input"] = ordinary["params"]["input"].clone();
            assert_eq!(request, ordinary);
        }
        t.folders.truncate(1);
        t.draft.text = "spawn_agent_count".into();
        assert!(
            start(&t, "root")["params"]
                .get("additionalContext")
                .is_none()
        );
        t.draft.text = "Use spawn_agent for CHECKER".into();
        assert_eq!(
            start(&t, "root")["params"]["additionalContext"][key]["kind"],
            "application"
        );
        t.profile.freehand = true;
        assert!(
            start(&t, "root")["params"]
                .get("additionalContext")
                .is_none()
        );
    }

    #[test]
    fn no_instructions_and_explicit_turn_sandbox() {
        let t = crate::provider::tests::sample_turn(Provider::Codex);
        let j = thread(&t, &Value::Null);
        assert!(j["params"]["config"]["windows"].is_null());
        #[cfg(windows)]
        {
            let mut cmd = cli(&t.exe);
            cmd.env("CODEX_WINDOWS_REGISTERED_CORE", "parent");
            cmd.env("CODEX_PERMISSION_PROFILE", "existing");
            configure(&t, &mut cmd);
            let vars = cmd.get_envs().collect::<std::collections::HashMap<_, _>>();
            assert_eq!(
                vars[std::ffi::OsStr::new("CODEX_WINDOWS_REGISTERED_CORE")],
                None
            );
            assert_eq!(
                vars[std::ffi::OsStr::new("CODEX_PERMISSION_PROFILE")],
                Some(std::ffi::OsStr::new("existing"))
            );
        }
        assert!(j["params"].get("developerInstructions").is_none());
        assert!(j["params"].get("baseInstructions").is_none());
        assert_eq!(j["params"]["excludeTurns"], true);
        let req = start(&t, "resume");
        let bytes = serde_json::to_vec(&req).unwrap().len() + 1;
        println!("Codex turn/start · {bytes} bytes including newline");
        let note = crate::model::folder_context(&t.folders).unwrap();
        assert_eq!(
            req["params"]["additionalContext"]["initd-application-00000"]["value"],
            note
        );
        let mut single = crate::provider::tests::sample_turn(Provider::Codex);
        single.folders.truncate(1);
        let one = start(&single, "resume");
        assert!(one["params"].get("additionalContext").is_none());
        assert!(serde_json::to_vec(&one).unwrap().len() + 1 < 512);
        assert_eq!(req["params"]["input"][0]["text"], "user\n");
        assert_eq!(
            req["params"]["sandboxPolicy"]["writableRoots"],
            json!(["b"])
        );
        assert_eq!(req["params"]["serviceTierForTurn"], "priority");
        assert_eq!(req["params"]["summary"], "detailed");
    }

    #[test]
    fn each_mode_sets_the_limits_of_the_thread_and_of_every_turn() {
        let mut t = crate::provider::tests::sample_turn(Provider::Codex);
        let folders = json!({"type":"workspaceWrite","writableRoots":["b"],"networkAccess":false,
            "excludeTmpdirEnvVar":true,"excludeSlashTmp":true});
        for (mode, sandbox, approval, turn) in [
            ("untrusted", "workspace-write", "untrusted", folders.clone()),
            (
                "on-request",
                "workspace-write",
                "on-request",
                folders.clone(),
            ),
            ("never", "workspace-write", "never", folders),
            (
                "read-only",
                "read-only",
                "never",
                json!({"type":"readOnly","networkAccess":false}),
            ),
            (
                "danger-full-access",
                "danger-full-access",
                "never",
                json!({"type":"dangerFullAccess"}),
            ),
        ] {
            t.profile.mode = mode.into();
            let opened = &thread(&t, &Value::Null)["params"];
            assert_eq!(opened["sandbox"], sandbox);
            let sent = &start(&t, "id")["params"];
            assert_eq!(sent["sandboxPolicy"], turn, "{mode}");
            for params in [opened, sent] {
                assert_eq!(params["approvalPolicy"], approval);
                assert_eq!(params["approvalsReviewer"], "user");
            }
            let limits = &opened["config"]["sandbox_workspace_write"];
            if sandbox == "workspace-write" {
                assert_eq!(
                    *limits,
                    json!({"writable_roots":["b"],"exclude_slash_tmp":true,
                        "exclude_tmpdir_env_var":true,"network_access":false})
                );
            } else {
                assert!(limits.is_null());
            }
        }
    }

    #[test]
    fn a_chosen_model_reaches_the_thread_and_the_turn() {
        let mut t = crate::provider::tests::sample_turn(Provider::Codex);
        t.fast = None;
        let sent = |t: &Turn| {
            let opened = &thread(t, &Value::Null)["params"];
            let turn = &start(t, "id")["params"];
            let config = &opened["config"];
            json!([
                [opened["model"], turn["model"]],
                [config["model_reasoning_effort"], turn["effort"]],
                config["model_auto_compact_token_limit"],
                [opened["serviceTier"], turn["serviceTierForTurn"]]
            ])
        };
        // An unset choice is left out for Codex to decide, never sent blank.
        assert_eq!(
            sent(&t),
            json!([[null, null], [null, null], null, [null, "default"]])
        );
        t.profile.model = "m".into();
        t.profile.effort = "high".into();
        t.profile.compact = Some(150_000);
        t.fast = Some("priority".into());
        assert_eq!(
            sent(&t),
            json!([
                ["m", "m"],
                ["high", "high"],
                150_000,
                ["priority", "priority"]
            ])
        );
    }

    #[test]
    fn long_guidance_arrives_whole_in_pieces_codex_accepts() {
        for (note, lines) in [
            ("Règle un.\n".repeat(1000), true),
            (format!("a{}", "é".repeat(5000)), false),
        ] {
            let sent = additional_context(&note);
            let mut pieces: Vec<_> = sent.as_object().unwrap().iter().collect();
            pieces.sort_by_key(|(key, _)| *key);
            let pieces: Vec<_> = pieces
                .iter()
                .map(|(_, piece)| piece["value"].as_str().unwrap())
                .collect();
            assert_eq!(pieces.concat(), note);
            assert!(pieces.iter().all(|s| s.len() <= 4000));
            assert!(!lines || pieces.iter().all(|s| s.ends_with('\n')));
        }
    }

    #[test]
    fn freehand_keeps_policy_and_input() {
        let mut t = crate::provider::tests::sample_turn(Provider::Codex);
        let config = json!({"mcp_servers":{"global":{}, "project":{"enabled":true}}});
        t.profile.freehand_meter = "prior meter".into();
        for &(mode, _) in t.provider.modes() {
            t.profile.mode = mode.into();
            t.profile.freehand = false;
            let normal = thread(&t, &config);
            assert!(normal["params"]["config"].get("mcp_servers").is_none());
            let mut expected = start(&t, "previous");
            expected["params"]
                .as_object_mut()
                .unwrap()
                .remove("summary");
            t.profile.freehand = true;
            let resume = thread(&t, &config);
            assert_eq!(resume["method"], "thread/resume");
            let p = &resume["params"];
            for key in [
                "sandbox",
                "approvalPolicy",
                "approvalsReviewer",
                "threadId",
                "excludeTurns",
            ] {
                assert_eq!(p[key], normal["params"][key]);
            }
            assert_eq!(
                p["baseInstructions"],
                t.profile.freehand_instructions().unwrap()
            );
            assert_eq!(p["config"]["web_search"], "disabled");
            assert_eq!(
                p["config"]["mcp_servers"],
                json!({"global":{"enabled":false},"project":{"enabled":false}})
            );
            assert_eq!(start(&t, "previous"), expected);
        }
        t.compact = true;
        assert_eq!(
            start(&t, "previous"),
            request(4, "thread/compact/start", json!({"threadId":"previous"}))
        );
        t.compact = false;
        t.resume = None;
        let fresh = thread(&t, &config);
        assert_eq!(fresh["method"], "thread/start");
        assert!(
            fresh["params"]["baseInstructions"]
                .as_str()
                .unwrap()
                .contains("prior meter")
        );
    }

    #[test]
    fn freehand_limits_features_without_enabling_shell_or_disabling_normal_hooks() {
        let mut t = crate::provider::tests::sample_turn(Provider::Codex);
        t.profile.freehand = true;
        let mut cmd = cli(&t.exe);
        configure(&t, &mut cmd);
        let args = cmd
            .get_args()
            .map(|a| a.to_string_lossy())
            .collect::<Vec<_>>();
        let disabled = |feature: &str| args.windows(2).any(|s| s == ["--disable", feature]);
        assert!(!args.iter().any(|a| a == "--enable"));
        assert!(!disabled("hooks"));
        for feature in [
            "apps",
            "plugins",
            "computer_use",
            "in_app_browser",
            "multi_agent",
            "multi_agent_v2",
            "image_generation",
            "view_image",
        ] {
            assert!(disabled(feature), "{feature}");
        }
    }

    // What the session is told, in the order it is told.
    fn told(signal: &Signal) -> Option<String> {
        Some(match signal {
            Signal::Agent { id, status, .. } => format!("{id} {status}"),
            Signal::Ask(request) => format!("ask {}", request.id),
            Signal::Withdraw(id) => format!("withdraw {id}"),
            Signal::File(path) => format!("file {}", path.display()),
            Signal::FollowUp(question) => format!("question {}", question.title),
            Signal::Report(report) => format!("report {}", report.text),
            Signal::Detached(error) => format!("detached {error:?}"),
            _ => return None,
        })
    }

    #[test]
    fn unfinished_commands_outlive_the_turn_that_started_them() -> Result<()> {
        for (frames, expected) in [
            (
                &[
                    ("root", "turn/started", ""),
                    ("root", "item/started", "inProgress"),
                    ("root", "turn/completed", "failed"),
                ][..],
                &["detached Some(\"Model unavailable\")"][..],
            ),
            // Only Stop may end an agent's own command.
            (
                &[
                    ("child", "thread/started", ""),
                    ("root", "turn/started", ""),
                    ("child", "turn/started", ""),
                    ("child", "item/started", "inProgress"),
                    ("root", "turn/completed", "completed"),
                    ("child", "turn/completed", "completed"),
                ],
                &[
                    "child started",
                    "child running",
                    "detached None",
                    "report Background agent completed.",
                    "child completed",
                ],
            ),
        ] {
            let log = std::cell::RefCell::new(vec![]);
            let record = |signal| log.borrow_mut().extend(told(&signal));
            let cancel = AtomicBool::new(false);
            let events = Events::new(&record, &cancel);
            let mut queue = Requests::default();
            let mut runtime = Runtime::new(mpsc::channel().1);
            let mut stream = Stream {
                root: "root".into(),
                ..Stream::default()
            };
            for &(thread, method, status) in frames {
                let error = (status == "failed").then(|| json!({"message":"Model unavailable"}));
                let params = json!({"threadId":thread,
                    "thread":{"id":"child","parentThreadId":"root"},
                    "turn":{"id":thread,"status":status,"error":error},
                    "item":{"id":"run","type":"commandExecution","command":"serve","status":status}});
                let ended = receive_frame(
                    &mut stream,
                    &mut queue,
                    &mut runtime,
                    &events,
                    method,
                    &params,
                )?;
                assert!(!ended, "{thread} {method} closed Codex under a command");
            }
            assert_eq!(log.take(), expected);
        }
        Ok(())
    }

    #[test]
    fn a_thread_that_goes_away_does_not_hold_codex_open() -> Result<()> {
        for (method, state, ended) in [
            ("thread/status/changed", "systemError", "child failed"),
            ("thread/status/changed", "notLoaded", "child stopped"),
            ("thread/closed", "", "child stopped"),
        ] {
            let log = std::cell::RefCell::new(vec![]);
            let record = |signal| log.borrow_mut().extend(told(&signal));
            let cancel = AtomicBool::new(false);
            let events = Events::new(&record, &cancel);
            let mut queue = Requests::default();
            let mut runtime = Runtime::new(mpsc::channel().1);
            let mut stream = Stream {
                root: "root".into(),
                ..Stream::default()
            };
            let mut send = |thread: &str, method: &str| {
                let params = json!({"threadId":thread,"status":{"type":state},
                    "thread":{"id":"child","parentThreadId":"root"},
                    "turn":{"id":thread,"status":"completed"}});
                receive_frame(
                    &mut stream,
                    &mut queue,
                    &mut runtime,
                    &events,
                    method,
                    &params,
                )
            };
            send("root", "turn/started")?;
            send("child", "thread/started")?;
            send("child", "turn/started")?;
            send("child", method)?;
            assert_eq!(log.take().last().unwrap(), ended);
            let closed = send("root", "thread/closed").unwrap_err().to_string();
            assert!(closed.contains("before finishing"), "{closed}");
            assert!(send("root", "turn/completed")?, "{method} {state}");
        }
        Ok(())
    }

    #[test]
    fn a_failed_tool_call_is_marked_and_says_why() {
        let output = json!([{"type":"text","text":"No stock"}]);
        for (item, failed, said) in [
            (
                json!({"type":"mcpToolCall","error":{"message":"Timed out"}}),
                true,
                "Timed out",
            ),
            (
                json!({"type":"mcpToolCall","result":{"isError":true,"content":output}}),
                true,
                "No stock",
            ),
            (
                json!({"type":"dynamicToolCall","success":false,"contentItems":output}),
                true,
                "No stock",
            ),
            (
                json!({"type":"dynamicToolCall","success":true,"contentItems":output}),
                false,
                "No stock",
            ),
            (
                json!({"type":"commandExecution","status":"declined"}),
                true,
                "",
            ),
            (
                json!({"type":"commandExecution","status":"completed","exitCode":2}),
                true,
                "",
            ),
            (
                json!({"type":"commandExecution","status":"completed","exitCode":0}),
                false,
                "",
            ),
        ] {
            let result = step("id", &item, true).unwrap().result.unwrap();
            assert_eq!((result.0, result.1.as_str()), (failed, said), "{item}");
        }
    }

    #[test]
    fn a_step_says_whether_it_only_reads() {
        let command = |actions: &[&str]| {
            let actions: Vec<_> = actions.iter().map(|a| json!({"type": a})).collect();
            json!({"type":"commandExecution","command":"cat a | wc","commandActions":actions})
        };
        for (item, reads) in [
            (command(&["read"]), true),
            (command(&["search", "listFiles"]), true),
            (command(&["read", "unknown"]), false),
            (command(&[]), false),
            (json!({"type":"commandExecution","command":"cat a"}), false),
            (json!({"type":"webSearch","query":"tax"}), true),
            (json!({"type":"fileChange","changes":[]}), false),
            (json!({"type":"mcpToolCall","tool":"read"}), false),
        ] {
            assert_eq!(step("1", &item, false).unwrap().reads, reads, "{item}");
        }
    }

    #[test]
    fn a_message_to_the_parent_is_not_another_agent() -> Result<()> {
        let log = std::cell::RefCell::new(vec![]);
        let record = |signal| log.borrow_mut().extend(told(&signal));
        let cancel = AtomicBool::new(false);
        let events = Events::new(&record, &cancel);
        let mut queue = Requests::default();
        let mut runtime = Runtime::new(mpsc::channel().1);
        let mut stream = Stream {
            root: "root".into(),
            ..Stream::default()
        };
        let mut send = |method: &str| {
            let params = json!({"threadId":"root","turn":{"id":"t","status":"completed"},
                "item":{"id":"message","type":"collabAgentToolCall","status":"completed",
                "receiverThreadIds":["root",""]}});
            receive_frame(
                &mut stream,
                &mut queue,
                &mut runtime,
                &events,
                method,
                &params,
            )
        };
        send("turn/started")?;
        send("item/completed")?;
        assert!(
            send("turn/completed")?,
            "waits for an agent that never ends"
        );
        assert!(log.take().is_empty());
        Ok(())
    }

    #[test]
    fn a_restarted_agent_drops_old_approvals_and_reuses_item_ids() -> Result<()> {
        let log = std::cell::RefCell::new(vec![]);
        let record = |signal| log.borrow_mut().extend(told(&signal));
        let cancel = AtomicBool::new(false);
        let events = Events::new(&record, &cancel);
        let task = crate::provider::tests::sample_turn(Provider::Codex);
        let mut queue = Requests::default();
        let mut stream = Stream {
            root: "root".into(),
            ..Stream::default()
        };
        let question = json!({"id":"ask","type":"agentMessage","delivery":"async","text":"Where?",
            "questions":[{"title":"Which folder?"}]});
        let edit = json!({"id":"item","type":"fileChange","status":"completed",
            "changes":[{"path":"a.txt"}]});
        let image = json!({"id":"item","type":"imageGeneration","savedPath":"b.png"});
        let completed = json!([question]);
        for (thread, turn, method, item) in [
            ("root", "t", "turn/started", Value::Null),
            ("root", "t", "item/completed", question),
            ("child", "", "thread/started", Value::Null),
            ("child", "one", "turn/started", Value::Null),
            ("child", "one", "approval", Value::Null),
            ("child", "one", "item/completed", edit),
            ("child", "two", "turn/started", Value::Null),
            ("child", "two", "approval", Value::Null),
            ("child", "two", "item/completed", image),
            ("child", "two", "turn/completed", Value::Null),
            ("root", "t", "turn/completed", Value::Null),
        ] {
            let items = if thread == "root" {
                completed.clone()
            } else {
                Value::Null
            };
            let params = json!({"threadId":thread,"turnId":turn,"command":"make","item":item,
                "turn":{"id":turn,"status":"completed","items":items},
                "thread":{"id":"child","parentThreadId":"root"}});
            if method == "approval" {
                let v = json!({"id":turn,"method":"item/commandExecution/requestApproval",
                    "params":params});
                assert!(stream.respond(&task, &v, &events, &mut queue)?.is_none());
            } else {
                stream.receive(method, &params, &events, &mut queue)?;
            }
        }
        let log = log.take();
        // The whole app counts its questions together.
        let asked: Vec<_> = log.iter().filter_map(|l| l.strip_prefix("ask ")).collect();
        let [first, second] = asked[..] else {
            panic!("{log:?}");
        };
        assert_eq!(
            log,
            [
                "question Which folder?",
                "child started",
                "child running",
                &format!("ask {first}"),
                "file a.txt",
                &format!("withdraw {first}"),
                "child running",
                &format!("ask {second}"),
                "file b.png",
                &format!("withdraw {second}"),
                "child completed",
            ]
        );
        Ok(())
    }

    #[test]
    fn a_background_report_lists_each_file_once() {
        let mut stream = Stream::default();
        let agent = stream.children.entry("agent".into()).or_default();
        agent.detached = true;
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| panic!("belongs to the report"), &cancel);
        for file in ["/w/cart.ts", "/w/cart.ts", "/w/shop.ts"] {
            stream.file("agent", Some(file), &events);
        }
        let files = &stream.children["agent"].report.files;
        assert_eq!(files, &["/w/cart.ts", "/w/shop.ts"].map(PathBuf::from));
    }
}
