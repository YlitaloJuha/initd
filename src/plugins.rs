//! The plugins of Claude Code and Codex, read and changed through the CLIs themselves. Plugins
//! can run code on this computer, so nothing here is offered to an agent. Only the Plugins page
//! calls it. Names, sources and texts come from the internet and are checked before use.
pub(crate) mod claude;
pub(crate) mod codex;
mod source;
#[cfg(all(test, unix))]
pub(crate) mod tests;

use crate::{
    model::Provider,
    process,
    provider::{Installation, cli},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

/// Where the files of a plugin come from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) enum Source {
    #[default]
    Unknown,
    /// Kept by the provider, which does not say where the files are.
    Remote,
    Folder(PathBuf),
    Git {
        url: String,
        path: String,
        commit: String,
    },
    /// The marketplace runs this on the computer to install it.
    Command(String),
    Package(String),
}
impl Source {
    /// The repository without scheme, user or ending, such as github.com/owner/name.
    pub fn repository(&self) -> Option<String> {
        match self {
            Self::Git { url, .. } => repository(url),
            _ => None,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Unknown => "Not stated".into(),
            Self::Remote => "Kept by OpenAI".into(),
            Self::Folder(path) => path.display().to_string(),
            Self::Git { url, path, commit } => {
                let mut text = self.repository().unwrap_or_else(|| url.clone());
                if !path.is_empty() {
                    text += &format!(" · {path}");
                }
                if !commit.is_empty() {
                    text += &format!(" · {}", commit.chars().take(7).collect::<String>());
                }
                text
            }
            Self::Command(command) => format!("Runs {command}"),
            Self::Package(name) => format!("npm · {name}"),
        }
    }
}

/// How an installed plugin is set.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub enabled: bool,
    /// Comes with the CLI and can only be turned off.
    pub builtin: bool,
    /// Why it cannot be changed here.
    pub fixed: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Plugin {
    /// `name@marketplace`, as both CLIs write it.
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub about: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub publisher: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub website: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub source: Source,
    /// The file of a marketplace on this computer, which Codex asks for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market: Option<PathBuf>,
    /// Why the provider does not let you install it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refused: String,
    /// Its place in the provider's list, the most used or featured first.
    pub place: u32,
    #[serde(skip)]
    pub state: Option<State>,
    /// Installed, but in none of the marketplaces.
    #[serde(skip)]
    pub loose: bool,
    /// What the search looks through.
    #[serde(skip)]
    pub find: String,
}
impl Plugin {
    pub fn name(&self) -> &str {
        self.id.split_once('@').map_or(&self.id, |(name, _)| name)
    }
    pub fn marketplace(&self) -> &str {
        self.id.split_once('@').map_or("", |(_, market)| market)
    }
    pub fn title(&self) -> &str {
        if self.title.is_empty() {
            self.name()
        } else {
            &self.title
        }
    }
    fn index(&mut self) {
        self.find = format!(
            "{}\n{}\n{}\n{}",
            self.title, self.id, self.publisher, self.about
        )
        .to_lowercase();
    }
}

/// An MCP server that waits for the user to sign in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Server {
    /// As the CLI wants it.
    pub name: String,
    /// The name of the plugin that brings it, if the CLI says so.
    pub plugin: Option<String>,
}
impl Server {
    /// The last part of names such as `plugin:notion:notion`.
    pub fn label(&self) -> &str {
        self.name.rsplit(':').next().unwrap_or(&self.name)
    }
    /// These belong to the account at claude.ai and not to this computer.
    pub fn connector(&self) -> bool {
        self.name.starts_with("claude.ai ")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Part {
    pub kind: String,
    pub count: usize,
    pub names: Vec<String>,
}

/// What a plugin adds and costs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Details {
    pub about: String,
    pub parts: Vec<Part>,
    /// Commands that its hooks run and tools it may use without asking.
    pub permissions: Vec<String>,
    /// Tokens in every session, and then by part when one is used.
    pub cost: Option<(String, Vec<(String, String)>)>,
    pub links: Vec<(&'static str, String)>,
    /// Why the parts are not known.
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Install,
    Remove,
    TurnOn,
    TurnOff,
}

/// An app whose account the plugin uses, with the page to connect it.
pub(crate) type App = (String, String);

#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Done {
        note: String,
        apps: Vec<App>,
    },
    /// Nothing is installed yet. The marketplace wants to run this command, and the CLI
    /// accepts it only with its hash.
    Command {
        command: String,
        hash: String,
    },
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Catalogue {
    pub saved: i64,
    pub plugins: Vec<Plugin>,
}

fn file(dir: &Path, p: Provider) -> PathBuf {
    dir.join(format!("plugins-{}.json", p.cli()))
}

/// The last list, if there is one that this version can read.
pub(crate) fn saved(dir: &Path, p: Provider) -> Option<Catalogue> {
    let mut list: Catalogue = serde_json::from_slice(&std::fs::read(file(dir, p)).ok()?).ok()?;
    list.plugins.retain(|plugin| valid_id(&plugin.id));
    list.plugins.iter_mut().for_each(Plugin::index);
    Some(list)
}

fn save(dir: &Path, p: Provider, list: &Catalogue) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    let mut out = std::io::BufWriter::new(&mut temp);
    serde_json::to_writer(&mut out, list)?;
    std::io::Write::flush(&mut out)?;
    drop(out);
    temp.persist(file(dir, p))?;
    Ok(())
}

/// The CLI as it was when it was checked, in an empty folder, so that no project adds to it.
struct Cli {
    exe: PathBuf,
    dir: tempfile::TempDir,
}
impl Cli {
    fn new(p: Provider, info: &Installation) -> Result<Self> {
        ensure!(
            info.fingerprint.is_some() && info.fingerprint == process::fingerprint(&info.exe),
            "Check {} again in Providers",
            p.name()
        );
        Ok(Self {
            exe: info.exe.clone(),
            dir: tempfile::tempdir()?,
        })
    }
    fn command(&self) -> std::process::Command {
        let mut cmd = cli(&self.exe);
        cmd.current_dir(self.dir.path());
        cmd
    }
}

pub(crate) fn installed(p: Provider, info: &Installation) -> Result<Vec<Plugin>> {
    let mut plugins = match p {
        Provider::Claude => claude::installed(info),
        Provider::Codex => codex::installed(info),
    }?;
    plugins.iter_mut().for_each(Plugin::index);
    Ok(plugins)
}

/// Ask for the whole catalogue and keep it for the next time.
pub(crate) fn catalogue(p: Provider, info: &Installation, dir: &Path) -> Result<Catalogue> {
    let mut plugins = match p {
        Provider::Claude => claude::catalogue(info),
        Provider::Codex => codex::catalogue(info),
    }?;
    plugins.sort_by_key(|plugin| plugin.place);
    let list = Catalogue {
        saved: jiff::Timestamp::now().as_second(),
        plugins,
    };
    // Without a saved list the next visit only starts slower.
    let _ = save(dir, p, &list);
    let Catalogue { saved, mut plugins } = list;
    plugins.iter_mut().for_each(Plugin::index);
    Ok(Catalogue { saved, plugins })
}

/// The MCP servers that need a sign-in. This starts none of the servers on this computer.
pub(crate) fn servers(p: Provider, info: &Installation) -> Result<Vec<Server>> {
    match p {
        Provider::Claude => claude::servers(info),
        Provider::Codex => codex::servers(info),
    }
}

pub(crate) fn details(
    p: Provider,
    info: &Installation,
    plugin: &Plugin,
    cancel: &AtomicBool,
) -> Result<Details> {
    match p {
        Provider::Claude => claude::details(info, plugin, cancel),
        Provider::Codex => codex::details(info, plugin),
    }
}

/// Change one plugin, then ask the CLI again whether it did.
pub(crate) fn change(
    p: Provider,
    info: &Installation,
    plugin: &Plugin,
    change: Change,
    accept: Option<&str>,
) -> Result<(Outcome, Vec<Plugin>)> {
    ensure!(valid_id(&plugin.id), "Invalid plugin name");
    let outcome = match p {
        Provider::Claude => claude::change(info, plugin, change, accept),
        Provider::Codex => codex::change(info, plugin, change),
    }?;
    let now = installed(p, info).with_context(|| {
        format!(
            "{} finished, but its plugins could not be read again",
            p.name()
        )
    })?;
    if matches!(outcome, Outcome::Done { .. }) {
        let state = now
            .iter()
            .find(|other| other.id == plugin.id)
            .and_then(|other| other.state.as_ref());
        let (done, still) = match change {
            Change::Install => (state.is_some(), "did not install it"),
            Change::Remove => (state.is_none(), "still has it"),
            Change::TurnOn => (state.is_some_and(|s| s.enabled), "keeps it off"),
            Change::TurnOff => (state.is_none_or(|s| !s.enabled), "keeps it on"),
        };
        ensure!(
            done,
            "{} {still}. Another setting may decide this.",
            p.name()
        );
    }
    Ok((outcome, now))
}

/// Sign in to one MCP server. The CLI keeps the login. `link` gets the page to open.
pub(crate) fn sign_in(
    p: Provider,
    info: &Installation,
    server: &str,
    cancel: &AtomicBool,
    link: impl Fn(String),
) -> Result<()> {
    match p {
        Provider::Claude => claude::sign_in(info, server, cancel, link),
        Provider::Codex => codex::sign_in(info, server, cancel, link),
    }
}

/// Which plugins are the same for Claude and Codex, by id, and how that is known. The same name
/// is not enough, as anyone can use it.
pub(crate) fn pairs(claude: &[Plugin], codex: &[Plugin]) -> Vec<(String, String, String)> {
    let mut named: HashMap<String, Vec<&Plugin>> = HashMap::new();
    for plugin in codex {
        let name = plugin.name().to_ascii_lowercase();
        named.entry(name).or_default().push(plugin);
    }
    // One plugin can be in two marketplaces of Claude. Prefer the installed, then the most used.
    let mut order: Vec<_> = claude
        .iter()
        .filter(|plugin| named.contains_key(&plugin.name().to_ascii_lowercase()))
        .collect();
    order.sort_by_key(|plugin| (plugin.state.is_none(), plugin.place));
    let mut found: Vec<(String, String, String)> = vec![];
    for plugin in order {
        let others = &named[&plugin.name().to_ascii_lowercase()];
        let mut same = others
            .iter()
            .filter_map(|other| Some((other, evidence(plugin, other)?)));
        if let (Some((other, why)), None) = (same.next(), same.next())
            && found.iter().all(|(_, id, _)| *id != other.id)
        {
            found.push((plugin.id.clone(), other.id.clone(), why));
        }
    }
    found
}

fn evidence(a: &Plugin, b: &Plugin) -> Option<String> {
    let repositories = |p: &Plugin| [p.source.repository(), repository(&p.website)];
    let theirs = repositories(b);
    if let Some(same) = repositories(a)
        .into_iter()
        .flatten()
        .find(|ours| theirs.iter().flatten().any(|other| other == ours))
    {
        return Some(format!("Both name {same} as their source."));
    }
    let site = own_site(&a.website)?;
    (own_site(&b.website)? == site).then(|| format!("Both name {site} as their website."))
}

fn host(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    matches!(url.scheme(), "http" | "https")
        .then(|| host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

const FORGES: &[&str] = &["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];

/// The owner and name of a repository at one of the large hosts.
fn repository(address: &str) -> Option<String> {
    let host = host(address)?;
    if !FORGES.contains(&host.as_str()) {
        return None;
    }
    let url = url::Url::parse(address).ok()?;
    let mut parts = url.path_segments()?.filter(|part| !part.is_empty());
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    Some(format!("{host}/{owner}/{name}").to_ascii_lowercase())
}

/// A host that belongs to one publisher. On these others publish as well.
fn own_site(address: &str) -> Option<String> {
    const SHARED: &[&str] = &[
        "npmjs.com",
        "pypi.org",
        "chatgpt.com",
        "openai.com",
        "claude.ai",
        "claude.com",
        "anthropic.com",
        "google.com",
        "sites.google.com",
        "docs.google.com",
        "notion.site",
        "linkedin.com",
        "x.com",
        "medium.com",
        "youtube.com",
        "gist.github.com",
        "raw.githubusercontent.com",
        "huggingface.co",
        "apps.apple.com",
        "play.google.com",
    ];
    host(address).filter(|h| !FORGES.contains(&h.as_str()) && !SHARED.contains(&h.as_str()))
}

fn valid_name(name: &str) -> bool {
    name.len() <= 128
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

fn valid_id(id: &str) -> bool {
    id.split_once('@')
        .is_some_and(|(name, market)| valid_name(name) && valid_name(market))
}

/// Marks that show nothing or turn text around.
fn hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// Whether the page can show all of this as it is.
fn visible(text: &str) -> bool {
    !text
        .chars()
        .any(|c| hidden(c) || c.is_control() && !matches!(c, '\n' | '\t'))
}

/// One line of at most `max` characters, without controls or marks that turn text around.
fn clean(text: &str, max: usize) -> String {
    let mut line = String::new();
    let mut left = max;
    for word in text.split(|c: char| c.is_whitespace() || c.is_control()) {
        let mut word = word.chars().filter(|c| !hidden(*c)).peekable();
        if word.peek().is_none() {
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        for c in word {
            if left == 0 {
                line.push('…');
                return line;
            }
            left -= 1;
            line.push(c);
        }
    }
    line
}

/// A web page that is safe to offer as a link.
fn page(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && address.len() <= 16384)
        .then(|| url.into())
}

fn sign_in_page(address: Option<&str>) -> Result<String> {
    match address.and_then(page) {
        Some(page) => Ok(page),
        None => bail!("The server gave no secure sign-in page"),
    }
}

/// What a CLI said about a failure, without private details.
fn said(text: &str) -> String {
    let text = process::failure_detail(text.trim_start_matches(['✘', ' ']));
    if text.is_empty() {
        "No reason was given".into()
    } else {
        text
    }
}
