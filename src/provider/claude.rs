use super::*;
mod tasks;
use crate::{
    model::token_count,
    usage::{Charge, Tokens},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::{HashMap, HashSet};

pub(crate) const STREAM: &[&str] = &[
    "--print",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--permission-prompt-tool",
    "stdio",
];

// Claude Code keeps the alias stable and may put its version only in the
// description. Keep the CLI value for selection, favorites and saved chats.
fn model_label(m: &Value, id: &str) -> String {
    let name = m["displayName"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(id);
    if let Some(description) = m["description"].as_str()
        && let Some(suffix) = description
            .strip_prefix(name)
            .and_then(|s| s.strip_prefix(' '))
        && let Some(version) = suffix.split_whitespace().next()
        && let Some((major, minor)) = version.split_once('.')
        && [major, minor]
            .iter()
            .all(|n| (1..=3).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()))
    {
        return format!("{name} {version}");
    }
    name.into()
}

pub(super) fn models(v: &Value) -> Vec<Model> {
    list(&v["models"])
        .filter_map(|m| {
            let id = m["value"].as_str().filter(|id| !id.trim().is_empty())?;
            Some(Model {
                id: id.into(),
                name: model_label(m, id),
                efforts: list(&m["supportedEffortLevels"])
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
    if t.suggest {
        cmd.args(["--prompt-suggestions", "true"]);
    }
    if t.profile.freehand {
        cmd.args(["--strict-mcp-config", "--tools", "Bash"]);
    }
    #[cfg(test)]
    if std::env::var("INITD_LIVE_CHAT").as_deref() == Ok("claude") {
        if t.suggest {
            cmd.args(["--settings", r#"{"disableAllHooks":true}"#]);
        } else {
            cmd.arg("--restricted");
        }
        cmd.args(["--strict-mcp-config", "--tools", ""]);
    }
    cmd.args(["--permission-mode", &t.profile.mode]);
    if let Some(id) = &t.resume {
        cmd.args(["--resume", id]);
    }
    if let Some(mut instructions) = t.profile.freehand_instructions() {
        if let Some(note) = t.application_context() {
            instructions.push('\n');
            instructions.push_str(&note);
        }
        cmd.args([
            "--system-prompt",
            &instructions,
            "--system-prompt-snapshot",
            "off",
        ]);
    } else if let Some(note) = t.application_context() {
        cmd.arg("--append-system-prompt").arg(note);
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
// The allow rules the CLI itself suggests, as shown to the user and as sent
// back. Anything else it suggests would reach further than the text says.
fn run_rules(request: &Value) -> Option<(String, Value)> {
    if [
        "suppress_always_allow_rule",
        "suppressAlwaysAllowRule",
        // The organisation accepts no rules but its own.
        "managed_rules_only",
    ]
    .iter()
    .any(|key| request[key] == true)
    {
        return None;
    }
    let (mut shown, mut updates) = (vec![], vec![]);
    for update in list(&request["permission_suggestions"])
        .filter(|s| s["type"] == "addRules" && s["behavior"] == "allow")
    {
        let mut rules = vec![];
        for rule in list(&update["rules"]) {
            let tool = rule["toolName"].as_str().filter(|name| {
                let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
                !name.is_empty() && name.chars().all(valid)
            })?;
            let mut kept = json!({"toolName":tool});
            let mut name = tool.to_owned();
            if let Some(content) = rule.get("ruleContent") {
                let content = content.as_str().filter(|s| !s.trim().is_empty())?;
                kept["ruleContent"] = json!(content);
                name = format!("{tool}({content})");
            }
            rules.push(kept);
            shown.push(name);
        }
        updates.push(
            json!({"type":"addRules","rules":rules,"behavior":"allow","destination":"session"}),
        );
    }
    let shown = shown.join(", ");
    (!shown.is_empty() && interaction::readable(&shown)).then_some((shown, Value::Array(updates)))
}

fn plan(request: &Value) -> Option<String> {
    let text = request["input"]["plan"].as_str()?.replace("\r\n", "\n");
    let shown = request["tool_name"] == "ExitPlanMode" && !text.trim().is_empty();
    // The last three show as the spaces they are.
    let keep = ['\n', '\t', '\u{a0}', '\u{202f}', '\u{3000}'];
    shown.then(|| interaction::visible(&text, &keep))
}

// Its lines as they are, but a third blank one in a row and those after it are
// spelled out. They would push the rest of a command out of sight.
fn lines(text: &str) -> String {
    let (mut out, mut blank) = (String::new(), 0);
    for (i, line) in text.split('\n').enumerate() {
        blank = if line.trim().is_empty() { blank + 1 } else { 0 };
        if i > 0 {
            out.push_str(if blank > 2 { "\\n" } else { "\n" });
        }
        out.push_str(line);
    }
    out
}

// A call in full. A command reads as it was written and a plan has a place of
// its own, so only their other fields are listed.
fn call(tool: &str, input: &Value, plan: bool) -> Result<String> {
    let key = if plan { "plan" } else { "command" };
    let text = match (input[key].as_str(), input.as_object()) {
        (Some(text), Some(fields)) if plan || matches!(tool, "Bash" | "PowerShell") => {
            let others = fields.iter().filter(|(name, _)| *name != key);
            let others: String = others.map(|(k, v)| format!("\n{k}: {v}")).collect();
            if plan {
                others
            } else {
                format!("\n{}\n{others}", lines(text))
            }
        }
        _ => format!("\n{}", serde_json::to_string_pretty(input)?),
    };
    Ok(format!("{tool}{text}").trim_end().to_owned())
}

fn control(
    t: &Turn,
    v: &Value,
    requests: &mut Requests,
    events: &Events,
    tasks: &tasks::Tasks,
) -> Result<Option<Value>> {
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
    let plan = plan(request);
    let mut detail = if is_question {
        String::new()
    } else {
        call(tool, &input, plan.is_some())?
    };
    let action = match tool {
        "AskUserQuestion" => "Send answers",
        "ExitPlanMode" => "Approve plan and exit plan mode",
        _ => "Allow once",
    };
    let (covers, rules) = (action == "Allow once")
        .then(|| run_rules(request))
        .flatten()
        .unzip();
    let tool_id = request["tool_use_id"].clone();
    let elicitation = request["subtype"] == "elicitation";
    let owner = tasks.request_owner(v);
    if let Some(agent) = &owner {
        detail = format!("Agent · {}\n{detail}", agent.title);
    }
    let valid = !owner.as_ref().is_some_and(|o| o.done)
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
            Reply::ApproveRun if rules.is_some() => {
                json!({"behavior":"allow","updatedInput":input,"updatedPermissions":rules})
            }
            _ if elicitation => json!({"action":"cancel"}),
            Reply::DeclineWith(reason) => {
                json!({"behavior":"deny","message":format!("Request declined: {reason}")})
            }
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
        (owner.map_or("", |o| o.key), &v["request_id"]),
        interaction::Request {
            action,
            covers,
            questions: questions.unwrap(),
            plan,
            reason: (!is_question).then(String::new),
            ..interaction::Request::approval(interaction::visible(&detail, &['\n']))
        },
        encode,
    )?;
    Ok(None)
}

fn codex_command(name: &str, input: &Value) -> bool {
    matches!(name, "Bash" | "PowerShell")
        && input["command"]
            .as_str()
            .is_some_and(|cmd| consultation::invocation(Provider::Codex, cmd).is_some())
}

// A tool call in a few words, as it runs and once it is done.
fn step(id: &str, name: &str, input: &Value) -> StepUpdate {
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    let file = |key: &str| file_name(text(key));
    let (doing, done, what, detail) = match name {
        "Read" => ("Reading", "Read", file("file_path"), text("file_path")),
        "Edit" | "MultiEdit" => ("Editing", "Edited", file("file_path"), text("file_path")),
        "NotebookEdit" => (
            "Editing",
            "Edited",
            file("notebook_path"),
            text("notebook_path"),
        ),
        "Write" => ("Writing", "Wrote", file("file_path"), text("file_path")),
        "Bash" | "PowerShell" => {
            let said = text("description");
            let what = if said.is_empty() {
                text("command")
            } else {
                said
            };
            if codex_command(name, input) {
                (
                    "Running Codex CLI ·",
                    if input["run_in_background"] == true {
                        "Started Codex CLI ·"
                    } else {
                        "Ran Codex CLI ·"
                    },
                    brief(what),
                    text("command"),
                )
            } else {
                ("Running", "Ran", brief(what), text("command"))
            }
        }
        "Grep" => (
            "Searching for",
            "Searched for",
            brief(text("pattern")),
            text("path"),
        ),
        "Glob" => ("Listing", "Listed", brief(text("pattern")), text("path")),
        "WebSearch" => (
            "Searching the web for",
            "Searched the web for",
            brief(text("query")),
            "",
        ),
        "WebFetch" => ("Fetching", "Fetched", brief(text("url")), text("prompt")),
        "Agent" | "Task" => (
            "Starting agent",
            "Started agent",
            brief(text("description")),
            "",
        ),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" => {
            ("Updating the plan", "Updated the plan", String::new(), "")
        }
        _ => {
            // mcp__server__tool reads as "server · tool".
            let tool = name.trim_start_matches("mcp__").replace("__", " · ");
            ("Using", "Used", tool, "")
        }
    };
    StepUpdate {
        id: id.into(),
        doing: format!("{doing} {what}").trim().into(),
        done: format!("{done} {what}").trim().into(),
        detail: detail.into(),
        reads: matches!(name, "Read" | "Grep" | "Glob" | "WebSearch" | "WebFetch"),
        result: None,
    }
}

/// What `system/init` says about the MCP servers and the plugins of the conversation.
fn connectors(init: &Value) -> Vec<Connector> {
    let name = |v: &Value| Some(crate::text::tidy(v["name"].as_str()?, 72));
    let mut all = vec![];
    for server in list(&init["mcp_servers"]) {
        let state = match server["status"].as_str().unwrap_or_default() {
            "connected" => Link::Connected,
            "needs-auth" => Link::SignIn,
            "failed" => Link::Failed,
            "pending" => Link::Starting,
            "disabled" => Link::Off,
            _ => Link::Unclear,
        };
        all.extend(name(server).map(|name| (name, state)));
    }
    // A plugin with a server is already there as `plugin:name:server`.
    let own = |name: &str| format!("plugin:{name}:");
    let plugins = list(&init["plugins"]).filter_map(name);
    let plugins: Vec<_> = plugins
        .filter(|name| !all.iter().any(|(s, _)| s.starts_with(&own(name))))
        .collect();
    all.extend(plugins.into_iter().map(|name| (name, Link::Loaded)));
    all.retain(|(name, _)| !name.is_empty());
    all.truncate(CONNECTORS);
    all
}

fn expired_login(events: &Events) -> Result<()> {
    events.emit(Signal::SignInRequired);
    bail!("Claude sign-in expired. Run claude auth login, then select Check now in Providers.")
}

fn check_result(v: &Value, events: &Events) -> Result<()> {
    let reason = v["terminal_reason"].as_str().unwrap_or_default();
    let status = match &v["api_error_status"] {
        Value::Null => None,
        value => Some(
            value
                .as_u64()
                .or_else(|| value.as_str()?.parse().ok())
                .context("Invalid Claude API status")?,
        ),
    };
    match (reason, status) {
        ("aborted_tools" | "aborted_streaming", _) => bail!("Claude interrupted the turn"),
        (_, Some(401)) => {
            return expired_login(events);
        }
        (_, Some(403)) => bail!("Claude denied access. Check the account and model in Providers."),
        (_, Some(429)) => {
            events.emit(Signal::LimitReached);
            bail!("Claude reached a usage limit. Check Usage before retrying.")
        }
        (_, Some(529)) => bail!("Claude is busy. Try again later."),
        ("prompt_too_long" | "rapid_refill_breaker", _) => {
            bail!("Claude ran out of context. Try /compact or a new session.")
        }
        ("blocking_limit", _) => {
            events.emit(Signal::LimitReached);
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
            if hint.contains("oauth session expired") || hint.starts_with("failed to authenticate:")
            {
                return expired_login(events);
            }
            if hint.contains("prompt is too long") || hint.contains("prompt too long") {
                bail!("Claude ran out of context. Try /compact or a new session.")
            }
            bail!("Claude reported an API error. Check Providers and Usage.")
        }
        _ => {}
    }
    if let Some(flag) = v.get("is_error") {
        ensure!(flag.is_boolean(), "Invalid Claude result flag");
    }
    if v["is_error"] == true || v["subtype"] != "success" {
        let detail = list(&v["errors"])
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
    accepted_prompts: HashSet<String>,
    pub(super) requested_auto: bool,
    auth_failed: bool,
    // Asked for with /compact, and why that did not work.
    compact: bool,
    compact_error: Option<String>,
    started: bool,
    queued: bool,
    current: String,
    frames: HashSet<String>,
    transcript: Transcript,
    summaries: Transcript<true>,
    serial: usize,
    tools: HashMap<String, PathBuf>,
    running: HashSet<String>,
    tasks: tasks::Tasks,
    todos: todos::Todos,
    runs: HashSet<String>,
    listening: bool,
    same_process: bool,
    resume: Option<String>,
    session: Option<String>,
    version: String,
    usage: Usage,
    model: String,
    calls: std::collections::BTreeMap<String, Charge>,
}
impl Stream {
    fn reset_turn(&mut self, prompt: Option<String>) {
        self.listening = prompt.is_none();
        self.prompt = prompt.unwrap_or_default();
        self.accepted_prompts.clear();
        self.same_process = true;
        self.auth_failed = false;
        self.compact = false;
        self.compact_error = None;
        self.started = false;
        self.queued = false;
        self.current.clear();
        self.frames.clear();
        self.transcript = Transcript::default();
        self.summaries = Transcript::default();
        self.running.clear();
        self.calls.clear();
    }

    fn notice(&mut self, s: &str, events: &Events) {
        if s.trim().is_empty() {
            return;
        }
        self.serial += 1;
        let key = format!("notice:{}", self.serial);
        self.transcript.complete(&key, s, events);
    }
    // A plan stays in the conversation, whatever comes of it.
    fn keep_plan(&mut self, v: &Value, events: &Events) {
        if let Some(plan) = plan(&v["request"])
            && self.tasks.request_owner(v).is_none()
        {
            let key = format!("plan:{}", v["request_id"]);
            self.transcript.complete(&key, &plan, events);
        }
    }
    fn matches_result(&self, v: &Value) -> bool {
        if self.listening {
            return v["origin"]["kind"] == "task-notification"
                || (v["origin"].is_null()
                    && v["user_message_uuid"].is_null()
                    && v["user_message_uuids"]
                        .as_array()
                        .is_none_or(|ids| ids.is_empty()));
        }
        if let Some(ids) = v["user_message_uuids"].as_array().filter(|a| !a.is_empty()) {
            return ids
                .iter()
                .filter_map(Value::as_str)
                .any(|id| id == self.prompt || self.accepted_prompts.contains(id));
        }
        if let Some(id) = v["user_message_uuid"].as_str() {
            return id == self.prompt || self.accepted_prompts.contains(id);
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
        if v["type"] == "system"
            && matches!(
                sub,
                "task_started"
                    | "task_progress"
                    | "task_updated"
                    | "task_notification"
                    | "background_tasks_changed"
            )
        {
            self.tasks.receive(v, &mut self.runs, events);
            return Ok(false);
        }
        if self.background_result(v) {
            // Older streams can identify a background wake only on its
            // result. Discard its provisional text, attachments and counters.
            self.current.clear();
            self.transcript = Transcript::default();
            self.summaries = Transcript::default();
            self.running.clear();
            self.calls.clear();
            events.emit(Signal::BackgroundResult);
            return Ok(false);
        }
        if self.queued && !self.started && v["type"] != "command_lifecycle" {
            // A peer or a background task can run while our prompt is queued.
            if v["type"] == "result" && top && self.matches_result(v) {
                check_result(v, events)?;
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
                    for (status, state) in [("needs-auth", SIGNED_OUT), ("failed", NOT_STARTED)] {
                        let servers = list(&v["mcp_servers"]).filter(|s| s["status"] == status);
                        let names = servers.filter_map(|s| s["name"].as_str()).map(brief);
                        events.emit(Signal::Servers {
                            state,
                            names: names.collect(),
                            advice: ". Run claude in a terminal and use /mcp.".into(),
                        });
                    }
                    if v["mcp_servers"].is_array() {
                        events.emit(Signal::Connectors(connectors(v)));
                    }
                    self.version = v["claude_code_version"].as_str().unwrap_or_default().into();
                    if let Some(model) = v["model"].as_str() {
                        self.model = model.into();
                        events.emit(Signal::Model(model.into()));
                    }
                    if let Some(id) = v["session_id"].as_str().filter(|id| !id.is_empty()) {
                        ensure!(
                            self.session
                                .as_deref()
                                .or(self.resume.as_deref())
                                .is_none_or(|expected| id == expected),
                            "Claude returned a different conversation. Check the original session before retrying."
                        );
                        if self.session.is_none() {
                            self.session = Some(id.into());
                            events.emit(Signal::Thread(id.into()));
                        }
                    }
                }
                "model_refusal_fallback" | "informational" if top => {
                    let restriction = &v["model_restriction"];
                    let (from, to) = if sub == "model_refusal_fallback" && v["scope"] == "session" {
                        (&v["original_model"], &v["fallback_model"])
                    } else {
                        (
                            &restriction["requested_model"],
                            &restriction["effective_model"],
                        )
                    };
                    if let (Some(old), Some(new)) = (from.as_str(), to.as_str())
                        && !old.is_empty()
                        && old.len() <= 128
                        && !old.chars().any(char::is_control)
                        && v["session_id"]
                            .as_str()
                            .zip(self.session.as_deref())
                            .is_none_or(|(a, b)| a == b)
                        && old != new
                        && (self.model.is_empty() || self.model == old)
                        && !new.trim().is_empty()
                        && new.len() <= 128
                        && !new.chars().any(char::is_control)
                    {
                        self.model = new.into();
                        events.emit(Signal::Model(new.into()));
                        events.emit(Signal::Notice(format!(
                            "Claude switched from {old} to {new} for this session."
                        )));
                    }
                }
                "compact_boundary" if top => {
                    let sizes = &v["compact_metadata"];
                    self.usage.used = sizes["post_tokens"].as_u64();
                    events.emit(Signal::Usage(self.usage.clone()));
                    self.compact_error = None;
                    let mut line = "Context compacted.".to_owned();
                    if let (Some(from), Some(to)) = (sizes["pre_tokens"].as_u64(), self.usage.used)
                    {
                        line =
                            format!("{line} {} → {} tokens.", token_count(from), token_count(to));
                    }
                    self.notice(&line, events);
                }
                "local_command_output" if top => {
                    self.notice(v["content"].as_str().unwrap_or(""), events)
                }
                "api_retry" if top => {
                    self.auth_failed = false;
                    self.transcript.retry(events);
                    self.summaries.retry(events);
                    events.emit(Signal::Activity("Claude is retrying".into()));
                }
                "status" if top && v["compact_result"] == "failed" => {
                    let reason = process::failure_detail(v["compact_error"].as_str().unwrap_or(""));
                    let line = format!("Context was not compacted. {reason}");
                    let line = line.trim_end().to_owned();
                    if self.compact {
                        self.compact_error = Some(line);
                    } else {
                        // Claude can try again before every step of a turn.
                        self.transcript.complete(&line, &line, events);
                    }
                }
                "status" if v["status"] == "compacting" => {
                    events.emit(Signal::Activity("Compacting context".into()));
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
                jiff::Timestamp::now().as_second(),
            ))),
            "stream_event" if top => {
                let e = &v["event"];
                match e["type"].as_str().unwrap_or_default() {
                    "message_start" => {
                        self.current = e["message"]["id"].as_str().unwrap_or("").into()
                    }
                    "content_block_delta" => {
                        // Only the display text returned by Claude. Never ingest
                        // signatures, redacted blocks or child conversations.
                        let key = format!("{}:{}", self.current, e["index"].as_u64().unwrap_or(0));
                        let text = |field: &str| e["delta"][field].as_str().unwrap_or("");
                        match e["delta"]["type"].as_str() {
                            Some("thinking_delta") => {
                                self.summaries.delta(&key, text("thinking"), events)
                            }
                            Some("text_delta") => self.transcript.delta(&key, text("text"), events),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            "user" => {
                for block in list(&v["message"]["content"]) {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    if let Some(id) = block["tool_use_id"].as_str() {
                        let error = block["is_error"] == true;
                        if top {
                            self.running.remove(id);
                            let output = tool_text(&block["content"]);
                            let result = &v["tool_use_result"];
                            if let Some(list) = self.todos.answered(id, error, &output, result) {
                                events.emit(Signal::Todos(list));
                            }
                            events.emit(Signal::Step(StepUpdate {
                                id: id.into(),
                                result: Some((error, output)),
                                ..Default::default()
                            }));
                        }
                        if let Some(file) = self.tools.remove(id)
                            && !error
                        {
                            if let Some(report) = self.tasks.attachment(v) {
                                if report.files.len() < 500 && !report.files.contains(&file) {
                                    report.files.push(file);
                                }
                            } else {
                                events.emit(Signal::File(file));
                            }
                        }
                        self.tasks.launched(v, id, &mut self.runs, events);
                        if self.runs.remove(id) && self.tasks.owner(id).is_none() {
                            events.emit(Signal::Agent {
                                id: id.into(),
                                description: String::new(),
                                status: if error { "failed" } else { "completed" }.into(),
                            });
                        }
                    }
                    if let Some(output) = block["content"].as_str() {
                        let found = locations::find(output, None);
                        events.locations(self.tasks.attachment(v), found);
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
                if top {
                    self.auth_failed = v["error"] == "authentication_failed";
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
                let used = [
                    "input_tokens",
                    "cache_read_input_tokens",
                    "cache_creation_input_tokens",
                    "output_tokens",
                ]
                .iter()
                .filter_map(|k| usage[k].as_u64())
                .fold(0, u64::saturating_add);
                // Claude Code's own messages carry zeros instead of a measurement.
                if top && used > 0 {
                    self.usage.used = Some(used);
                    events.emit(Signal::Usage(self.usage.clone()));
                }
                for part in list(&msg["content"]) {
                    match part["type"].as_str() {
                        Some("thinking") if top => {
                            let id = msg["id"].as_str().unwrap_or("");
                            let text = part["thinking"].as_str().unwrap_or("");
                            let key = self.summaries.streamed(id, text).unwrap_or_else(|| {
                                self.serial += 1;
                                format!("summary:{}", self.serial)
                            });
                            self.summaries.complete(&key, text, events);
                        }
                        Some("text") if top => {
                            let id = msg["id"].as_str().unwrap_or("");
                            let text = part["text"].as_str().unwrap_or("");
                            if let Some(key) = self.transcript.streamed(id, text) {
                                self.transcript.complete(&key, text, events);
                            } else {
                                self.notice(text, events);
                            }
                        }
                        Some("tool_use") => {
                            let name = part["name"].as_str().unwrap_or("Tool");
                            events.emit(Signal::Activity(name.into()));
                            let Some(id) = part["id"].as_str() else {
                                continue;
                            };
                            let input = &part["input"];
                            if top {
                                self.running.insert(id.to_owned());
                                self.todos.called(id, name, input);
                                events.emit(Signal::Step(step(id, name, input)));
                            }
                            if name == "Monitor" || input["run_in_background"] == true {
                                self.tasks.hint(id, name, input);
                            }
                            if matches!(name, "Write" | "Edit" | "MultiEdit" | "NotebookEdit")
                                && let Some(path) = input["file_path"]
                                    .as_str()
                                    .or_else(|| input["notebook_path"].as_str())
                            {
                                self.tools.insert(id.into(), path.into());
                            }
                            if matches!(name, "Agent" | "Task") && self.tasks.owner(id).is_none() {
                                self.runs.insert(id.into());
                                events.emit(Signal::Agent {
                                    id: id.into(),
                                    description: input["description"]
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
                let restored = self.same_process
                    || self.resume.is_some()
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
                if self.usage.used.is_some() {
                    events.emit(Signal::Usage(self.usage.clone()));
                }
                if self.auth_failed
                    && v["api_error_status"].is_null()
                    && (v["terminal_reason"] == "api_error" || v["is_error"] == true)
                {
                    expired_login(events)?;
                }
                check_result(v, events)?;
                if let Some(error) = self.compact_error.take() {
                    bail!(error);
                }
                self.transcript
                    .result(v["result"].as_str().unwrap_or(""), events);
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }
}
#[cfg(any(windows, target_os = "macos"))]
fn attach_servers(
    pipe: &mut Pipe,
    runtime: &Runtime,
    resume: Option<&str>,
    events: &Events,
) -> Result<()> {
    // Send only a dynamic server entry. Nothing is written to the user's
    // Claude settings or passed through process arguments.
    let deadline = Some(Instant::now() + process::at_most(30));
    if runtime.servers.is_empty() {
        return Ok(());
    }
    let mut servers = json!({});
    for (name, host) in &runtime.servers {
        servers[*name] = host.config.clone();
        servers[*name]["type"] = json!("stdio");
    }
    let names: Vec<_> = servers.as_object().unwrap().keys().cloned().collect();
    for (id, request) in [
        ("browser-init", json!({"subtype":"initialize"})),
        (
            "browser-tools",
            json!({"subtype":"mcp_set_servers","servers":servers}),
        ),
    ] {
        pipe.send_owned(json!({"type":"control_request","request_id":id,"request":request}))?;
        loop {
            let frame = pipe.next(deadline, || events.stopped())?;
            // Claude reports a lost conversation before it answers anything.
            let errors = frame["errors"].to_string();
            if resume.is_some_and(|id| lost(Provider::Claude, id, &errors)) {
                bail!(errors);
            }
            let reply = &frame["response"];
            if reply["request_id"] == id {
                ensure!(
                    reply["subtype"] == "success"
                        && (id == "browser-init"
                            || names
                                .iter()
                                .all(|name| list(&reply["response"]["added"]).any(|a| a == name))),
                    "Claude could not enable {}. Check MCP support and permissions.",
                    names.join(", ")
                );
                break;
            }
        }
    }
    Ok(())
}

/// Tools that Claude does not ask about. initd answers for them itself, and
/// only for servers that it has added.
#[cfg(any(windows, target_os = "macos"))]
fn allowed_tools<'a>(servers: impl Iterator<Item = &'a str>) -> Vec<String> {
    let tools = |server: &str| match server {
        "initd_chat" => &["chat_history", "chat_search", "chat_wait"][..],
        "initd_browser" => &crate::browser_tools::TOOLS,
        _ => &[],
    };
    servers
        .flat_map(|s| tools(s).iter().map(move |tool| format!("mcp__{s}__{tool}")))
        .collect()
}

pub(super) fn run(t: &Turn, mut cmd: Command, events: &Events, mut runtime: Runtime) -> Result<()> {
    configure(t, &mut cmd);
    #[cfg(any(windows, target_os = "macos"))]
    {
        let allowed = allowed_tools(runtime.servers.iter().map(|(name, _)| *name));
        if !allowed.is_empty() {
            cmd.arg("--allowedTools").args(allowed);
        }
    }
    let mut pipe = Pipe::spawn(&mut cmd)?;
    #[cfg(any(windows, target_os = "macos"))]
    attach_servers(&mut pipe, &runtime, t.resume.as_deref(), events)?;
    let message = prompt(t)?;
    let mut stream = Stream {
        prompt: message["uuid"].as_str().unwrap().into(),
        requested_auto: t.profile.mode == "auto",
        resume: t.resume.clone(),
        compact: t.compact,
        ..Default::default()
    };
    ensure!(!events.stopped(), "Stopped");
    pipe.send_owned(message)?;
    let mut requests = Requests::default();
    let mut waking = false;
    let mut stopping = HashMap::new();
    let mut pending: Option<String> = None;
    let mut held: Option<(Instant, Value)> = None;
    loop {
        // A result for the original prompt may arrive before Claude starts
        // the correction. Keep the queue closed during this handoff.
        let v = if held
            .as_ref()
            .is_some_and(|(at, _)| pending.is_none() || at.elapsed() >= Duration::from_secs(3))
            && !events.stopped()
        {
            pending = None;
            held.take().unwrap().1
        } else {
            match runtime.next(
                &mut pipe,
                &mut requests,
                events,
                stream.tasks.live(),
                waking,
            ) {
                Err(_) if events.stopped() => {
                    pipe.interrupt(
                        json!({"type":"control_request","request_id":"stop","request":{"subtype":"interrupt"}}),
                        |v| v["type"] == "result" || v["response"]["request_id"] == "stop",
                    );
                    bail!("Stopped");
                }
                Err(error) if error.is::<process::Closed>() && held.is_some() => {
                    pending = None;
                    held.take().unwrap().1
                }
                Err(error) => return Err(error),
                Ok(Input::Frame(v)) => v,
                Ok(Input::Tick) => continue,
                Ok(Input::End) => break,
                Ok(Input::Steer(steer)) => {
                    if stream.compact
                        || !stream.started
                        || stream.prompt != steer.turn
                        || pending.is_some()
                    {
                        events.emit(Signal::SteerReceipt {
                            id: steer.id,
                            read: false,
                        });
                        continue;
                    }
                    pipe.send_owned(json!({"type":"user","uuid":steer.id,"priority":"next",
                    "message":{"role":"user","content":steer.text}}))?;
                    pending = Some(steer.id);
                    continue;
                }
                Ok(Input::Stop(target)) => {
                    if stream.tasks.current(&target) && !stopping.values().any(|t| t == &target) {
                        let id = uuid::Uuid::new_v4().to_string();
                        pipe.send_owned(json!({"type":"control_request", "request_id":id,
                        "request":{"subtype":"stop_task","task_id":target.id}}))?;
                        stopping.insert(id, target);
                    }
                    continue;
                }
                Ok(Input::Submit(next)) => {
                    let message = prompt(&next)?;
                    stream.reset_turn(Some(
                        message["uuid"]
                            .as_str()
                            .context("Missing prompt ID")?
                            .into(),
                    ));
                    stream.compact = next.compact;
                    stream.resume = next.resume;
                    stream.requested_auto = next.profile.mode == "auto";
                    ensure!(!events.stopped(), "Stopped");
                    pipe.send_owned(message)?;
                    events.emit(Signal::Foreground);
                    continue;
                }
            }
        };
        if runtime.foreground && v["parent_tool_use_id"].is_null() {
            let lifecycle = v["type"] == "command_lifecycle";
            let echoed = |key: &str| {
                v["user_message_uuid"] == key
                    || v["user_message_uuids"]
                        .as_array()
                        .is_some_and(|ids| ids.iter().any(|id| id == key))
            };
            let started =
                lifecycle && v["command_uuid"] == stream.prompt && v["state"] == "started";
            if (started || (!stream.started && v["type"] == "assistant" && echoed(&stream.prompt)))
                && !stream.compact
            {
                stream.started = true;
                events.emit(Signal::SteerReady(stream.prompt.clone()));
            }
            if let Some(id) = pending.as_ref() {
                let own = lifecycle && v["command_uuid"] == *id;
                let read = own && v["state"] == "started"
                    || (v["type"] == "result" || v["type"] == "assistant" || v["type"] == "user")
                        && echoed(id);
                if read {
                    let id = pending.take().unwrap();
                    // A merged result can identify either prompt. A held result
                    // already closed the previous native turn.
                    if held.take().is_some() {
                        stream.accepted_prompts.clear();
                    } else {
                        stream.accepted_prompts.insert(stream.prompt.clone());
                    }
                    stream.prompt = id.clone();
                    events.emit(Signal::SteerReceipt {
                        id: id.clone(),
                        read: true,
                    });
                    events.emit(Signal::SteerReady(id));
                } else if own
                    && matches!(
                        v["state"].as_str(),
                        Some("cancelled" | "canceled" | "discarded" | "refused" | "dropped")
                    )
                {
                    events.emit(Signal::SteerReceipt {
                        id: pending.take().unwrap(),
                        read: false,
                    });
                } else if v["type"] == "result"
                    && stream.matches_result(&v)
                    && v["subtype"] == "success"
                    && v["is_error"] != true
                    && (v["user_message_uuid"].is_string() || v["user_message_uuids"].is_array())
                {
                    held = Some((Instant::now(), v));
                    continue;
                }
            }
        }
        match v["type"].as_str() {
            Some("control_response") => {
                let r = &v["response"];
                if let Some(id) = r["request_id"].as_str()
                    && let Some(target) = stopping.remove(id)
                    && r["subtype"] != "success"
                    && stream.tasks.current(&target)
                {
                    events.emit(Signal::Notice("Claude could not stop that agent. You can stop the provider session in Agents.".into()));
                }
                continue;
            }
            Some("control_cancel_request") => {
                requests.withdraw_matching(events, |_, id| *id == v["request_id"]);
                continue;
            }
            Some("control_request") => {
                match control(t, &v, &mut requests, events, &stream.tasks)? {
                    Some(response) => pipe.send_owned(response)?,
                    None => stream.keep_plan(&v, events),
                }
                continue;
            }
            _ => {}
        }
        let top = v["parent_tool_use_id"].is_null();
        let result = top && v["type"] == "result";
        let foreign = stream.background_result(&v);
        if foreign {
            requests.withdraw(events, "", None);
            requests.waiting_for_model(true);
        }
        let outcome = stream.receive(&v, events);
        if requests.pending() && v["type"] == "system" {
            stream.tasks.withdraw_finished(events, &mut requests);
        }
        if !runtime.foreground && result && !foreign {
            let error = outcome.err().map(|e| e.to_string());
            events.emit(Signal::Wake(error));
            stream.reset_turn(None);
            stream.tasks.wake_due = false;
            runtime.received_wake();
            waking = false;
            continue;
        }
        if matches!(outcome, Ok(true)) || (outcome.is_err() && result && stream.matches_result(&v))
        {
            let keep = stream.tasks.live() || stream.tasks.wake_due;
            if !runtime.detach(events, &mut requests, keep, outcome.map(|_| ()))? {
                break;
            }
            pending = None;
            stream.tasks.detach();
            if std::mem::take(&mut stream.tasks.wake_due) {
                runtime.notification();
            }
            stream.reset_turn(None);
            continue;
        }
        outcome?;
        if !runtime.foreground && std::mem::take(&mut stream.tasks.wake_due) {
            runtime.notification();
        }
        if !runtime.foreground {
            stream.tasks.detach();
            if foreign {
                waking = false;
            }
        }
        if result
            && runtime.foreground
            && runtime.reused
            && v["origin"]["kind"] == "task-notification"
            && !stream.matches_result(&v)
        {
            // The provider woke the parent while our next prompt was queued.
            // That result is a separate report, never a foreground completion.
            if !stream.started {
                // Only the result can be attributed with certainty. Record
                // its model counters without consuming the queued prompt ID.
                let mut wake = Stream {
                    listening: true,
                    same_process: true,
                    model: stream.model.clone(),
                    usage: stream.usage.clone(),
                    ..Default::default()
                };
                let error = wake.receive(&v, events).err().map(|e| e.to_string());
                events.emit(Signal::Wake(error));
            } else {
                let error = check_result(&v, events).err();
                events.emit(Signal::Report(runtime::Report {
                    failed: error.is_some(),
                    text: error
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| v["result"].as_str().unwrap_or("").into()),
                    ..Default::default()
                }));
            }
            stream.tasks.wake_due = false;
            runtime.received_wake();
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
        if progress && top {
            if !runtime.foreground && v["type"] != "user" {
                waking = true;
            }
            requests.waiting_for_model(stream.running.is_empty());
        }
    }
    stream.tasks.flush_reports(events);
    if t.suggest && !runtime.reused && runtime.foreground {
        super::suggestion::claude(&mut pipe, events, t, stream.session.as_deref());
    }
    pipe.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn claude_leaves_the_questions_about_shared_tools_to_initd() {
        assert!(allowed_tools(["initd_code", "other"].into_iter()).is_empty());
        let tools = allowed_tools(["initd_chat", "initd_browser"].into_iter());
        assert_eq!(tools.len(), 3 + crate::browser_tools::TOOLS.len());
        assert!(tools.contains(&"mcp__initd_browser__click".into()));
    }
    #[test]
    fn a_plugin_is_listed_once_whether_it_has_a_server_or_not() {
        let init = json!({
            "mcp_servers": [
                {"name":"plugin:notes:search","status":"connected"},
                {"name":"plug\nin","status":"disabled"},
                {"name":"new","status":"resting"},
                {"status":"failed"},
                {"name":""},
            ],
            "plugins": [{"name":"notes","path":"/n"}, {"name":"review","path":"/r"}, {}],
        });
        let expected = [
            ("plugin:notes:search", Link::Connected),
            ("plug in", Link::Off),
            ("new", Link::Unclear),
            ("review", Link::Loaded),
        ];
        let expected = expected.map(|(name, link)| (name.to_owned(), link));
        assert_eq!(connectors(&init), expected);
        assert_eq!(connectors(&json!({})), []);
    }

    #[test]
    fn a_tool_says_whether_it_only_reads() {
        let input = json!({"file_path":"/shop/reading list.md","command":"ls","pattern":"x"});
        for name in ["Read", "Grep", "Glob", "WebSearch", "WebFetch"] {
            assert!(step("1", name, &input).reads, "{name}");
        }
        for name in [
            "Edit",
            "Write",
            "Bash",
            "Task",
            "TodoWrite",
            "mcp__db__read",
        ] {
            assert!(!step("1", name, &input).reads, "{name}");
        }
    }

    #[test]
    fn typed_login_failure_waits_for_matching_result() {
        let cancel = AtomicBool::new(false);
        let invalid = std::cell::Cell::new(false);
        let send = |event| {
            if matches!(event, Signal::SignInRequired) {
                invalid.set(true)
            }
        };
        let events = Events::new(&send, &cancel);
        let mut stream = Stream {
            prompt: "active".into(),
            started: true,
            ..Default::default()
        };
        let error = json!({"type":"assistant","error":"authentication_failed"});
        let result = json!({"type":"result","user_message_uuid":"active","is_error":true,"terminal_reason":"api_error"});
        let peer = json!({"type":"result","origin":{"kind":"peer"},"is_error":true,"terminal_reason":"api_error"});
        for frame in [&error, &peer] {
            assert!(!stream.receive(frame, &events).unwrap());
            assert!(!invalid.get());
        }
        assert!(
            stream
                .receive(&result, &events)
                .unwrap_err()
                .to_string()
                .contains("claude auth login")
        );
        assert!(invalid.replace(false));
        // Neither the next turn nor a retry that got past the sign-in is blamed on it.
        stream.reset_turn(Some("active".into()));
        assert!(stream.receive(&result, &events).is_err());
        let retry = json!({"type":"system","subtype":"api_retry"});
        for frame in [&error, &retry] {
            assert!(!stream.receive(frame, &events).unwrap());
        }
        assert!(stream.receive(&result, &events).is_err());
        assert!(!invalid.get());
    }
    #[test]
    fn malformed_success_cannot_hide_a_limit_or_error() {
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| {}, &cancel);
        let mut v = json!({"subtype":"success","api_error_status":"429"});
        assert!(
            check_result(&v, &events)
                .unwrap_err()
                .to_string()
                .contains("usage limit")
        );
        v["api_error_status"] = json!({});
        assert!(check_result(&v, &events).is_err());
        v["api_error_status"] = Value::Null;
        v["is_error"] = json!("true");
        assert!(check_result(&v, &events).is_err());
    }
    #[test]
    fn only_a_rejected_login_invalidates_the_cached_sign_in() {
        let cancelled = AtomicBool::new(false);
        let status = |code: u16| json!({"api_error_status":code});
        // Older versions only say it in words.
        let words = |text: &str| json!({"terminal_reason":"api_error","result":text});
        for (mut result, rejected) in [
            (status(401), true),
            (status(403), false),
            (status(429), false),
            (status(529), false),
            (words("Failed to authenticate: token revoked"), true),
            (words("OAuth session expired · Please run /login"), true),
            (words("Prompt is too long"), false),
        ] {
            let invalid = std::cell::Cell::new(false);
            let send = |event| {
                if matches!(event, Signal::SignInRequired) {
                    invalid.set(true);
                }
            };
            let events = Events::new(&send, &cancelled);
            result["type"] = json!("result");
            result["subtype"] = json!("error_during_execution");
            assert!(check_result(&result, &events).is_err());
            assert_eq!(invalid.get(), rejected, "{result}");
        }
    }

    #[test]
    fn a_run_grant_is_offered_only_when_all_of_it_can_be_read() -> Result<()> {
        let t = crate::provider::tests::sample_turn(Provider::Claude);
        let covers = |request: Value| -> Result<Option<String>> {
            let seen = std::cell::RefCell::new(None);
            let record = |s| {
                if let Signal::Ask(asked) = s {
                    seen.replace(Some(asked.covers));
                }
            };
            let cancel = AtomicBool::new(false);
            let events = Events::new(&record, &cancel);
            let mut frame = json!({"request_id":"q","request":{"subtype":"can_use_tool",
                "tool_name":"Bash","input":{"command":"cargo test"}}});
            for (key, value) in request.as_object().unwrap() {
                frame["request"][key] = value.clone();
            }
            control(
                &t,
                &frame,
                &mut Requests::default(),
                &events,
                &Default::default(),
            )?;
            seen.take().context("Never asked")
        };
        let allow = |rules: Value| json!({"type":"addRules","behavior":"allow","destination":"userSettings","rules":rules});
        let cargo = allow(json!([{"toolName":"Bash","ruleContent":"cargo test:*"}]));
        let mode = json!({"type":"setMode","mode":"acceptEdits","destination":"session"});
        let issue = allow(json!([{"toolName":"mcp__github__get_issue"}]));
        assert_eq!(
            covers(json!({"permission_suggestions":[mode, cargo, issue]}))?.as_deref(),
            Some("Bash(cargo test:*), mcp__github__get_issue")
        );
        let mut deny = cargo.clone();
        deny["behavior"] = json!("deny");
        let mut replace = cargo.clone();
        replace["type"] = json!("replaceRules");
        let rule = |tool: Value, content: Value| {
            allow(json!([{"toolName":"Read"}, {"toolName":tool,"ruleContent":content}]))
        };
        for request in [
            json!({}),
            json!({"permission_suggestions":[mode, {"type":"addDirectories","directories":["/"]}]}),
            json!({"permission_suggestions":[deny, replace]}),
            json!({"permission_suggestions":[rule(json!(""), json!("ls"))]}),
            json!({"permission_suggestions":[rule(json!("Bash(ls), Read"), json!("rm:*"))]}),
            json!({"permission_suggestions":[rule(json!("Bash"), json!(""))]}),
            json!({"permission_suggestions":[rule(json!("Bash"), json!(["ls"]))]}),
            json!({"permission_suggestions":[rule(json!("Bash"), json!("ls\nrm:*"))]}),
            json!({"permission_suggestions":[rule(json!("Bash"), json!("rm:*\u{1b}[2K\rls"))]}),
            json!({"permission_suggestions":[rule(json!("Bash"), json!("ls \u{202e}*:mr"))]}),
            json!({"permission_suggestions":[rule(json!("Bash"), json!("l".repeat(300)))]}),
            json!({"permission_suggestions":vec![cargo.clone(); 20]}),
            json!({"permission_suggestions":[cargo],"suppress_always_allow_rule":true}),
            json!({"permission_suggestions":[cargo],"suppressAlwaysAllowRule":true}),
            json!({"permission_suggestions":[cargo],"managed_rules_only":true}),
            json!({"permission_suggestions":[cargo],"tool_name":"ExitPlanMode"}),
            json!({"permission_suggestions":[cargo],"tool_name":"AskUserQuestion",
                "input":{"questions":[{"question":"Which?"}]}}),
        ] {
            assert_eq!(covers(request.clone())?, None, "{request}");
        }
        Ok(())
    }

    fn arguments(t: &Turn) -> Vec<String> {
        let mut cmd = cli(&t.exe);
        configure(t, &mut cmd);
        cmd.get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn prompt_size_and_permissions() -> Result<()> {
        let mut t = crate::provider::tests::sample_turn(Provider::Claude);
        let wire = prompt(&t)?;
        assert_eq!(wire["message"]["content"], "user\n");
        let bytes = serde_json::to_vec(&wire)?.len() + 1;
        println!("Claude user · {bytes} bytes including newline");
        assert!(bytes < 160);
        for &(mode, _) in Provider::Claude.modes() {
            t.profile.mode = mode.into();
            let args = arguments(&t);
            assert!(args.windows(2).any(|s| s == ["--permission-mode", mode]));
            // Without these, no approval reaches the chat and no text streams.
            assert!(
                args.windows(2)
                    .any(|s| s == ["--permission-prompt-tool", "stdio"])
            );
            assert!(args.iter().any(|arg| arg == "--include-partial-messages"));
            assert!(args.windows(2).any(|s| s == ["--add-dir", "b"]));
            assert!(args.windows(2).any(|s| s == ["--resume", "previous"]));
            let note = crate::model::folder_context(&t.folders).unwrap();
            assert!(
                args.windows(2)
                    .any(|s| s == ["--append-system-prompt", &note])
            );
            assert!(!args.iter().any(|arg| arg == "--system-prompt"));
        }
        t.folders.truncate(1);
        for resume in [None, Some("previous".to_owned())] {
            t.resume = resume;
            assert!(
                !arguments(&t)
                    .iter()
                    .any(|arg| arg.contains("system-prompt"))
            );
        }
        Ok(())
    }
    #[test]
    fn a_chosen_model_and_its_options_reach_claude() {
        let mut t = crate::provider::tests::sample_turn(Provider::Claude);
        let sent = |t: &Turn| {
            let args = arguments(t);
            ["--model", "--effort", "--autocompact", "--settings"].map(|flag| {
                let at = args.iter().rposition(|arg| arg == flag)?;
                Some(args[at + 1].clone())
            })
        };
        for unset in ["", "default"] {
            t.profile.model = unset.into();
            let settings = r#"{"fastMode":false}"#.to_owned();
            assert_eq!(sent(&t), [None, None, None, Some(settings)]);
        }
        t.profile.model = "opus".into();
        t.profile.effort = "high".into();
        t.profile.compact = Some(150_000);
        t.fast = Some("fastMode".into());
        assert_eq!(
            sent(&t),
            ["opus", "high", "150000", r#"{"fastMode":true}"#].map(|s| Some(s.to_owned()))
        );
    }

    #[test]
    fn a_result_is_metered_for_its_own_turn_and_model() -> Result<()> {
        let cancel = AtomicBool::new(false);
        // From 2.1.280 a resumed conversation reports what it cost before.
        for (resume, version, restored) in [
            (None, "2.1.332", false),
            (Some("s"), "2.1.279", false),
            (Some("s"), "2.1.280", true),
        ] {
            let reports = std::cell::RefCell::new(vec![]);
            let window = std::cell::Cell::new(None);
            let record = |signal| match signal {
                Signal::ClaudeUsage(report) => reports.borrow_mut().push(report),
                Signal::Usage(usage) => window.set(usage.limit),
                _ => {}
            };
            let events = Events::new(&record, &cancel);
            let mut stream = Stream {
                resume: resume.map(str::to_owned),
                ..Default::default()
            };
            let reply = |uuid: &str, id: &str, output: u64| {
                json!({"type":"assistant","uuid":uuid,"message":{"id":id,"content":[],
                    "usage":{"input_tokens":10,"output_tokens":output}}})
            };
            // Each block of a message repeats its counters so far.
            for frame in [
                json!({"type":"system","subtype":"init","session_id":"s","model":"opus[1m]",
                    "claude_code_version":version}),
                reply("1", "a", 1),
                reply("2", "a", 5),
                reply("3", "b", 5),
            ] {
                stream.receive(&frame, &events)?;
            }
            let result = json!({"type":"result","subtype":"success","result":"Done","total_cost_usd":0.5,
                "modelUsage":{"opus":{"inputTokens":20,"outputTokens":10,"contextWindow":1_000_000},
                    "haiku":{"inputTokens":1,"outputTokens":1,"contextWindow":200_000}}});
            assert!(stream.receive(&result, &events)?);
            stream.reset_turn(Some("next".into()));
            assert!(stream.receive(&result, &events)?);
            let [first, next] = &reports.take()[..] else {
                panic!("Expected one report for each turn")
            };
            assert_eq!(first.turn.unwrap().total(), 30);
            assert!(next.turn.is_none());
            assert_eq!(
                (first.usd, first.restored),
                (Some(0.5), restored),
                "{version}"
            );
            assert!(next.restored, "The same process keeps counting");
            assert_eq!(window.get(), Some(1_000_000));
        }
        Ok(())
    }

    #[test]
    fn a_turn_that_did_not_get_auto_says_so_once() -> Result<()> {
        let cancel = AtomicBool::new(false);
        for (requested, granted, notices) in [
            (true, "default", 1),
            (true, "auto", 0),
            (false, "default", 0),
        ] {
            let said = std::cell::Cell::new(0);
            let count = |signal| {
                if matches!(signal, Signal::Notice(text) if text.contains("Auto is unavailable")) {
                    said.set(said.get() + 1);
                }
            };
            let events = Events::new(&count, &cancel);
            let mut stream = Stream {
                requested_auto: requested,
                ..Default::default()
            };
            let init = json!({"type":"system","subtype":"init","permissionMode":granted});
            stream.receive(&init, &events)?;
            stream.receive(&init, &events)?;
            assert_eq!(said.get(), notices, "{requested} {granted}");
        }
        Ok(())
    }

    // An agent that has already finished, and one that is still running.
    fn agents(events: &Events) -> tasks::Tasks {
        let mut tasks = tasks::Tasks::default();
        for frame in [
            json!({"subtype":"task_started","task_id":"done","description":"Earlier"}),
            json!({"subtype":"task_notification","task_id":"done","status":"completed"}),
            json!({"subtype":"task_started","task_id":"live","description":"Review"}),
        ] {
            tasks.receive(&frame, &mut HashSet::new(), events);
        }
        tasks
    }

    #[test]
    fn a_request_nobody_can_answer_is_declined_without_asking() -> Result<()> {
        let mut t = crate::provider::tests::sample_turn(Provider::Claude);
        let cancel = AtomicBool::new(false);
        let events = Events::new(
            &|signal| assert!(!matches!(signal, Signal::Ask(_))),
            &cancel,
        );
        let tasks = agents(&events);
        let mut queue = Requests::default();
        let edit = json!({"subtype":"can_use_tool","tool_name":"Edit",
            "input":{"file_path":"a.txt"},"tool_use_id":"call"});
        let with = |field: &str, value: Value| {
            let mut request = edit.clone();
            request[field] = value;
            request
        };
        // A provider can give both identifiers. An unfamiliar agent name
        // must not hide a task we already know has finished.
        let mut finished = with("task_id", json!("done"));
        finished["agent_id"] = json!("other");
        let deny = json!({"behavior":"deny","message":"Request declined","toolUseID":"call"});
        for (mode, request, expected) in [
            ("dontAsk", edit.clone(), &deny),
            ("manual", with("agent_id", json!("done")), &deny),
            ("manual", finished, &deny),
            ("manual", with("subtype", json!("unknown")), &deny),
            ("manual", with("tool_name", json!(" ")), &deny),
            ("manual", with("input", Value::Null), &deny),
            (
                "manual",
                json!({"subtype":"elicitation","mcp_server_name":"shop","message":"Card number?"}),
                &json!({"action":"cancel"}),
            ),
        ] {
            t.profile.mode = mode.into();
            let v = json!({"type":"control_request","request_id":"r","request":request});
            let reply = control(&t, &v, &mut queue, &events, &tasks)?.context("asked")?;
            assert_eq!(reply["response"]["response"], *expected, "{v}");
            assert_eq!(reply["response"]["request_id"], "r");
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn approvals_show_the_whole_call_and_return_the_choice() -> Result<()> {
        let t = crate::provider::tests::sample_turn(Provider::Claude);
        let shown = std::cell::RefCell::new(None);
        let show = |signal| {
            if let Signal::Ask(request) = signal {
                shown.replace(Some(request));
            }
        };
        let cancel = AtomicBool::new(false);
        let events = Events::new(&show, &cancel);
        let tasks = agents(&events);
        let mut queue = Requests::default();
        // Echoes what Claude would read.
        let mut pipe = Pipe::spawn(&mut process::command(Path::new("/bin/cat")))?;
        let edit = json!({"file_path":"a\u{202e}.rs"});
        for (tool, input, action, detail, plan) in [
            (
                "Bash",
                json!({"command":"make \\\n\tall\u{1b}\u{202e}\n","description":"Build\nit","timeout":9}),
                "Allow once",
                "Bash\nmake \\\n\\tall\\u{1b}\\u{202e}\n\n\ndescription: \"Build\\nit\"\ntimeout: 9",
                None,
            ),
            // Blank lines could push the rest out of sight.
            (
                "Bash",
                json!({"command":format!("ls\n\n\nmake\n\n\n \t\n{}rm -r x", "\n".repeat(3))}),
                "Allow once",
                "Bash\nls\n\n\nmake\n\n\\n \\t\\n\\n\\n\nrm -r x",
                None,
            ),
            // A command that is no text is shown as it came.
            (
                "Bash",
                json!({"command":["make"]}),
                "Allow once",
                "Bash\n{\n  \"command\": [\n    \"make\"\n  ]\n}",
                None,
            ),
            (
                "Edit",
                edit,
                "Allow once",
                "Edit\n{\n  \"file_path\": \"a\\u{202e}.rs\"\n}",
                None,
            ),
            (
                "ExitPlanMode",
                json!({"plan":"# Ship\n\nit\u{202e}.","allowedPrompts":[]}),
                "Approve plan and exit plan mode",
                "ExitPlanMode\nallowedPrompts: []",
                Some("# Ship\n\nit\\u{202e}."),
            ),
            // Written on Windows, with the spaces of a French or a Japanese text.
            (
                "ExitPlanMode",
                json!({"plan":"Coût\u{202f}: 5\u{a0}000\u{3000}€\r\n\r\n```\r\nmake\r\n```\r\nNon\r."}),
                "Approve plan and exit plan mode",
                "ExitPlanMode",
                Some("Coût\u{202f}: 5\u{a0}000\u{3000}€\n\n```\nmake\n```\nNon\\r."),
            ),
            // Without a plan there is nothing else to show it.
            (
                "ExitPlanMode",
                json!({"plan":" "}),
                "Approve plan and exit plan mode",
                "ExitPlanMode\n{\n  \"plan\": \" \"\n}",
                None,
            ),
        ] {
            let v = json!({"type":"control_request","request_id":"r","request":{"input":input,
                "subtype":"can_use_tool","tool_name":tool,"tool_use_id":"call","agent_id":"live"}});
            for (reply, mut expected) in [
                (
                    Reply::Approve,
                    json!({"behavior":"allow","updatedInput":input}),
                ),
                (
                    Reply::Decline,
                    json!({"behavior":"deny","message":"Request declined"}),
                ),
                (
                    Reply::DeclineWith("Use make 4".into()),
                    json!({"behavior":"deny","message":"Request declined: Use make 4"}),
                ),
            ] {
                expected["toolUseID"] = json!("call");
                assert!(control(&t, &v, &mut queue, &events, &tasks)?.is_none());
                let request = shown.take().unwrap();
                let detail = format!("Agent · Review\n{detail}");
                assert_eq!((request.action, &request.detail), (action, &detail));
                assert_eq!(request.plan.as_deref(), plan);
                request.respond(reply);
                let sent = loop {
                    if let Some(v) = queue.poll(&mut pipe, &events)? {
                        break v;
                    }
                };
                assert_eq!(
                    sent,
                    json!({"type":"control_response","response":{"request_id":"r",
                        "subtype":"success","response":expected}})
                );
            }
        }
        Ok(())
    }

    #[test]
    fn a_plan_in_the_reply_does_not_replace_an_answer_only_the_result_holds() -> Result<()> {
        let said = std::cell::RefCell::new(String::new());
        let send = |signal| match signal {
            Signal::Delta(text) => said.borrow_mut().push_str(&text),
            Signal::Replace(text) => drop(said.replace(text)),
            _ => {}
        };
        let cancel = AtomicBool::new(false);
        let events = Events::new(&send, &cancel);
        let mut stream = Stream::default();
        let plan = json!({"request_id":"r","request":{"tool_name":"ExitPlanMode","input":{"plan":"Ship it."}}});
        stream.keep_plan(&plan, &events);
        let result = json!({"type":"result","subtype":"success","result":"Shipped."});
        assert!(stream.receive(&result, &events)?);
        events.flush();
        assert_eq!(*said.borrow(), "Ship it.\n\nShipped.");
        Ok(())
    }

    #[test]
    fn freehand_keeps_user_text_and_permissions() -> Result<()> {
        let mut t = crate::provider::tests::sample_turn(Provider::Claude);
        t.profile.freehand = true;
        t.profile.freehand_meter = "prior meter".into();
        let instructions = format!(
            "{}\n{}",
            t.profile.freehand_instructions().unwrap(),
            crate::model::folder_context(&t.folders).unwrap()
        );
        for &(mode, _) in t.provider.modes() {
            t.profile.mode = mode.into();
            let args = arguments(&t);
            assert!(
                args.windows(2)
                    .any(|s| s == ["--system-prompt", &instructions])
            );
            assert!(
                args.windows(2)
                    .any(|s| s == ["--system-prompt-snapshot", "off"])
            );
            assert!(args.windows(2).any(|s| s == ["--tools", "Bash"]));
            assert!(args.iter().any(|a| a == "--strict-mcp-config"));
            assert!(args.windows(2).any(|s| s == ["--permission-mode", mode]));
            assert!(args.windows(2).any(|s| s == ["--resume", "previous"]));
        }
        assert_eq!(prompt(&t)?["message"]["content"], "user\n");
        t.compact = true;
        assert_eq!(prompt(&t)?["message"]["content"], "/compact");
        Ok(())
    }
    #[test]
    fn malformed_catalogue_rows_do_not_hide_valid_models() {
        let options = models(
            &json!({"models":[null,{"value":"  "},{"value":42},{"value":"ok","displayName":" "}]}),
        );
        assert_eq!(options.len(), 1);
        assert_eq!(options[0].id, "ok");
        assert_eq!(options[0].name, "ok");
    }
    #[test]
    fn alias_versions_are_display_only_and_require_a_matching_description() {
        let m = models(&json!({"models":[
            {"value":"opus","displayName":"Opus","description":"Opus 5.6 · For complex work","supportedEffortLevels":["low","medium","high","xhigh","max"],"supportsAutoMode":true},
            {"value":"sonnet","displayName":"Sonnet","description":"Sonnet 5.6 · Simple tasks"},
            {"value":"default","displayName":"Default","description":"Use the default model (currently Opus 5.6)"},
            {"value":"custom","displayName":"Custom","description":"Custom 5.6-preview"},
            {"value":"future","displayName":"Future 6.0","description":"Future 6.0 · Other"}
        ]}));
        assert_eq!(
            m.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["Opus 5.6", "Sonnet 5.6", "Default", "Custom", "Future 6.0"]
        );
        assert_eq!(m[0].id, "opus");
        assert_eq!(m[1].id, "sonnet");
        assert!(m[0].auto && m[0].fast.is_none());
        assert_eq!(m[0].efforts, ["low", "medium", "high", "xhigh", "max"]);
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
        p.effort = "max".into();
        for (model, offered) in [("opus", true), ("other", false)] {
            p.model = model.into();
            assert_eq!(p.check(Provider::Claude, &m, false).is_ok(), offered);
        }
    }
}
