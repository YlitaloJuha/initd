pub mod claude;
pub mod codex;
use crate::{
    model::{Draft, Model, Profile, Provider, Usage},
    process::{self, Pipe},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    time::{Duration, Instant, SystemTime},
};

#[derive(Default, Clone)]
pub struct Installation {
    pub exe: PathBuf,
    pub fingerprint: Option<(u64, SystemTime)>,
    pub version: String,
    pub models: Vec<Model>,
    pub signed_in: bool,
    pub notice: String,
}
pub fn inspect(p: Provider, exe: PathBuf) -> Result<Installation> {
    let fingerprint = process::fingerprint(&exe);
    let version = String::from_utf8_lossy(&process::output(
        process::command(&exe).arg("--version"),
        10,
        2048,
    )?)
    .trim()
    .to_owned();
    let mut status = cli(&exe);
    status.args(if p == Provider::Claude {
        &["auth", "status"]
    } else {
        &["login", "status"]
    });
    let signed_in = process::output(&mut status, 12, 16 * 1024).is_ok_and(|bytes| {
        p != Provider::Claude
            || serde_json::from_slice::<Value>(&bytes).is_ok_and(|s| s["loggedIn"] == true)
    });
    let mut notice = String::new();
    let models = discover(p, &exe).unwrap_or_else(|e| {
        notice = format!("Model list unavailable · {e}");
        vec![]
    });
    Ok(Installation {
        exe,
        fingerprint,
        version,
        models,
        signed_in,
        notice,
    })
}

fn cli(exe: &Path) -> Command {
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

fn discover(p: Provider, exe: &Path) -> Result<Vec<Model>> {
    let dir = tempfile::tempdir()?;
    let mut cmd = cli(exe);
    cmd.current_dir(dir.path());
    let deadline = Some(Instant::now() + Duration::from_secs(30));
    let mut models = vec![];
    match p {
        Provider::Claude => {
            let mut pipe = Pipe::spawn(cmd.args(claude::STREAM).args([
                "--strict-mcp-config",
                "--no-session-persistence",
                "--setting-sources",
                "user",
            ]))?;
            pipe.send(&json!({"type":"control_request","request_id":"catalog","request":{"subtype":"initialize"}}))?;
            loop {
                let v = pipe.next(deadline, || false)?;
                if v["response"]["request_id"] == "catalog" {
                    models = claude::models(&v["response"]["response"]);
                    break;
                }
            }
        }
        Provider::Codex => {
            let mut pipe = Pipe::spawn(cmd.args(codex::SERVER))?;
            pipe.send(&codex::init())?;
            loop {
                let v = pipe.next(deadline, || false)?;
                if let Some(msg) = v["error"]["message"].as_str() {
                    bail!("{msg}")
                }
                if v["id"] == 1 {
                    pipe.send(&json!({"method":"initialized"}))?;
                    pipe.send(&codex::request(2, "model/list", json!({"limit":100})))?;
                }
                if v["id"] == 2 {
                    let result = &v["result"];
                    models.extend(codex::models(result));
                    if let Some(cursor) = result["nextCursor"].as_str() {
                        pipe.send(&codex::request(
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

pub fn update(p: Provider, installation: &Installation) -> Result<String> {
    run_update(installation, process::locate(p.cli()).as_deref())
}

fn run_update(installation: &Installation, located: Option<&Path>) -> Result<String> {
    let exe = &installation.exe;
    ensure!(
        located == Some(exe.as_path())
            && installation.fingerprint.is_some()
            && installation.fingerprint == process::fingerprint(exe),
        "CLI has changed. Check again."
    );
    ensure!(
        !exe.to_string_lossy().contains(".app/Contents/"),
        "Update the app that supplied this bundled CLI"
    );
    let bytes = process::output(cli(exe).arg("update"), 240, 128 * 1024)?;
    Ok(String::from_utf8_lossy(&bytes)
        .trim()
        .chars()
        .take(500)
        .collect())
}

pub struct Turn {
    pub provider: Provider,
    pub exe: PathBuf,
    pub profile: Profile,
    pub fast: Option<String>,
    pub folders: Vec<PathBuf>,
    pub draft: Draft,
    pub resume: Option<String>,
    pub compact: bool,
    pub duet: bool,
}
impl Turn {
    pub fn run(&self, cancel: &AtomicBool, send: &dyn Fn(Signal)) -> Result<()> {
        let cwd = self.folders.first().context("No working folder")?;
        ensure!(
            !self.duet || (self.resume.is_none() && !self.compact),
            "Duet requires fresh sessions"
        );
        let mut cmd = cli(&self.exe);
        cmd.current_dir(cwd);
        let events = Events { send, cancel };
        ensure!(!events.stopped(), "Stopped");
        match self.provider {
            Provider::Claude => claude::run(self, cmd, &events),
            Provider::Codex => codex::run(self, cmd, &events),
        }
    }
}

#[derive(Debug)]
pub enum Signal {
    Thread(String),
    Usage(Usage),
    Model(String),
    ClaudeUsage(Vec<crate::usage::Charge>),
    CodexUsage {
        total: Option<crate::usage::Tokens>,
        last: Option<crate::usage::Tokens>,
    },
    Limits(Vec<crate::usage::Window>),
    Delta(String),
    Activity(String),
    File(PathBuf),
    Locations(Vec<crate::locations::Location>),
    Agent {
        id: String,
        description: String,
        status: String,
    },
    Ask {
        detail: String,
        reply: Sender<bool>,
    },
}
struct Events<'a> {
    send: &'a dyn Fn(Signal),
    cancel: &'a AtomicBool,
}
impl Events<'_> {
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    fn emit(&self, v: Signal) {
        (self.send)(v)
    }
    fn ask(&self, detail: String) -> bool {
        let (reply, rx) = mpsc::channel();
        self.emit(Signal::Ask { detail, reply });
        while !self.stopped() {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(answer) => return answer,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            changed.fingerprint.as_mut().unwrap().0 += 1;
            assert!(run_update(&changed, Some(exe)).is_err());
        }
        Ok(())
    }
    #[test]
    #[ignore = "Uses installed provider CLIs for catalogue discovery only"]
    fn installed_catalogues() -> Result<()> {
        for p in crate::model::BOTH {
            let exe = process::locate(p.cli()).context("CLI unavailable")?;
            let models = discover(p, &exe)?;
            assert!(!models.is_empty());
            assert!(models.iter().all(|m| !m.id.is_empty()));
            println!("{} · {} models", p.name(), models.len());
        }
        Ok(())
    }
}
