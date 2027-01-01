//! Git as the person's own terminal runs it, with their PATH, hooks, signing and sign-in.
//! It may take long, so it can be stopped.
use super::process;
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};
use url::Url;

const MINUTES: u64 = 30;
const MOST: usize = 32 * 1024 * 1024;

/// Settings for the environment of Git.
pub(super) type Env = Vec<(&'static str, OsString)>;

/// Where Git finds its helpers, the key agent and the way through a company network.
#[cfg(all(unix, not(test)))]
const NEEDED: [&str; 10] = [
    "PATH",
    "SSH_AUTH_SOCK",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
];

/// What Git needs from the person's shell. In a terminal it is there already. The shell can
/// take seconds to start, so compare what the person has seen with the disk only after it.
#[cfg(not(test))]
pub(super) fn shell() -> Env {
    #[cfg(unix)]
    if let Some(shell) = std::env::var_os("SHELL")
        && std::env::var_os("TERM").is_none()
    {
        return process::shell_env(Path::new(&shell), &NEEDED);
    }
    vec![]
}

/// Tests read no Git settings of the person who runs them and reach no network.
#[cfg(test)]
pub(super) fn shell() -> Env {
    // In place of SSH, whatever the address: the folder that the repository names, or nothing.
    let ssh = r#"sh -c 'for last; do :; done; dir=$(git config initd.server) && eval "${last%% *} \"$dir\""' ssh"#;
    let set = [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_ALLOW_PROTOCOL", "file:ssh"),
        ("GIT_SSH_COMMAND", ssh),
        ("GIT_SSH_VARIANT", "ssh"),
    ];
    set.map(|(name, value)| (name, value.into())).into()
}

pub(super) struct OwnGit<'a> {
    exe: PathBuf,
    root: &'a Path,
    env: Env,
    stop: &'a AtomicBool,
    /// What a report must not show.
    secrets: Vec<String>,
}

impl<'a> OwnGit<'a> {
    pub fn new(root: &'a Path, env: Env, stop: &'a AtomicBool) -> Result<Self> {
        let exe = process::locate("git").context("Git is missing")?;
        Ok(Self {
            exe,
            root,
            env,
            stop,
            secrets: vec![],
        })
    }

    /// Leave the password of this address out of every report.
    pub fn hide(&mut self, address: &str) {
        self.secrets.extend(passwords(address));
    }

    fn command(&self, args: &[&str]) -> Command {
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
        cmd
    }

    fn report(&self, text: &str) -> String {
        without_sign_in(&plain(text), &self.secrets)
    }

    /// Returns what Git prints for programs, or the reason when it fails.
    pub fn read(&self, args: &[&str], seconds: u64) -> Result<String> {
        let mut cmd = self.command(args);
        let bytes = process::read_output(&mut cmd, seconds, MOST, Stdio::null(), self.stop);
        self.said(bytes)
    }

    /// The same for a question to a server. Git can start a tool that is renewing the sign-in, so
    /// it goes on when nobody waits any more.
    pub fn ask(&self, args: &[&str], seconds: u64) -> Result<String> {
        let cmd = self.command(args);
        let about = self.root.to_string_lossy();
        let answer = process::let_finish(cmd, &about, seconds, MOST, (), self.stop);
        self.said(answer.and_then(|(status, out, err)| {
            let err = String::from_utf8_lossy(&err);
            ensure!(
                status.success(),
                "git exited with {status} · {}",
                err.trim()
            );
            Ok(out)
        }))
    }

    fn said(&self, bytes: Result<Vec<u8>>) -> Result<String> {
        match bytes {
            Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Err(_) if self.stop.load(Ordering::Acquire) => bail!("Stopped."),
            Err(e) => {
                let text = e.to_string();
                // After the name of the program and its exit code.
                let reason = text.split_once(" · ").map_or(&*text, |(_, reason)| reason);
                bail!(self.report(if reason.is_empty() { &text } else { reason }))
            }
        }
    }

    /// Returns the report. It is the reason when Git fails.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let cmd = self.command(args);
        let (status, text) = process::run(cmd, MINUTES * 60, self.stop)?;
        let text = self.report(&text);
        match status {
            Some(status) if status.success() => Ok(text),
            Some(status) if text.is_empty() => bail!("Git gave no reason ({status})."),
            Some(_) => bail!(text),
            None if self.stop.load(Ordering::Acquire) => bail!("Stopped."),
            None => bail!("Stopped after {MINUTES} minutes.\n{text}"),
        }
    }
}

/// What another tool said, as a report of Git is shown.
pub(super) fn readable(text: &str) -> String {
    without_sign_in(&plain(text), &[])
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

/// Splits `name:password@host/path` after the scheme.
pub(super) fn sign_in(address: &str) -> Option<(&str, &str)> {
    let end = address.find(|c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace());
    let at = address[..end.unwrap_or(address.len())].rfind('@')?;
    Some((&address[..at], &address[at + 1..]))
}

/// The password in an address, as it stands there and as it is meant. Some tokens are the user
/// name, so a long one counts too. Very short words would only garble the report.
fn passwords(address: &str) -> Vec<String> {
    let parts = address.split_once("://");
    let Some((name, _)) = parts.and_then(|(_, rest)| sign_in(rest)) else {
        return vec![];
    };
    let (name, password) = name.split_once(':').unwrap_or((name, ""));
    let mut words = vec![];
    for (word, least) in [(password, 4), (name, 16)] {
        if word.len() >= least {
            words.extend([word.to_owned(), decoded(word)]);
        }
    }
    words
}

/// `%40` stands for `@`.
fn decoded(word: &str) -> String {
    let mut parts = word.split('%');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let code = part
            .get(..2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code {
            Some(code) => {
                bytes.push(code);
                bytes.extend(&part.as_bytes()[2..]);
            }
            None => bytes.extend([b"%", part.as_bytes()].concat()),
        }
    }
    String::from_utf8_lossy(&bytes).into()
}

/// The report without names and passwords in addresses. Only the common name `git` stays.
fn without_sign_in(text: &str, secrets: &[String]) -> String {
    let mut out = String::new();
    let mut parts = text.split("://");
    out += parts.next().unwrap_or_default();
    for part in parts {
        out += "://";
        out += match sign_in(part) {
            Some((name, rest)) if name != "git" => rest,
            _ => part,
        };
    }
    for word in secrets {
        out = out.replace(word, "•••");
    }
    out
}

/// An address as a person knows it, such as `git.example.com/mira/shop`.
pub(super) fn known_as(address: &str) -> String {
    let (scheme, rest) = match address.split_once("://") {
        Some((scheme, rest)) => (scheme, rest),
        // The short form, such as git@host:mira/shop.git
        None => ("", address),
    };
    let host = rest.split('/').next().unwrap_or_default();
    let short = scheme.is_empty() && host.contains(':');
    let rest = match sign_in(rest) {
        Some((_, rest)) if short || !scheme.is_empty() => rest,
        _ => rest,
    };
    let rest = rest.trim_end_matches('/');
    match scheme {
        "https" | "ssh" => rest.trim_end_matches(".git").into(),
        "" if short => rest.trim_end_matches(".git").into(),
        "" => rest.into(),
        _ => format!("{scheme}://{rest}"),
    }
}

/// The addresses that a server printed for the person, such as the form for a pull request.
/// Git marks its lines the same way in every language.
pub(super) fn server_links(report: &str) -> Vec<String> {
    let mut links: Vec<String> = vec![];
    let lines = report
        .lines()
        .filter_map(|line| line.strip_prefix("remote:"));
    for word in lines.flat_map(str::split_whitespace) {
        // A server writes other letters as %…. As they are, they could hide where it leads.
        let web = word.is_ascii() && (word.starts_with("https://") || word.starts_with("http://"));
        if web && Url::parse(word).is_ok() && !links.iter().any(|link| link == word) {
            links.push(word.into());
        }
    }
    links.truncate(3);
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Such as when initd was started from a hook.
    #[test]
    fn the_environment_of_initd_never_names_another_repository() -> Result<()> {
        let stop = AtomicBool::new(false);
        let git = OwnGit::new(Path::new("."), vec![], &stop)?;
        let cmd = git.command(&["status"]);
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
            let gone = (std::ffi::OsStr::new(name), None);
            assert!(cmd.get_envs().any(|env| env == gone), "{name}");
        }
        Ok(())
    }

    #[test]
    fn no_sign_in_is_left_in_a_report_or_an_address() {
        for (address, secret) in [
            (
                "https://mira:p%40ss-word@git.example.com/mira/shop.git",
                "p%40ss-word",
            ),
            (
                "https://mira:p%40ss-word@git.example.com/mira/shop",
                "p@ss-word",
            ),
            (
                "https://made0up0name0as0token@git.example.com/mira/shop",
                "made0up0name0as0token",
            ),
            (
                "https://made0up0name0as0token:@git.example.com/mira/shop",
                "made0up0name0as0token",
            ),
            (
                "https://made0up0name0as0token:x@git.example.com/mira/shop",
                "made0up0name0as0token",
            ),
        ] {
            let text = format!("hook says {secret}\nTo {address}\nTo {address}");
            let text = without_sign_in(&text, &passwords(address));
            assert!(!text.contains(secret) && !text.contains("mira:"), "{text}");
            assert!(
                text.contains("\nTo https://git.example.com/mira/shop"),
                "{text}"
            );
            assert_eq!(known_as(address), "git.example.com/mira/shop");
        }
        // A short name is no secret, and an address or mail without a sign-in stays as it is.
        assert!(passwords("https://mira@git.example.com/mira/shop").is_empty());
        for text in [
            "ssh://git@git.example.com/shop",
            "mira@example.invalid, https://git.example.com/@mira/shop",
            "https://git.example.com mira@example.invalid",
        ] {
            assert_eq!(without_sign_in(text, &[]), text);
        }
        for (address, name) in [
            (
                "git@git.example.com:mira/shop.git",
                "git.example.com:mira/shop",
            ),
            (
                "ssh://git@git.example.com:22/shop.git/",
                "git.example.com:22/shop",
            ),
            ("work:shop.git", "work:shop"),
            (
                "http://a:b@git.example.com/shop",
                "http://git.example.com/shop",
            ),
            ("/srv/a@b/shop.git", "/srv/a@b/shop.git"),
            ("../shop", "../shop"),
        ] {
            assert_eq!(known_as(address), name);
        }
    }

    #[test]
    fn only_web_addresses_from_the_server_are_links() {
        let gitlab = "remote: \nremote: To create a merge request for fix, visit:\nremote:   \
            https://git.example.com/mira/shop/-/merge_requests/new?merge_request%5Bsource_branch%5D=fix\n";
        assert_eq!(
            server_links(gitlab),
            [
                "https://git.example.com/mira/shop/-/merge_requests/new?merge_request%5Bsource_branch%5D=fix"
            ]
        );
        let gitea = "remote: Create a new pull request for 'fix':\n\
            remote:   https://git.example.com/mira/shop/pulls/new/fix\nTo https://git.example.com/no";
        let found = server_links(gitea);
        assert_eq!(found, ["https://git.example.com/mira/shop/pulls/new/fix"]);
        let other = "remote: file:///etc/passwd javascript:x https:// https://[ see docs \
            https://git.example.com/\u{202e}moc.live\nok";
        assert!(server_links(other).is_empty());
    }
}
