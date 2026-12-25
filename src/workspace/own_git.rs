//! Git as the person's own terminal runs it, with their PATH, hooks, signing and sign-in.
//! It may take long, so it can be stopped.
use super::process;
use anyhow::{Context, Result, bail};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const MINUTES: u64 = 30;

/// Settings for the environment of Git.
pub(super) type Env = Vec<(&'static str, OsString)>;

/// What Git needs from the person's shell. In a terminal it is there already. The shell can
/// take seconds to start, so compare what the person has seen with the disk only after it.
#[cfg(not(test))]
pub(super) fn shell() -> Env {
    #[cfg(unix)]
    if let Some(shell) = std::env::var_os("SHELL")
        && std::env::var_os("TERM").is_none()
    {
        let path = process::shell_path(Path::new(&shell));
        return path.into_iter().map(|path| ("PATH", path)).collect();
    }
    vec![]
}

/// Tests read no Git settings of the person who runs them.
#[cfg(test)]
pub(super) fn shell() -> Env {
    let set = [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ];
    set.map(|(name, value)| (name, value.into())).into()
}

pub(super) struct OwnGit<'a> {
    exe: PathBuf,
    root: &'a Path,
    env: Env,
    stop: &'a AtomicBool,
}

impl<'a> OwnGit<'a> {
    pub fn new(root: &'a Path, env: Env, stop: &'a AtomicBool) -> Result<Self> {
        let exe = process::locate("git").context("Git is missing")?;
        Ok(Self {
            exe,
            root,
            env,
            stop,
        })
    }

    /// Returns the report. It is the reason when Git fails.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let mut cmd = process::detached(&self.exe);
        cmd.current_dir(self.root).args(args);
        for name in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_LITERAL_PATHSPECS",
            "GIT_ICASE_PATHSPECS",
            "GPG_TTY",
        ] {
            cmd.env_remove(name);
        }
        cmd.envs(self.env.iter().map(|(name, value)| (name, value)));
        let (status, text) = process::run(cmd, MINUTES * 60, self.stop)?;
        let text = plain(&text);
        match status {
            Some(status) if status.success() => Ok(text),
            Some(status) if text.is_empty() => bail!("Git gave no reason ({status})."),
            Some(_) => bail!(text),
            None if self.stop.load(Ordering::Acquire) => bail!("Stopped."),
            None => bail!("Stopped after {MINUTES} minutes.\n{text}"),
        }
    }
}

/// The words that a terminal would show, without colours and other control codes.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let text = text.replace("\r\n", "\n");
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => drop(chars.find(|c| ('@'..='~').contains(c))),
                // A link or a title, up to its end mark.
                Some(']') => drop(chars.find(|c| matches!(c, '\x07' | '\\'))),
                _ => {}
            },
            // Progress goes back to the start of its line.
            '\r' => out.push('\n'),
            c if !c.is_control() || matches!(c, '\n' | '\t') => out.push(c),
            _ => {}
        }
    }
    out.trim().into()
}
