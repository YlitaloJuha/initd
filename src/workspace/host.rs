//! Pull requests. Which Git host a remote is on, the pages it has for them, and what the hosts
//! have in common. Their own command line tools and the browser know the person, initd does not.
mod github;
mod gitlab;
use super::{
    leaks::{self, Report},
    own_git,
    push::{self, Plan},
};
use crate::{
    process,
    provider::interaction::visible,
    secrets::{Fine, Id},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::ExitStatus,
    sync::atomic::AtomicBool,
    time::Duration,
};
use url::Url;

/// Looks for keys and passwords in a title and description that are about to leave this computer.
type Check = fn(&str, &str, &Fine) -> Report;

/// Without it no release offers pull requests.
const CHECK: Option<Check> = Some(leaks::request);
pub(crate) const CHECKED: bool = CHECK.is_some();

pub(crate) fn offered() -> bool {
    push::offered() && (CHECKED || cfg!(debug_assertions))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    GitHub,
    GitLab,
    Gitea,
    Forgejo,
    Azure,
    Bitbucket,
    BitbucketServer,
    Other,
}
pub(crate) const KINDS: [Kind; 8] = [
    Kind::GitHub,
    Kind::GitLab,
    Kind::Gitea,
    Kind::Forgejo,
    Kind::Azure,
    Kind::Bitbucket,
    Kind::BitbucketServer,
    Kind::Other,
];

/// The command line tool of a host.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Tool {
    pub name: &'static str,
    pub page: &'static str,
    pub install: &'static str,
}
static GH: Tool = Tool {
    name: "gh",
    page: "https://cli.github.com",
    install: if cfg!(windows) {
        "winget install --id GitHub.cli"
    } else {
        "brew install gh"
    },
};
static GLAB: Tool = Tool {
    name: "glab",
    page: "https://gitlab.com/gitlab-org/cli",
    install: if cfg!(windows) {
        "winget install --id GLab.GLab"
    } else {
        "brew install glab"
    },
};

impl Kind {
    /// The name in the settings.
    fn id(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::Gitea => "gitea",
            Self::Forgejo => "forgejo",
            Self::Azure => "azure",
            Self::Bitbucket => "bitbucket",
            Self::BitbucketServer => "bitbucket-data-center",
            Self::Other => "other",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Gitea => "Gitea",
            Self::Forgejo => "Forgejo",
            Self::Azure => "Azure DevOps",
            Self::Bitbucket => "Bitbucket Cloud",
            Self::BitbucketServer => "Bitbucket Data Center",
            Self::Other => "Something else",
        }
    }
    pub fn noun(self) -> &'static str {
        match self {
            Self::GitLab => "merge request",
            _ => "pull request",
        }
    }
    pub fn number(self, number: u64) -> String {
        let mark = if self == Self::GitLab { '!' } else { '#' };
        format!("{mark}{number}")
    }
    pub fn tool(self) -> Option<&'static Tool> {
        match self {
            Self::GitHub => Some(&GH),
            Self::GitLab => Some(&GLAB),
            _ => None,
        }
    }
    /// Whether initd knows its form for a pull request.
    pub fn has_form(self) -> bool {
        self != Self::Other
    }
    /// Whether a fork can let those who maintain the original push to its branch.
    pub fn shares_branch(self) -> bool {
        self == Self::GitHub
    }
    /// Whether the form in the browser takes a title and text from its address.
    pub fn takes_text(self) -> bool {
        matches!(self, Self::GitHub | Self::GitLab | Self::Gitea)
    }
    /// Whether the address of the form can name a branch of a fork.
    fn takes_fork(self) -> bool {
        matches!(self, Self::GitHub | Self::Gitea | Self::Forgejo)
    }
    /// The lines that this host carries out instead of showing them, such as `/target_branch`.
    pub fn orders(self, text: &str) -> Vec<&str> {
        let lines = text.lines().filter(|line| self.carries_out(line));
        lines.map(str::trim).collect()
    }
    fn carries_out(self, line: &str) -> bool {
        // GitLab takes the carriage returns out first.
        let line = line.trim_start().strip_prefix('/').unwrap_or_default();
        let name = line.split_whitespace().next().unwrap_or_default();
        self == Self::GitLab
            && line.starts_with(|c: char| c.is_ascii_alphabetic())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
    }
    /// Where a project keeps the text that every description starts with, best first.
    fn templates(self) -> &'static [&'static str] {
        match self {
            Self::GitHub => &[
                ".github/pull_request_template.md",
                "pull_request_template.md",
                "docs/pull_request_template.md",
            ],
            Self::GitLab => &[".gitlab/merge_request_templates/default.md"],
            Self::Gitea => &[
                "pull_request_template.md",
                ".gitea/pull_request_template.md",
                ".github/pull_request_template.md",
            ],
            Self::Forgejo => &[
                "pull_request_template.md",
                ".forgejo/pull_request_template.md",
                ".gitea/pull_request_template.md",
                ".github/pull_request_template.md",
            ],
            Self::Azure => &[
                ".azuredevops/pull_request_template.md",
                ".vsts/pull_request_template.md",
                "docs/pull_request_template.md",
                "pull_request_template.md",
            ],
            _ => &[],
        }
    }
}

/// What the person said about one host name. It is saved, but no repository is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub name: String,
    kind: String,
    /// Where its pages are, when the remote does not say it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    web: String,
}
/// Keep an answer, and what was said before about the rest.
pub(crate) fn save(saved: &mut Vec<Saved>, name: &str, kind: Option<Kind>, web: Option<&str>) {
    let old = saved.iter().position(|s| s.name == name);
    let mut now = old.map(|i| saved.remove(i)).unwrap_or_default();
    now.name = name.into();
    if let Some(kind) = kind {
        now.kind = kind.id().into();
    }
    if let Some(web) = web {
        now.web = web.into();
    }
    saved.push(now);
}

/// The start of a web address as the person typed it, such as `https://git.example.com:8443/git`.
pub(crate) fn web_start(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches('/');
    let url = Url::parse(text).ok()?;
    let fine = matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    (fine && url.host_str().is_some_and(plain)).then(|| url.as_str().trim_end_matches('/').into())
}

/// A name goes into an address and into a command to copy, so it has nothing that a browser or
/// a shell could read as something else.
fn plain(host: &str) -> bool {
    let six = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'));
    let inside = if six.is_some() { ":" } else { "-._" };
    let host = six.unwrap_or(host);
    let fine = |c: char| c.is_ascii_alphanumeric() || inside.contains(c);
    !host.is_empty() && !host.starts_with(['-', '.']) && host.chars().all(fine)
}

/// The parts of a push address.
#[derive(Debug, PartialEq, Eq)]
struct Address {
    host: String,
    user: String,
    /// Without the slashes around it and `.git`, ready for a web address.
    path: String,
    /// `https://git.example.com:8443` for an address that is also one for the browser.
    web: Option<String>,
}
impl Address {
    /// None for a folder.
    fn read(text: &str) -> Option<Self> {
        let (host, user, path, web) = if text.contains("://") {
            let url = Url::parse(text).ok()?;
            let host = url.host_str()?.to_lowercase();
            let web = match url.scheme() {
                scheme @ ("http" | "https") => {
                    let port = url.port().map(|port| format!(":{port}"));
                    Some(format!("{scheme}://{host}{}", port.unwrap_or_default()))
                }
                "ssh" | "git+ssh" | "ssh+git" | "git" => None,
                _ => return None,
            };
            (host, url.username().into(), url.path().to_owned(), web)
        } else {
            // The short form of SSH. A slash first means a folder, and so does a drive letter.
            let (host, path) = text.split_once(':')?;
            if host.contains(['/', '\\']) || host.len() < 2 {
                return None;
            }
            let (user, host) = host.rsplit_once('@').unwrap_or(("", host));
            (host.to_lowercase(), user.into(), encoded(path, "/~"), None)
        };
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        (plain(&host) && !path.is_empty()).then(|| Self {
            path: path.trim_matches('/').into(),
            host,
            user,
            web,
        })
    }

    /// The page of the repository, below the start of all pages of that host.
    fn page(&self, kind: Kind, start: &str) -> Option<String> {
        let parts: Vec<_> = self.path.split('/').filter(|p| !p.is_empty()).collect();
        let path = match kind {
            Kind::Azure => match parts[..] {
                ["v3", org, project, repo] => {
                    return Some(format!("https://dev.azure.com/{org}/{project}/_git/{repo}"));
                }
                _ => {
                    let at = parts.iter().position(|p| matches!(*p, "_git" | "_ssh"))?;
                    let repo = parts[at + 1..]
                        .iter()
                        .find(|p| !matches!(**p, "_full" | "_optimized"))?;
                    [&parts[..at], &["_git", repo]].concat().join("/")
                }
            },
            Kind::BitbucketServer => {
                let [before @ .., project, repo] = &parts[..] else {
                    return None;
                };
                let before = before.strip_suffix(&["scm"]).unwrap_or(before);
                let owner = match project.strip_prefix('~') {
                    Some(user) => ["users", user],
                    None => ["projects", project],
                };
                [before, &owner, &["repos", repo]].concat().join("/")
            }
            _ => self.path.clone(),
        };
        Some(format!("{start}/{path}"))
    }
}

/// Read an address, with what the person said about its host. A server can be in a folder there,
/// and that is no part of the repository.
fn placed<'a>(address: &str, saved: &'a [Saved]) -> Option<(Address, Option<&'a Saved>)> {
    let mut at = Address::read(address)?;
    let saved = saved.iter().find(|saved| saved.name == at.host);
    let start = saved.and_then(|saved| Url::parse(&saved.web).ok());
    if let Some(start) = start.filter(|_| at.web.is_some()) {
        let folder = start.path().trim_matches('/');
        let rest = at.path.strip_prefix(folder);
        if let Some(rest) = rest.and_then(|rest| rest.strip_prefix('/')) {
            at.path = rest.into();
        }
    }
    Some((at, saved))
}

/// Everything but plain letters, digits and `keep` as `%…`.
fn encoded(text: &str, keep: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        let c = byte as char;
        if c.is_ascii_alphanumeric() || "-._~".contains(c) || c.is_ascii() && keep.contains(c) {
            out.push(c);
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

/// The hosts that everyone knows, and where their pages are.
fn known(at: &Address) -> Option<(Kind, String)> {
    let host = at.host.as_str();
    let (kind, web) = match host {
        "github.com" | "ssh.github.com" => (Kind::GitHub, "github.com"),
        "gitlab.com" | "altssh.gitlab.com" => (Kind::GitLab, "gitlab.com"),
        "codeberg.org" => (Kind::Forgejo, host),
        "gitea.com" => (Kind::Gitea, host),
        "bitbucket.org" | "ssh.bitbucket.org" | "altssh.bitbucket.org" => {
            (Kind::Bitbucket, "bitbucket.org")
        }
        "dev.azure.com" | "ssh.dev.azure.com" => (Kind::Azure, "dev.azure.com"),
        // The organization is the user of the older address.
        "vs-ssh.visualstudio.com" => {
            let org = at.user.to_lowercase();
            if !plain(&org) {
                return None;
            }
            return Some((Kind::Azure, format!("https://{org}.visualstudio.com")));
        }
        _ if host.ends_with(".visualstudio.com") => (Kind::Azure, host),
        _ if host.ends_with(".ghe.com") => (Kind::GitHub, host),
        _ => return None,
    };
    Some((kind, format!("https://{web}")))
}

/// What the address itself gives away.
fn shape(at: &Address) -> Option<Kind> {
    let has = |part: &str| at.path.split('/').any(|p| p == part);
    if has("_git") || has("_ssh") {
        Some(Kind::Azure)
    } else if at.web.is_some() && has("scm") {
        Some(Kind::BitbucketServer)
    } else {
        None
    }
}

/// What the link that a server prints after a push gives away.
fn hint(links: &[String]) -> Option<Kind> {
    let any = |part: &str| links.iter().any(|link| link.contains(part));
    if any("/-/merge_requests/") {
        Some(Kind::GitLab)
    } else if any("/pulls/new/") {
        Some(Kind::Gitea)
    } else if any("/pull/new/") {
        Some(Kind::GitHub)
    } else {
        None
    }
}

/// The tools that are installed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tools {
    pub gh: Option<PathBuf>,
    pub glab: Option<PathBuf>,
}
impl Tools {
    #[cfg(not(test))]
    fn find(env: &own_git::Env) -> Self {
        // The shell of the person can know more folders than an app that was started by a click.
        let shell = env.iter().find(|(name, _)| *name == "PATH");
        let locate = |name| match shell {
            Some((_, path)) => process::locate_with(name, path).or_else(|| process::locate(name)),
            None => process::locate(name),
        };
        Self {
            gh: locate("gh"),
            glab: locate("glab"),
        }
    }
    /// A test names its stand-ins and never finds the real ones.
    #[cfg(test)]
    fn find(_: &own_git::Env) -> Self {
        Self::default()
    }
    fn of(&self, kind: Kind) -> Option<&PathBuf> {
        match kind {
            Kind::GitHub => self.gh.as_ref(),
            Kind::GitLab => self.glab.as_ref(),
            _ => None,
        }
    }
}

/// The start of the name of each folder for a tool.
const FOLDER: &str = "initd-host-";

/// Remove the folders of tools that still ran when initd quit. They can have a title and a text.
fn clear(temp: &Path) {
    let old = Duration::from_secs(2 * process::HANGS);
    for entry in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(FOLDER);
        // Not where a link leads.
        let folder = ours && entry.file_type().is_ok_and(|kind| kind.is_dir());
        let changed = || entry.metadata().ok()?.modified().ok()?.elapsed().ok();
        if folder && changed().is_some_and(|age| age > old) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// One host, asked through its tool.
#[derive(Clone, Debug)]
struct Api {
    kind: Kind,
    tool: PathBuf,
    host: String,
    env: own_git::Env,
    /// How many seconds to wait for an answer that changes nothing.
    patience: u64,
}
impl Api {
    /// The tool goes on when nobody waits for it any more, with `body` until it ends. That goes
    /// through a file, so no letter in it means anything to the tool.
    fn run(
        &self,
        args: &[&str],
        body: Option<&Value>,
        seconds: u64,
        stop: &AtomicBool,
    ) -> Result<(ExitStatus, Vec<u8>, String)> {
        clear(&std::env::temp_dir());
        let mut folder = tempfile::Builder::new();
        #[cfg(unix)]
        folder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let folder = folder.prefix(FOLDER).tempdir()?;
        // An empty one, so that the tool takes nothing from the folder it runs in.
        let empty = folder.path().join("empty");
        std::fs::create_dir(&empty)?;
        let mut cmd = process::command(&self.tool);
        cmd.current_dir(empty).args(args);
        if let Some(body) = body {
            let file = folder.path().join("body.json");
            std::fs::write(&file, serde_json::to_vec(body)?)?;
            cmd.args(["--header", "Content-Type: application/json", "--input"]);
            cmd.arg(file);
        }
        cmd.envs(self.env.iter().map(|(name, value)| (name, value)));
        // Another server, or a token that goes to any server. `gh` sends GH_TOKEN to GitHub only.
        for name in [
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
            "GITLAB_TOKEN",
            "GITLAB_ACCESS_TOKEN",
            "OAUTH_TOKEN",
            "GLAB_IS_OAUTH2",
            "GLAB_ENABLE_CI_AUTOLOGIN",
            "GITLAB_API_HOST",
            "GITLAB_SUBFOLDER",
            "GLAB_API_PROTOCOL",
            "API_PROTOCOL",
            "GITLAB_URI",
            "GH_HOST",
            "GH_REPO",
            "GH_DEBUG",
            "GH_FORCE_TTY",
            "CLICOLOR_FORCE",
            "GITLAB_HOST",
            "GL_HOST",
            "GITLAB_REPO",
            "GITLAB_GROUP",
            "GLAB_DEBUG",
            "GLAB_DEBUG_HTTP",
            "DEBUG",
        ] {
            cmd.env_remove(name);
        }
        for name in [
            "GH_PROMPT_DISABLED",
            "GH_NO_UPDATE_NOTIFIER",
            "GH_NO_EXTENSION_UPDATE_NOTIFIER",
            "GLAB_NO_PROMPT",
            "NO_PROMPT",
            "NO_COLOR",
        ] {
            cmd.env(name, "1");
        }
        cmd.env("GLAB_CHECK_UPDATE", "false");
        let most = 8 * 1024 * 1024;
        let (status, out, err) = process::let_finish(cmd, &self.host, seconds, most, folder, stop)?;
        Ok((status, out, String::from_utf8_lossy(&err).into_owned()))
    }

    /// Nothing else is asked before this, because a host can be a guess. When the tool says no,
    /// the answer is its reason.
    fn signed_out(&self, stop: &AtomicBool) -> Result<Option<String>> {
        let ask = |more: &[&str]| {
            let args = [&["auth", "status", "--hostname", &self.host], more].concat();
            self.run(&args, None, 40, stop)
        };
        let (status, out, err) = if self.kind == Kind::GitHub {
            // Another account there can have a problem that does not matter here.
            match ask(&["--active"])? {
                (_, _, err) if err.contains("unknown flag") => ask(&[])?,
                answer => answer,
            }
        } else {
            ask(&[])?
        };
        if status.success() {
            return Ok(None);
        }
        let text = format!("{}\n{err}", String::from_utf8_lossy(&out));
        Ok(Some(visible(own_git::readable(&text).trim(), &['\n'])))
    }

    /// Who the tool is signed in as. Some tokens may not ask this. Then nobody is named.
    fn account(&self, stop: &AtomicBool) -> String {
        let who = self.call("GET", "user", None, stop).unwrap_or_default();
        text(match self.kind {
            Kind::GitHub => &who["login"],
            _ => &who["username"],
        })
    }

    /// Both tools take the same options.
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        stop: &AtomicBool,
    ) -> Result<Value> {
        let args = [
            "api",
            "--hostname",
            &self.host,
            "--include",
            "--method",
            method,
            path,
        ];
        // What creates something is waited for until it ends, so that nobody does it twice.
        let seconds = match body {
            Some(_) => process::HANGS + 10,
            None => self.patience,
        };
        let (status, out, err) = self.run(&args, body, seconds, stop)?;
        let (code, out) = parts(&out);
        let answer = serde_json::from_slice::<Value>(out);
        if !status.success() {
            // 408 is a timeout.
            let refused = code.is_some_and(|code| code.starts_with('4') && code != "408");
            let mut said = vec![];
            if let Ok(answer) = &answer {
                for key in ["message", "error", "error_description", "errors"] {
                    words(&answer[key], &mut said);
                }
            }
            let text = if said.is_empty() {
                err
            } else {
                said.join("\n")
            };
            let text = visible(&own_git::readable(&text), &['\n']);
            ensure!(
                !text.is_empty(),
                "{} gave no reason ({status}).",
                self.tool.display()
            );
            if refused {
                return Err(Refused(text).into());
            }
            bail!(text);
        }
        answer.context("The host gave an answer that initd cannot read")
    }
}

/// The host said no, so nothing has changed there. After any other failure it may have.
#[derive(Debug)]
struct Refused(String);
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Refused {}

/// The code of an answer such as `HTTP/2.0 422 …`, and what follows its headers. Without a
/// connection there is no code.
fn parts(out: &[u8]) -> (Option<&str>, &[u8]) {
    if !out.starts_with(b"HTTP/") {
        return (None, out);
    }
    let mut rest = out;
    while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
        let line = &rest[..end];
        rest = &rest[end + 1..];
        if line.is_empty() || line == b"\r" {
            break;
        }
    }
    let first = out.split(|byte| *byte == b'\n').next();
    let first = first.and_then(|line| std::str::from_utf8(line).ok());
    (first.and_then(|line| line.split_whitespace().nth(1)), rest)
}

/// Every text in an error, whichever way the host nests it.
fn words(value: &Value, said: &mut Vec<String>) {
    match value {
        Value::String(text) if !said.contains(text) => said.push(text.clone()),
        Value::Array(all) => all.iter().for_each(|value| words(value, said)),
        // GitHub also gives codes for programs beside the text.
        Value::Object(all) => match all.get("message") {
            Some(text) => words(text, said),
            None => all.iter().for_each(|(name, value)| {
                let mut inner = vec![];
                words(value, &mut inner);
                said.extend(inner.iter().map(|text| format!("{name}: {text}")));
            }),
        },
        _ => {}
    }
}

/// A repository on a host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Repo {
    /// Such as `mira/shop`.
    pub name: String,
    id: u64,
    /// Its page. Empty when the host is not known well enough.
    pub web: String,
    pub default: String,
    /// It is a fork inside one organization, so owner and branch do not name its branches.
    twin: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Open,
    Draft,
    Merged,
    Closed,
}

/// A pull request that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub number: u64,
    pub title: String,
    pub link: String,
    pub state: State,
    /// Into which branch of which repository.
    pub base: String,
    pub into: String,
    /// The day it was merged or closed.
    pub day: String,
    /// Its last commit.
    pub head: String,
}
impl Request {
    pub fn open(&self) -> bool {
        matches!(self.state, State::Open | State::Draft)
    }
}

/// Whether the tool of the host can be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ready {
    /// initd uses none for this host.
    None,
    Missing,
    /// It says that nobody is signed in, in these words.
    Off(String),
    Yes,
}

/// What is known about pull requests for a branch that is on its server.
#[derive(Clone, Debug)]
pub(crate) struct Page {
    /// What it is about.
    spot: push::Spot,
    /// The name of the host. Empty for a server that is a folder.
    pub host: String,
    /// None when the person has to say it.
    pub kind: Option<Kind>,
    /// It only looks like that one.
    pub guess: bool,
    /// Where the pages of this host probably start. The person has to say if that is right.
    pub start: Option<String>,
    /// Who the tool is signed in as.
    pub account: String,
    /// The host name to sign in to.
    pub sign_in: String,
    pub ready: Ready,
    /// What the host said when it could not be asked.
    pub trouble: Option<String>,
    pub repo: Repo,
    /// Where a pull request can go. For a fork the original comes first.
    pub into: Vec<Repo>,
    pub found: Option<Request>,
    /// How the form starts.
    pub base: String,
    pub title: String,
    pub text: String,
    api: Option<Api>,
}

pub(crate) struct Look {
    pub plan: Plan,
    /// The branch that a worktree of initd was made from.
    pub source: Option<String>,
    /// What the server printed after the push.
    pub links: Vec<String>,
    pub saved: Vec<Saved>,
    /// None looks for them, so a new one is found without a restart.
    pub tools: Option<Tools>,
}

/// Find the host and ask it about this branch.
pub(crate) fn look(look: &Look, stop: &AtomicBool) -> Result<Page> {
    ensure!(offered(), "This build has no pull requests yet.");
    let plan = &look.plan;
    let mut page = Page {
        spot: plan.spot(),
        host: String::new(),
        kind: None,
        guess: false,
        start: None,
        account: String::new(),
        sign_in: String::new(),
        ready: Ready::None,
        trouble: None,
        repo: Repo::default(),
        into: vec![],
        found: None,
        base: String::new(),
        title: String::new(),
        text: String::new(),
        api: None,
    };
    let Some((at, saved)) = placed(plan.address(), &look.saved) else {
        return Ok(page);
    };
    page.host = at.host.clone();
    let said = saved.and_then(|s| KINDS.into_iter().find(|kind| kind.id() == s.kind));
    let known = known(&at);
    // Such as github.com-work in the settings of SSH.
    let alias = at.host.split_once('-').and_then(|(host, _)| {
        let host = host.to_owned();
        known_name(host)
    });
    let start = match (saved.filter(|s| !s.web.is_empty()), &at.web, &known) {
        (Some(saved), ..) => Some(saved.web.clone()),
        (_, _, Some((_, start))) => Some(start.clone()),
        (_, Some(web), _) => Some(web.clone()),
        _ => None,
    };
    let sign_in = start.as_deref().and_then(|start| Url::parse(start).ok());
    let sign_in = sign_in.and_then(|url| {
        let port = url
            .port()
            .map(|port| format!(":{port}"))
            .unwrap_or_default();
        Some(format!("{}{port}", url.host_str()?))
    });
    page.sign_in = sign_in.unwrap_or_else(|| at.host.clone());

    let env = own_git::shell();
    let tools = look.tools.clone().unwrap_or_else(|| Tools::find(&env));
    let api = |kind: Kind| {
        Some(Api {
            kind,
            tool: tools.of(kind)?.clone(),
            host: page.sign_in.clone(),
            env: env.clone(),
            patience: 60,
        })
    };
    let mut signed = false;
    page.kind = said.or(known.map(|(kind, _)| kind));
    if page.kind.is_none() {
        let mut there = [Kind::GitHub, Kind::GitLab]
            .into_iter()
            .filter(|kind| api(*kind).is_some_and(|api| matches!(api.signed_out(stop), Ok(None))));
        // Two that know it say nothing.
        page.kind = there.next().filter(|_| there.next().is_none());
        signed = page.kind.is_some();
    }
    if page.kind.is_none() {
        page.kind = shape(&at)
            .or_else(|| hint(&look.links))
            .or(alias.as_ref().map(|(kind, _)| *kind));
        page.guess = page.kind.is_some();
    }
    let Some(kind) = page.kind else {
        return Ok(page);
    };

    let mut parent = None;
    if kind.tool().is_some() {
        page.ready = Ready::Missing;
        if let Some(api) = api(kind) {
            let out = if signed {
                Ok(None)
            } else {
                api.signed_out(stop)
            };
            page.ready = Ready::Yes;
            // A slow tool says nothing about the sign-in.
            match out.and_then(|out| match out {
                Some(why) => Ok(Err(why)),
                None => repo(&api, &at.path, stop).map(Ok),
            }) {
                Ok(Ok((own, original))) => {
                    page.repo = own;
                    parent = original;
                    page.api = Some(api);
                }
                Ok(Err(why)) => page.ready = Ready::Off(why),
                Err(e) => page.trouble = Some(e.to_string()),
            }
        }
    }
    if page.api.is_none() {
        // The pages of an own server do not follow from an address for SSH.
        if start.is_none() && kind.has_form() {
            let guess = alias.map(|(_, start)| start);
            page.start = Some(guess.unwrap_or_else(|| format!("https://{}", at.host)));
        }
        let start = start.or_else(|| page.start.clone());
        page.repo = Repo {
            name: at.path.clone(),
            id: 0,
            twin: false,
            web: start
                .and_then(|start| at.page(kind, &start))
                .unwrap_or_default(),
            default: plan.default.clone().unwrap_or_default(),
        };
    }

    if let Some(original) = parent {
        page.into.push(original);
    }
    page.into.push(page.repo.clone());
    if page.api.is_none() && kind.takes_fork() {
        // Nobody can be asked about the original, but a second remote often is it.
        for (name, address) in plan.others(env.clone(), stop)? {
            let other = placed(&address, &look.saved).map(|(other, _)| other);
            let other = other.filter(|o| o.host == at.host && o.path != at.path);
            let web = other.as_ref().and_then(|other| {
                let start = page.repo.web.strip_suffix(at.path.as_str())?;
                other.page(kind, start.trim_end_matches('/'))
            });
            let (Some(other), Some(web)) = (other, web) else {
                continue;
            };
            let repo = Repo {
                name: other.path,
                web,
                ..page.repo.clone()
            };
            let first = if name == "upstream" {
                0
            } else {
                page.into.len()
            };
            page.into.insert(first, repo);
        }
    }
    if let Some(api) = &page.api {
        page.account = api.account(stop);
        match find(api, &page.into, &page.repo, &plan.name, stop) {
            Ok(found) => page.found = found,
            Err(e) => page.trouble = Some(e.to_string()),
        }
    }

    let source = look
        .source
        .clone()
        .filter(|name| plan.has(name) && *name != plan.name);
    let default = page.into.first().map(|repo| repo.default.clone());
    page.base = source
        .or(default.filter(|name| !name.is_empty()))
        .unwrap_or_else(|| "main".into());
    (page.title, page.text) = words_for(plan, kind, &page.base, stop)?;
    Ok(page)
}

fn known_name(host: String) -> Option<(Kind, String)> {
    known(&Address {
        host,
        user: String::new(),
        path: String::new(),
        web: None,
    })
}

/// How the title and the description start.
fn words_for(plan: &Plan, kind: Kind, base: &str, stop: &AtomicBool) -> Result<(String, String)> {
    const LISTED: usize = 50;
    let commits = plan.brings(base, stop)?;
    // Hosts take about 250 letters.
    const TITLE: usize = 200;
    let title = commits.first().map_or(&plan.name, |(subject, _)| subject);
    let mut title = visible(title, &[]);
    if let Some((end, _)) = title.char_indices().nth(TITLE) {
        title.truncate(end);
        title.push('…');
    }
    // Where the names are looked up in capitals or not, both are common.
    let folders: Vec<_> = kind
        .templates()
        .iter()
        .map(|path| path.rfind('/').map_or("", |end| &path[..=end]))
        .collect();
    let files = if folders.is_empty() {
        vec![]
    } else {
        // Without a folder Git lists the top.
        let named: Vec<_> = folders.iter().copied().filter(|f| !f.is_empty()).collect();
        [plan.files(&named), plan.files(&[])].concat()
    };
    let template = kind.templates().iter().find_map(|path| {
        let file = files.iter().find(|file| file.eq_ignore_ascii_case(path))?;
        plan.file(file)
    });
    let text = match (template, &commits[..]) {
        (Some(text), _) => text.replace("\r\n", "\n"),
        (None, []) => String::new(),
        (None, [(_, text)]) => {
            // Nobody wrote a commit as an order to the host. A backslash there is not shown.
            let lines = text.trim().lines().map(|line| {
                let start = line.len() - line.trim_start().len();
                let slash = if kind.carries_out(line) { "\\" } else { "" };
                format!("{}{slash}{}", &line[..start], &line[start..])
            });
            lines.collect::<Vec<_>>().join("\n")
        }
        (None, many) => {
            let mut lines: Vec<_> = many
                .iter()
                .take(LISTED)
                .map(|(s, _)| format!("- {s}"))
                .collect();
            if many.len() > LISTED {
                lines.push(format!("- and {} more", many.len() - LISTED));
            }
            lines.join("\n")
        }
    };
    // A hidden character could make it read as something else.
    Ok((title, visible(&text, &['\n', '\t'])))
}

fn repo(api: &Api, path: &str, stop: &AtomicBool) -> Result<(Repo, Option<Repo>)> {
    match api.kind {
        Kind::GitHub => github::repo(api, path, stop),
        _ => gitlab::repo(api, path, stop),
    }
}

/// The pull request of this branch: an open one, or else the last one.
fn find(
    api: &Api,
    into: &[Repo],
    from: &Repo,
    branch: &str,
    stop: &AtomicBool,
) -> Result<Option<Request>> {
    let mut old: Option<Request> = None;
    for repo in into {
        let found = match api.kind {
            Kind::GitHub => github::requests(api, repo, from, branch, stop)?,
            _ => gitlab::requests(api, repo, from, branch, stop)?,
        };
        for request in found {
            if request.open() {
                return Ok(Some(request));
            }
            if old.as_ref().is_none_or(|old| old.day < request.day) {
                old = Some(request);
            }
        }
    }
    Ok(old)
}

fn list(value: &Value) -> Result<&Vec<Value>> {
    value.as_array().context("The host gave no list")
}
/// Only an address for a browser is opened.
fn link(value: &Value) -> Result<String> {
    let text = value.as_str().unwrap_or_default();
    let web = text.starts_with("https://") || text.starts_with("http://");
    ensure!(
        web && text.is_ascii() && Url::parse(text).is_ok(),
        "The host gave no address"
    );
    Ok(text.into())
}
fn text(value: &Value) -> String {
    visible(value.as_str().unwrap_or_default(), &[])
}
/// `2026-12-25` of a time.
fn day(value: &Value) -> String {
    value
        .as_str()
        .and_then(|time| time.get(..10))
        .unwrap_or_default()
        .into()
}

/// What the check found in a title and text. It counts for nothing else.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    title: String,
    text: String,
    pub report: Report,
}
impl Found {
    /// Returns whether there is still something to look at.
    pub fn forget(&mut self, id: Id) -> bool {
        self.report.forget(id);
        !self.report.clear()
    }
    pub fn is_for(&self, title: &str, text: &str) -> bool {
        self.title == title && self.text == text
    }
}

/// What the person agreed to.
#[derive(Clone)]
pub(crate) struct Order {
    pub plan: Plan,
    pub page: Page,
    pub into: Repo,
    pub base: String,
    pub title: String,
    pub text: String,
    pub draft: bool,
    /// Whether those who maintain the original may push to the branch of a fork.
    pub edits: bool,
    /// Although the check found this.
    pub anyway: Option<Found>,
    pub fine: Fine,
}

#[derive(Clone, Debug)]
pub(crate) enum Done {
    Made(Request),
    /// The host made it, but not from the branch and commit that the person saw.
    Strange(Request),
    /// It failed for this reason, but it may be there or still come.
    Unsure(String),
    /// The check found something. Nothing was sent.
    Held(Found),
    /// A page for the browser, and whether the text was too long for its address.
    Form(String, bool),
}

fn held(order: &Order, check: Option<Check>) -> Option<Found> {
    let (title, text) = (&order.title, &order.text);
    let agreed = order.anyway.as_ref().is_some_and(|f| f.is_for(title, text));
    let report = check.filter(|_| !agreed)?(title, text, &order.fine);
    (!report.clear()).then(|| Found {
        title: title.clone(),
        text: text.clone(),
        report,
    })
}

/// The form of the host with everything filled in that its address takes.
pub(crate) fn form(order: &Order) -> Result<Done> {
    ensure!(offered(), "This build has no pull requests yet.");
    form_with(order, CHECK)
}
fn form_with(order: &Order, check: Option<Check>) -> Result<Done> {
    let kind = order.page.kind.context("Say first which host it is.")?;
    ensure!(
        order.page.start.is_none(),
        "Say first where the pages of this host are."
    );
    ensure!(order.page.spot == order.plan.spot(), ELSEWHERE);
    // An address stays in the history of the browser, so its text is checked too.
    if kind.takes_text()
        && let Some(found) = held(order, check)
    {
        return Ok(Done::Held(found));
    }
    let (address, cut) = address(kind, order);
    ensure!(
        !order.into.web.is_empty(),
        "initd does not know the page of this repository."
    );
    Ok(Done::Form(address, cut))
}

const ELSEWHERE: &str = "The remote or branch has changed. Look again first.";

/// Browsers and servers cut a longer one.
const LONGEST: usize = 6000;

fn address(kind: Kind, order: &Order) -> (String, bool) {
    let path = |name: &str| encoded(name, "/");
    let value = |name: &str| encoded(name, "");
    let (web, branch) = (
        order.into.web.trim_end_matches('/'),
        order.plan.name.as_str(),
    );
    let (from, base) = (value(branch), value(&order.base));
    let fork = order.into.name != order.page.repo.name;
    // A server in a subfolder has more in front of it.
    let owner = |repo: &Repo| repo.name.rsplit('/').nth(1).unwrap_or_default().to_owned();
    let mine = owner(&order.page.repo);
    let head = if !fork {
        path(branch)
    } else if kind == Kind::GitHub && mine.eq_ignore_ascii_case(&owner(&order.into)) {
        // The owner alone would name the original.
        let name = order.page.repo.name.rsplit('/').next().unwrap_or_default();
        format!("{}:{}:{}", path(&mine), path(name), path(branch))
    } else {
        format!("{}:{}", path(&mine), path(branch))
    };
    let compare = format!("{web}/compare/{}...{head}", path(&order.base));
    let (start, title, text) = match kind {
        Kind::GitHub => (format!("{compare}?quick_pull=1"), "title", "body"),
        Kind::Gitea => (format!("{compare}?expand=1"), "title", "body"),
        Kind::GitLab => {
            let key = |name: &str| format!("merge_request%5B{name}%5D");
            let (source, target) = (key("source_branch"), key("target_branch"));
            (
                format!("{web}/-/merge_requests/new?{source}={from}&{target}={base}"),
                "merge_request%5Btitle%5D",
                "merge_request%5Bdescription%5D",
            )
        }
        Kind::Forgejo => (compare, "", ""),
        Kind::Azure => (
            format!("{web}/pullrequestcreate?sourceRef={from}&targetRef={base}"),
            "",
            "",
        ),
        Kind::Bitbucket => (
            format!("{web}/pull-requests/new?source={from}&dest={base}"),
            "",
            "",
        ),
        Kind::BitbucketServer => (
            format!("{web}/pull-requests?create&sourceBranch={from}&targetBranch={base}"),
            "",
            "",
        ),
        Kind::Other => (web.to_owned(), "", ""),
    };
    if title.is_empty() {
        return (start, false);
    }
    let titled = format!("{start}&{title}={}", value(&order.title));
    let whole = format!("{titled}&{text}={}", value(&order.text));
    let short = |address: &String| address.len() <= LONGEST;
    match () {
        () if short(&whole) => (whole, false),
        () if short(&titled) => (titled, true),
        () => (start, true),
    }
}

/// Create a pull request through the tool of the host.
pub(crate) fn create(order: &Order, stop: &AtomicBool) -> Result<Done> {
    ensure!(offered(), "This build has no pull requests yet.");
    create_with(order, CHECK, stop)
}
fn create_with(order: &Order, check: Option<Check>, stop: &AtomicBool) -> Result<Done> {
    let (plan, page) = (&order.plan, &order.page);
    let api = page
        .api
        .as_ref()
        .context("The tool of this host is not ready.")?;
    let noun = api.kind.noun();
    ensure!(page.spot == plan.spot(), ELSEWHERE);
    ensure!(!order.title.trim().is_empty(), "Write a title first.");
    ensure!(
        !order.base.trim().is_empty(),
        "Say first into which branch it goes."
    );
    ensure!(
        order.into != page.repo || order.base != plan.name,
        "{} cannot go into itself.",
        plan.name
    );
    ensure!(
        page.into.contains(&order.into),
        "This {noun} would go somewhere else."
    );
    if let Some(found) = held(order, check) {
        return Ok(Done::Held(found));
    }
    ensure!(
        push::stands(plan, stop)?,
        "The branch on the server has changed. Look again first."
    );
    // Another account can be chosen in a terminal at any time, also one that may not ask this.
    if !page.account.is_empty() {
        let (who, was) = (api.account(stop), &page.account);
        ensure!(
            !who.is_empty(),
            "It is not known any more who it would be from. Before, it was {was}. Look again first."
        );
        ensure!(
            who == *was,
            "It would be from {who} now, not from {was}. Look again first."
        );
    }
    let made = match api.kind {
        Kind::GitHub => github::create(api, order, stop),
        _ => gitlab::create(api, order, stop),
    };
    let why = match made {
        Ok((request, true)) => return Ok(Done::Made(request)),
        Ok((request, false)) => return Ok(Done::Strange(request)),
        Err(e) => e,
    };
    // It may be there all the same, for example after a broken connection.
    let into = std::slice::from_ref(&order.into);
    match find(api, into, &page.repo, &plan.name, stop) {
        Ok(Some(request)) if request.open() => Ok(Done::Made(request)),
        _ if why.is::<Refused>() || why.is::<process::Busy>() => Err(why),
        _ => Ok(Done::Unsure(why.to_string())),
    }
}

#[cfg(test)]
pub(crate) mod tests;
