#[cfg(test)]
mod chat_details;
pub mod claude;
pub mod codex;
pub(crate) mod consultation;
pub mod interaction;
#[cfg(test)]
mod recordings;
pub(crate) mod runtime;
pub(crate) mod setup;
mod suggestion;
mod todos;
mod transcript;
use crate::{
    locations::{self, Location},
    model::{Connector, Draft, Link, Model, Profile, Provider, Usage},
    process::{self, Pipe},
};
use anyhow::{Context, Result, bail, ensure};
use interaction::{Question, Reply, Requests};
use runtime::{Input, Runtime, Target};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    time::{Duration, Instant},
};
use transcript::Transcript;

#[derive(Default, Clone)]
pub struct Installation {
    pub exe: PathBuf,
    pub fingerprint: Option<process::Fingerprint>,
    pub version: String,
    pub models: Vec<Model>,
    pub commands: Vec<String>,
    pub signed_in: bool,
    pub notice: String,
}
impl Installation {
    pub(crate) fn unchanged(&self) -> bool {
        self.fingerprint.is_some() && self.fingerprint == process::fingerprint(&self.exe)
    }

    pub fn bundled(&self) -> bool {
        self.exe.to_string_lossy().contains(".app/Contents/")
            || self
                .fingerprint
                .as_ref()
                .is_some_and(|stamp| stamp.target.to_string_lossy().contains(".app/Contents/"))
    }
}
pub fn inspect(p: Provider, exe: PathBuf) -> Result<Installation> {
    let dir = tempfile::tempdir()?;
    let cancel = AtomicBool::new(false);
    let mut info = setup::probe(p, exe, dir.path(), &cancel)?;
    let check = |info: &Installation| -> Result<()> {
        ensure!(
            info.unchanged(),
            "{} CLI changed during the check. Check again in Providers.",
            p.name()
        );
        Ok(())
    };
    // Each command may trigger a self-update. Stop before invoking its successor.
    check(&info)?;
    info.signed_in = setup::signed_in(p, &info.exe, dir.path(), &cancel).unwrap_or_else(|e| {
        info.notice = e.to_string();
        false
    });
    check(&info)?;
    if info.signed_in {
        info.models = discover(p, &info.exe, &mut info.commands, || false).unwrap_or_else(|e| {
            info.notice = format!("Model list unavailable · {e}");
            vec![]
        });
        check(&info)?;
    }
    Ok(info)
}

pub(crate) fn cli(exe: &Path) -> Command {
    let mut cmd = process::command(exe);
    // Keep CLI subscription sign-in under provider control. Never fall back
    // to metered API credentials inherited from a development shell.
    for key in [
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "CODEX_API_KEY",
        "CLAUDECODE",
        "CLAUDE_CODE_ENTRYPOINT",
    ] {
        cmd.env_remove(key);
    }
    cmd
}

fn discover(
    p: Provider,
    exe: &Path,
    commands: &mut Vec<String>,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Model>> {
    let dir = tempfile::tempdir()?;
    let mut cmd = cli(exe);
    cmd.current_dir(dir.path());
    let deadline = Some(Instant::now() + process::at_most(30));
    let mut models = vec![];
    match p {
        Provider::Claude => {
            let mut pipe = Pipe::spawn(cmd.args(claude::STREAM).args([
                "--strict-mcp-config",
                "--no-session-persistence",
                "--setting-sources",
                "user",
            ]))?;
            pipe.send_owned(json!({"type":"control_request","request_id":"catalog","request":{"subtype":"initialize"}}))?;
            loop {
                let v = pipe.next(deadline, &cancelled)?;
                if v["response"]["request_id"] == "catalog" {
                    ensure!(
                        v["response"]["subtype"] == "success",
                        "Claude declined model discovery"
                    );
                    let catalog = &v["response"]["response"];
                    models = claude::models(catalog);
                    commands.extend(
                        list(&catalog["commands"])
                            .filter_map(|c| c["name"].as_str().or_else(|| c.as_str()))
                            .map(str::to_owned),
                    );
                    break;
                }
            }
            // Only for show: a CLI that does not know the question still has its models.
            let _ = usual_efforts(&mut pipe, &mut models, &cancelled);
        }
        Provider::Codex => {
            let mut pipe = Pipe::spawn(cmd.args(codex::SERVER))?;
            let mut cursors = std::collections::HashSet::new();
            pipe.send_owned(codex::init())?;
            loop {
                let v = pipe.next(deadline, &cancelled)?;
                if let Some(msg) = v["error"]["message"].as_str() {
                    bail!("{}", process::failure_detail(msg))
                }
                if v["id"] == 1 {
                    pipe.send_owned(json!({"method":"initialized"}))?;
                    pipe.send_owned(codex::request(2, "model/list", json!({"limit":100})))?;
                }
                if v["id"] == 2 {
                    let result = &v["result"];
                    models.extend(codex::models(result));
                    if let Some(cursor) = result["nextCursor"].as_str().filter(|s| !s.is_empty()) {
                        ensure!(
                            cursors.len() < 100 && cursors.insert(cursor.to_owned()),
                            "Invalid model list pagination"
                        );
                        pipe.send_owned(codex::request(
                            2,
                            "model/list",
                            json!({"limit":100,"cursor":cursor}),
                        ))?;
                    } else {
                        break;
                    }
                }
            }
        }
    }
    ensure!(!models.is_empty(), "No models advertised");
    Ok(models)
}

/// The catalog of Claude leaves out which level each model uses by itself. The CLI tells it of
/// the model it is set to, with the settings of the person taken into account. Nothing is saved.
/// Only the names that the CLI knows by heart are asked for, such as `opus`: it looks an exact
/// one up online first, which takes up to two seconds each, so those go without.
fn usual_efforts(
    pipe: &mut Pipe,
    models: &mut [Model],
    cancelled: impl Fn() -> bool,
) -> Result<()> {
    let deadline = Some(Instant::now() + Duration::from_secs(2));
    let mut n = 0;
    let mut ask = |request: Value| -> Result<Value> {
        n += 1;
        let id = format!("effort-{n}");
        pipe.send_owned(json!({"type":"control_request","request_id":id,"request":request}))?;
        loop {
            let mut v = pipe.next(deadline, &cancelled)?;
            if v["response"]["request_id"] == id.as_str() {
                ensure!(v["response"]["subtype"] == "success", "Not supported");
                return Ok(v["response"]["response"].take());
            }
        }
    };
    let known = |m: &&mut Model| !m.efforts.is_empty() && !m.id.starts_with("claude-");
    for model in models.iter_mut().filter(known) {
        ask(json!({"subtype":"set_model","model":model.id}))?;
        let settings = ask(json!({"subtype":"get_settings"}))?;
        model.default_effort = settings["applied"]["effort"]
            .as_str()
            .filter(|level| model.efforts.iter().any(|e| e == level))
            .map(str::to_owned);
    }
    Ok(())
}

pub fn update(p: Provider, installation: &Installation) -> Result<String> {
    run_update(installation, process::locate(p.cli()).as_deref())
}

fn run_update(installation: &Installation, located: Option<&Path>) -> Result<String> {
    let exe = &installation.exe;
    ensure!(
        located == Some(exe.as_path()) && installation.unchanged(),
        "CLI has changed. Check again."
    );
    ensure!(
        !installation.bundled(),
        "Update the app that supplied this bundled CLI"
    );
    let bytes = process::output(cli(exe).arg("update"), 240, 128 * 1024)?;
    Ok(String::from_utf8_lossy(&bytes)
        .trim()
        .chars()
        .take(500)
        .collect())
}

/// The tools of initd that go with a turn, each with what it may reach.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) struct Grants {
    pub browser: Option<crate::browser_tools::Grant>,
    pub code: Option<crate::intelligence::Grant>,
    pub chat: Option<crate::coordination::Grant>,
    pub app: Option<crate::app_tools::Grant>,
}

pub struct Turn {
    pub(crate) suggest: bool,
    pub(crate) guidance: String,
    pub provider: Provider,
    pub exe: PathBuf,
    pub profile: Profile,
    pub fast: Option<String>,
    pub folders: Vec<PathBuf>,
    pub draft: Draft,
    pub resume: Option<String>,
    pub compact: bool,
}
impl Turn {
    fn application_context(&self) -> Option<String> {
        let mut note = crate::model::folder_context(&self.folders).unwrap_or_default();
        if !self.guidance.is_empty() {
            if !note.is_empty() {
                note.push('\n');
            }
            note.push_str(&self.guidance);
        }
        (!note.is_empty()).then_some(note)
    }

    pub(crate) fn run(
        &self,
        cancel: &AtomicBool,
        send: &dyn Fn(Signal),
        control: mpsc::Receiver<runtime::Control>,
        #[cfg(any(windows, target_os = "macos"))] grants: Grants,
    ) -> Result<()> {
        let cwd = self.folders.first().context("No working folder")?;
        let mut cmd = cli(&self.exe);
        cmd.current_dir(cwd);
        let events = Events::new(send, cancel);
        let runtime = Runtime::new(control);
        #[cfg(any(windows, target_os = "macos"))]
        let runtime = {
            let mut runtime = runtime;
            if !self.profile.freehand {
                use crate::browser_tools::{Host, app_host, chat_host, code_host};
                if let Some(grant) = grants.app {
                    runtime.servers.push(("initd_app", app_host(grant)?));
                }
                if let Some(grant) = grants.chat {
                    runtime.servers.push(("initd_chat", chat_host(grant)?));
                }
                if let Some(grant) = grants.browser {
                    let host = Host::start(&grant, self.provider, &self.profile.mode)?;
                    runtime.servers.push(("initd_browser", host));
                }
                if let Some(grant) = grants.code {
                    runtime.servers.push(("initd_code", code_host(grant)?));
                }
            }
            runtime
        };
        ensure!(!events.stopped(), "Stopped");
        let result = match self.provider {
            Provider::Claude => claude::run(self, cmd, &events, runtime),
            Provider::Codex => codex::run(self, cmd, &events, runtime),
        };
        events.flush();
        if let Some(id) = &self.resume
            && let Err(error) = &result
            && lost(self.provider, id, &error.to_string())
        {
            bail!(crate::model::lost_conversation(self.provider));
        }
        result
    }
}

// What the CLIs say when the conversation to resume is gone. Anything else,
// such as another client holding it, leaves it recoverable.
fn lost(p: Provider, id: &str, error: &str) -> bool {
    match p {
        Provider::Claude => error.contains(&format!("No conversation found with session ID: {id}")),
        Provider::Codex => {
            error.contains(&format!("no rollout found for thread id {id}"))
                || error.contains(&format!("session {id} is archived"))
        }
    }
}

// One tool call or command, reported when it starts and again with its
// result. A result alone completes the step that has the same id.
#[derive(Debug, Default)]
pub struct StepUpdate {
    pub id: String,
    pub doing: String,
    pub done: String,
    pub detail: String,
    // Whether it only reads, lists, searches or fetches something.
    pub reads: bool,
    // Whether it failed, and what it printed.
    pub result: Option<(bool, String)>,
}

// The entries of a JSON array. A missing or malformed one has none.
fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

// Keep textual tool results intact, including whitespace. Binary resources
// belong in attachments, never in the text transcript.
fn tool_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| match part["type"].as_str() {
                Some("text" | "inputText" | "outputText") => part["text"].as_str(),
                Some("resource") => part["resource"]["text"].as_str(),
                None => part.as_str().or_else(|| part["text"].as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => value.to_string(),
    }
}

fn file_name(path: &str) -> String {
    let name = Path::new(path).file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

// A command or pattern as a few words on one line.
pub(crate) fn brief(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::model::short(&line, 72)
}

/// More MCP servers or plugins than this are not listed.
const CONNECTORS: usize = 200;
const SIGNED_OUT: &str = "MCP sign-in needed";
const NOT_STARTED: &str = "MCP did not start";

// What a server or hook said about a failure, if it can be shown.
fn reason(text: &str) -> Option<String> {
    let text = process::failure_detail(text);
    (!text.is_empty() && text != process::HIDDEN).then(|| crate::model::short(&text, 200))
}

#[derive(Debug)]
pub enum Signal {
    // Offer only after successful final output. The UI releases the job before
    // the provider samples, and drops the weak target when the draft changes.
    OfferSuggestion(mpsc::SyncSender<std::sync::Weak<std::sync::OnceLock<String>>>),
    SteerReady(String),
    SteerReceipt {
        id: String,
        read: bool,
    },
    SignInRequired,
    Step(StepUpdate),
    // Always the whole list. Empty when there is none, or it is not known.
    Todos(Vec<crate::model::Todo>),
    Thread(String),
    Usage(Usage),
    Model(String),
    ClaudeUsage(crate::usage::ClaudeReport),
    CodexUsage {
        total: Option<crate::usage::Tokens>,
        last: Option<crate::usage::Tokens>,
    },
    Limits(Vec<crate::usage::Window>),
    // The turn fails because of one of these.
    LimitReached,
    Delta(String),
    Replace(String),
    // Provider-published summaries have a separate stream from the answer.
    SummaryDelta(String),
    SummaryReplace(String),
    ToolDelta {
        id: String,
        text: String,
    },
    FollowUp(crate::model::FollowUp),
    Activity(String),
    Notice(String),
    // MCP servers this turn has to do without, and what to do about it.
    Servers {
        state: &'static str,
        names: Vec<String>,
        advice: String,
    },
    // Always the whole list of MCP servers and plugins, with initd's own.
    Connectors(Vec<crate::model::Connector>),
    Detached(Option<String>),
    /// A follow-up is about to go to the provider that is still running.
    Submitting,
    Foreground,
    Rejected(String),
    Wake(Option<String>),
    Target(Target),
    Report(runtime::Report),
    BackgroundResult,
    File(PathBuf),
    Locations(Vec<Location>),
    AgentMoved(String, String),
    Agent {
        id: String,
        description: String,
        status: String,
    },
    Ask(interaction::Request),
    Withdraw(u64),
}
struct Events<'a> {
    send: &'a dyn Fn(Signal),
    cancel: &'a AtomicBool,
    text: std::cell::RefCell<String>,
    last: std::cell::Cell<Option<Instant>>,
}
impl<'a> Events<'a> {
    fn new(send: &'a dyn Fn(Signal), cancel: &'a AtomicBool) -> Self {
        Self {
            send,
            cancel,
            text: Default::default(),
            last: Default::default(),
        }
    }
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    fn flush(&self) {
        let text = self.text.take();
        if !text.is_empty() {
            self.last.set(Some(Instant::now()));
            (self.send)(Signal::Delta(text));
        }
    }
    // Links found by detached work belong to its report, not to the answer.
    fn locations(&self, report: Option<&mut runtime::Report>, found: Vec<Location>) {
        if let Some(report) = report {
            let room = 24usize.saturating_sub(report.locations.len());
            report.locations.extend(found.into_iter().take(room));
        } else if !found.is_empty() {
            self.emit(Signal::Locations(found));
        }
    }
    fn emit(&self, v: Signal) {
        // Paint the first token immediately, then batch small fragments for
        // one UI frame. Preserve ordering across permissions and completion.
        match v {
            Signal::Delta(text) => {
                self.text.borrow_mut().push_str(&text);
                if self
                    .last
                    .get()
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(25))
                    || self.text.borrow().len() >= 8192
                {
                    self.flush();
                }
            }
            Signal::Replace(_) | Signal::BackgroundResult => {
                self.text.borrow_mut().clear();
                (self.send)(v);
            }
            _ => {
                self.flush();
                (self.send)(v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn sample_turn(provider: Provider) -> Turn {
        Turn {
            suggest: false,
            guidance: String::new(),
            provider,
            exe: provider.cli().into(),
            folders: vec!["a".into(), "b".into()],
            profile: Profile::new(provider),
            fast: (provider == Provider::Codex).then(|| "priority".into()),
            resume: Some("previous".into()),
            draft: Draft {
                text: "user\n".into(),
                ..Draft::default()
            },
            compact: false,
        }
    }

    #[test]
    fn app_guidance_starts_on_its_own_line_after_untrusted_folder_names() {
        let mut turn = sample_turn(Provider::Claude);
        turn.guidance = "Use the built-in Browser first.".into();
        let note = turn.application_context().unwrap();
        assert!(note.ends_with("\n2 = \"b\"\nUse the built-in Browser first."));
        turn.folders.pop();
        assert_eq!(turn.application_context(), Some(turn.guidance));
    }

    #[test]
    fn burst_text_is_coalesced_without_reordering_or_losing_the_tail() {
        let received = std::cell::RefCell::new(Vec::new());
        let sink = |s| received.borrow_mut().push(s);
        let stop = AtomicBool::new(false);
        let events = Events::new(&sink, &stop);
        let now = Instant::now();
        for _ in 0..5000 {
            events.emit(Signal::Delta("a".into()));
        }
        events.emit(Signal::Activity("Done".into()));
        let messages = received.into_inner();
        let count = messages.len() - 1;
        let mut text = String::new();
        for m in &messages[..count] {
            let Signal::Delta(t) = m else {
                panic!("Expected text before state")
            };
            text.push_str(t);
        }
        println!("5,000 fragments · {count} UI updates · {:?}", now.elapsed());
        assert_eq!(text, "a".repeat(5000));
        assert!(count < 5000);
        assert!(matches!(messages.last(), Some(Signal::Activity(_))));
    }
    #[cfg(unix)]
    #[test]
    fn both_cli_probes_pagination_and_updater_checks() -> Result<()> {
        let fixture = crate::engine::tests::Fixture::new()?;
        let exe = &fixture.providers[0].exe;
        let limits = codex::limits(exe)?;
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].used, Some(13.));
        for p in crate::model::BOTH {
            let installation = inspect(p, exe.clone())?;
            assert!(installation.signed_in);
            assert_eq!(installation.version, "0.1.0");
            let model_ids = installation
                .models
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>();
            if p == Provider::Claude {
                assert_eq!(model_ids, ["first"]);
            } else {
                assert_eq!(model_ids, ["first", "second"]);
            }
            assert!(run_update(&installation, None).is_err());
            assert!(run_update(&installation, Some(&fixture.root)).is_err());
            assert_eq!(run_update(&installation, Some(exe))?, "Updated fixture");
            let mut changed = installation.clone();
            changed.fingerprint.as_mut().unwrap().len += 1;
            assert!(run_update(&changed, Some(exe)).is_err());
        }
        // Codex comes with the ChatGPT app, often through a link in PATH.
        let bundled = fixture.root.join("ChatGPT.app/Contents/codex");
        std::fs::create_dir_all(bundled.parent().unwrap())?;
        std::fs::copy(exe, &bundled)?;
        let link = fixture.root.join("codex");
        std::os::unix::fs::symlink(&bundled, &link)?;
        for exe in [bundled, link] {
            let installation = Installation {
                fingerprint: process::fingerprint(&exe),
                exe: exe.clone(),
                ..Default::default()
            };
            let error = run_update(&installation, Some(&exe)).unwrap_err();
            assert!(error.to_string().contains("bundled CLI"));
        }
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn a_failed_model_list_hides_credentials() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("codex");
        let reply = json!({"id":1,"error":{"message":"Failed. Authorization: Bearer abc"}});
        std::fs::write(
            &exe,
            format!("#!/bin/sh\nread -r _\necho '{reply}'\nread -r _\n"),
        )?;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))?;
        let error = discover(Provider::Codex, &exe, &mut vec![], || false).unwrap_err();
        assert_eq!(error.to_string(), process::HIDDEN);
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn claude_tells_the_usual_level_of_each_model_or_the_list_comes_without() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let exe = dir.path().join("claude");
        let levels = r#"["low","medium","high"]"#;
        let script = |settings: &str| {
            format!(
                r#"#!/bin/sh
say() {{ printf '{{"type":"control_response","response":{{"request_id":"%s","subtype":"%s","response":%s}}}}\n' "$id" "$1" "$2"; }}
while read -r line; do
  id=$(printf %s "$line" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
  case "$line" in
    *initialize*) say success '{{"models":[{{"value":"opus","supportedEffortLevels":{levels}}},{{"value":"plain"}},{{"value":"fable","supportedEffortLevels":{levels}}},{{"value":"claude-opus-5","supportedEffortLevels":{levels}}},{{"value":"odd","supportedEffortLevels":{levels}}}]}}' ;;
    *'"model":"claude-'*) exit 1 ;;
    *'"model":"opus"'*) level='"medium"'; say success null ;;
    *'"model":"fable"'*) level='"high"'; say success null ;;
    *'"model":"odd"'*) level='"other"'; say success null ;;
    *'"model":"plain"'*) exit 1 ;;
    *get_settings*) {settings} ;;
  esac
done
"#
            )
        };
        let known = r#"say success "{\"applied\":{\"effort\":$level}}""#;
        for (settings, expected) in [
            (known, [Some("medium"), None, Some("high"), None, None]),
            ("say error null", [None; 5]),
            ("exit 1", [None; 5]),
        ] {
            std::fs::write(&exe, script(settings))?;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))?;
            let models = discover(Provider::Claude, &exe, &mut vec![], || false)?;
            let found: Vec<_> = models.iter().map(|m| m.default_effort.as_deref()).collect();
            assert_eq!(found, expected, "{settings}");
        }
        Ok(())
    }
    #[test]
    #[ignore = "Uses installed provider CLIs for catalogue discovery only"]
    fn installed_catalogues() -> Result<()> {
        for p in crate::model::BOTH {
            let exe = process::locate(p.cli()).context("CLI unavailable")?;
            let models = discover(p, &exe, &mut vec![], || false)?;
            assert!(!models.is_empty());
            assert!(models.iter().all(|m| !m.id.is_empty()));
            // Both name the level that stands behind Default, but not for exact Claude models.
            let levels = models.iter().filter(|m| m.efforts.len() > 1);
            let mut levels = levels.filter(|m| !m.id.starts_with("claude-"));
            assert!(levels.all(|m| m.default_effort.is_some()), "{models:?}");
            println!("{} · {} models", p.name(), models.len());
        }
        Ok(())
    }
}
