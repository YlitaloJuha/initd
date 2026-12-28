//! User-initiated installation and browser sign-in. Only the CLI talks to
//! the identity provider. No credentials or browser links enter the desk.
mod installer;
pub(crate) use installer::source as installer_source;
#[cfg(test)]
pub(crate) mod tests;

use super::{Installation, Provider, cli, discover, process};
use anyhow::{Context, Result, bail, ensure};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
};

pub(crate) enum Step {
    Checking,
    Downloading,
    Installing,
    SignIn(Option<String>),
    Verifying,
    Models,
}

pub(crate) enum Event {
    Progress(Step),
    Installed(Installation),
}

// Only tests can replace discovery and download with a private executable.
// In particular an inherited environment variable cannot pick an installer.
#[derive(Clone, Default)]
pub(crate) struct Environment {
    #[cfg(test)]
    pub fixture: Option<PathBuf>,
}

impl Environment {
    pub fn locate(&self, p: Provider) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(root) = &self.fixture {
            let path = root.join(format!("{}{}", p.cli(), std::env::consts::EXE_SUFFIX));
            return path.is_file().then_some(path);
        }
        process::locate(p.cli())
    }

    fn commands(&self, p: Provider, dir: &Path) -> Result<[std::process::Command; 2]> {
        #[cfg(test)]
        if let Some(root) = &self.fixture {
            use std::env::consts::EXE_SUFFIX;
            // Replace only the download. Exercise the actual interpreter,
            // flags, environment and working directory with a local script.
            let fixture = root.join(format!("fixture{EXE_SUFFIX}"));
            let dest = root.join(format!("{}{EXE_SUFFIX}", p.cli()));
            let mut download = cli(&fixture);
            download
                .current_dir(dir)
                .args(["download", p.cli()])
                .arg(&dest);
            let [_, mut run] = installer::commands(p, dir)?;
            run.env("FIXTURE_PROGRAM", fixture)
                .env("FIXTURE_DEST", dest);
            return Ok([download, run]);
        }
        installer::commands(p, dir)
    }

    fn install(
        &self,
        p: Provider,
        dir: &Path,
        cancel: &AtomicBool,
        report: &impl Fn(Event),
    ) -> Result<PathBuf> {
        let [mut download, mut install] = self.commands(p, dir)?;
        report(Event::Progress(Step::Downloading));
        let output = process::setup_output(&mut download, 75, cancel, None, |_| {})?;
        ensure!(
            output.status.success(),
            "Could not download the {} installer. Check your connection and try again.",
            p.name()
        );
        let expected = installer::digest(p);
        #[cfg(test)]
        let fixture_hash;
        #[cfg(test)]
        let expected = if self.fixture.is_some() {
            let provider = p.cli();
            let script = if cfg!(windows) {
                format!(
                    "& $env:FIXTURE_PROGRAM install {provider} $env:FIXTURE_DEST\r\nexit $LASTEXITCODE\r\n"
                )
            } else {
                format!("exec \"$FIXTURE_PROGRAM\" install {provider} \"$FIXTURE_DEST\"\n")
            };
            fixture_hash = installer::hash(script.as_bytes());
            &fixture_hash
        } else {
            expected
        };
        installer::verify_download(p, dir, expected)?;
        report(Event::Progress(Step::Installing));
        let output = process::setup_output(&mut install, 600, cancel, None, |_| {})?;
        ensure!(
            output.status.success(),
            "The {} installer failed ({}). Check disk space and network access, or use the manual instructions.",
            p.name(),
            output.status
        );
        #[cfg(test)]
        if self.fixture.is_some() {
            return self.locate(p).context("Missing fixture executable");
        }
        installer::installed(p)
    }

    pub fn connect(
        &self,
        p: Provider,
        allow_install: bool,
        cancel: &AtomicBool,
        codes: Receiver<String>,
        report: impl Fn(Event),
    ) -> Result<Installation> {
        let dir = tempfile::tempdir()?;
        let exe = match self.locate(p) {
            Some(path) => path,
            None if allow_install => self.install(p, dir.path(), cancel, &report)?,
            None => bail!("The CLI is missing. Choose Check again in Providers before installing."),
        };
        report(Event::Progress(Step::Checking));
        let mut info = probe(p, exe, dir.path(), cancel)?;
        let unchanged = |info: &Installation| {
            ensure!(
                info.unchanged(),
                "The CLI changed during setup. Check again in Providers."
            );
            ensure!(!cancel.load(Ordering::Acquire), "Cancelled");
            Ok::<_, anyhow::Error>(())
        };
        unchanged(&info)?;
        report(Event::Installed(info.clone()));
        // Codex can clear an existing login when starting OAuth. Proceed
        // only on a definite signed-out response, including after install.
        if !signed_in(p, &info.exe, dir.path(), cancel)? {
            unchanged(&info)?;
            report(Event::Progress(Step::SignIn(None)));
            let mut login = cli(&info.exe);
            login.current_dir(dir.path());
            match p {
                Provider::Claude => login.args(["auth", "login"]),
                Provider::Codex => login.arg("login"),
            };
            let mut linked = false;
            let input = (p == Provider::Claude).then_some(&codes);
            let result = process::setup_output(&mut login, 600, cancel, input, |line| {
                if !linked && let Some(url) = sign_in_link(p, line) {
                    report(Event::Progress(Step::SignIn(Some(url.to_owned()))));
                    linked = true;
                }
            })?;
            ensure!(
                result.status.success(),
                "Sign-in did not finish. Retry and complete the browser prompts, or sign in from your terminal."
            );
            report(Event::Progress(Step::Verifying));
            unchanged(&info)?;
            ensure!(
                signed_in(p, &info.exe, dir.path(), cancel)?,
                "{} still reports that you’re signed out. Retry sign-in.",
                p.name()
            );
        }
        unchanged(&info)?;
        report(Event::Progress(Step::Models));
        info.models = discover(p, &info.exe, &mut info.commands, || {
            cancel.load(Ordering::Acquire)
        })
        .context("Signed in, but the model list could not be loaded. Retry to refresh it.")?;
        unchanged(&info)?;
        info.signed_in = true;
        Ok(info)
    }
}

pub(super) fn probe(
    p: Provider,
    exe: PathBuf,
    dir: &Path,
    cancel: &AtomicBool,
) -> Result<Installation> {
    let fingerprint = process::fingerprint(&exe).context("Cannot read the CLI installation")?;
    let result = process::setup_output(
        cli(&exe).current_dir(dir).arg("--version"),
        10,
        cancel,
        None,
        |_| {},
    )?;
    let version = String::from_utf8_lossy(&result.stdout).trim().to_owned();
    ensure!(
        result.status.success() && !version.is_empty() && version.len() <= 2048,
        "Could not verify the {} CLI version. Check your installation.",
        p.name()
    );
    Ok(Installation {
        exe,
        fingerprint: Some(fingerprint),
        version,
        ..Default::default()
    })
}

pub(super) fn signed_in(p: Provider, exe: &Path, dir: &Path, cancel: &AtomicBool) -> Result<bool> {
    let mut status = cli(exe);
    status.current_dir(dir).args(match p {
        Provider::Claude => ["auth", "status"],
        Provider::Codex => ["login", "status"],
    });
    let result = process::setup_output(&mut status, 15, cancel, None, |_| {})?;
    let exit = result.status.code();
    match p {
        Provider::Claude => {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&result.stdout) {
                match (exit, value["loggedIn"].as_bool()) {
                    (Some(0), Some(true)) => return Ok(true),
                    (Some(0 | 1), Some(false)) => return Ok(false),
                    _ => {}
                }
            }
        }
        Provider::Codex if result.status.success() => return Ok(true),
        Provider::Codex
            if exit == Some(1)
                && [&result.stderr, &result.stdout].iter().any(|out| {
                    String::from_utf8_lossy(out)
                        .lines()
                        .any(|line| line.trim().eq_ignore_ascii_case("Not logged in"))
                }) =>
        {
            return Ok(false);
        }
        _ => {}
    }
    bail!(
        "Could not verify {} sign-in. Check the CLI and try again.",
        p.name()
    )
}

// The CLI opens the system browser. Offer its fallback link only on an
// explicit click, never an arbitrary URL from a banner or an error.
fn sign_in_link(p: Provider, line: &str) -> Option<&str> {
    let prefixes: &[&str] = match p {
        Provider::Claude => &[
            "https://claude.ai/oauth/authorize?",
            "https://claude.com/cai/oauth/authorize?",
            "https://console.anthropic.com/oauth/authorize?",
            "https://platform.claude.com/oauth/authorize?",
        ],
        Provider::Codex => &["https://auth.openai.com/oauth/authorize?"],
    };
    line.match_indices("https://").find_map(|(i, _)| {
        let link = line[i..]
            .split(|c: char| c.is_whitespace() || c.is_control())
            .next()?
            .trim_end_matches(['.', ',', ')', '>', ']', '"', '\'']);
        (link.len() <= 16384 && prefixes.iter().any(|prefix| link.starts_with(prefix)))
            .then_some(link)
    })
}

#[cfg(test)]
mod link_tests {
    use super::*;
    #[test]
    fn only_the_current_providers_browser_link_is_offered() {
        let link = "https://auth.openai.com/oauth/authorize?client_id=test&state=123";
        assert_eq!(
            sign_in_link(Provider::Codex, &format!("Open <{link}>.")),
            Some(link)
        );
        assert_eq!(
            sign_in_link(Provider::Codex, &format!("\x1b[34m{link}\x1b[0m\r\n")),
            Some(link)
        );
        // Settings can require a Console account. That page moved here.
        let console = "https://platform.claude.com/oauth/authorize?code=true&state=123";
        assert_eq!(
            sign_in_link(Provider::Claude, &format!("visit: {console}\n")),
            Some(console)
        );
        for other in [
            "http://localhost:1455",
            "https://claude.ai.fake/oauth/authorize?x",
            "https://claude.ai@evil.test/oauth/authorize?x",
            link,
        ] {
            assert!(sign_in_link(Provider::Claude, other).is_none());
        }
    }
}
