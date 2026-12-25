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

/// For work that is not cancelled.
static NEVER: AtomicBool = AtomicBool::new(false);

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

    /// Marketplaces write these, so they stay on one line and show nothing else.
    pub fn describe(&self) -> String {
        let text = match self {
            Self::Unknown => "Not stated".into(),
            Self::Remote => "OpenAI’s catalogue".into(),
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
        };
        clean(&text, 400)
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

/// The plugins that come along with another one, by id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Along {
    /// Installed and turned on whenever it is.
    pub needs: Vec<String>,
    /// Installed with it once, and it works without them.
    pub options: Vec<String>,
    /// What stands there and is no name that initd knows how to read.
    pub unread: Vec<String>,
}
impl Along {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Those that a new installation brings.
    pub fn all(&self) -> impl Iterator<Item = &String> {
        self.needs.iter().chain(&self.options)
    }

    pub fn gaps(&self, id: &str) -> impl Iterator<Item = String> {
        self.unread
            .iter()
            .map(move |text| format!("{id} names a plugin that initd cannot read: {text}"))
    }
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
    /// What Codex calls a plugin that it keeps itself. Two of them can have the same `id`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// The other plugins that the marketplace names for it.
    #[serde(skip_serializing_if = "Along::is_empty")]
    pub along: Along,
    /// What the marketplace itself sets for it, such as `mcpServers`. Its files do not have this.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub inline: serde_json::Map<String, serde_json::Value>,
    /// Why the provider does not let you install it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refused: String,
    /// Its place in the provider's list, the most used or featured first.
    pub place: u32,
    #[serde(skip)]
    pub state: Option<State>,
    /// Where its installed files are.
    #[serde(skip)]
    pub folder: Option<PathBuf>,
    /// Installed, but in none of the marketplaces.
    #[serde(skip)]
    pub loose: bool,
    /// The CLI reads it where the marketplace has it, so there is never an older copy.
    #[serde(skip)]
    pub live: bool,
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
    /// The same in full, to compare them.
    pub lines: Vec<String>,
    /// The settings of its servers by name, if its files are on this computer.
    pub servers: Vec<(String, serde_json::Value)>,
    /// Tokens in every session, and then by part when one is used.
    pub cost: Option<(String, Vec<(String, String)>)>,
    pub links: Vec<(&'static str, String)>,
    /// Why the parts are not known.
    pub note: String,
    /// What the CLI left out, so that silence does not look like a good sign.
    pub gaps: Vec<String>,
    /// Plugins that are installed and turned on along with it, by id.
    pub needs: Vec<String>,
    /// What was read for this plugin and for those it needs. If it is something else when the
    /// user says yes, the yes was for another plugin.
    pub marks: Vec<(String, String)>,
    /// What an update has that the installed version does not, by kind.
    pub news: Option<Vec<(String, String)>>,
}

/// What the marketplace has instead of an installed plugin.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum New {
    Version(String),
    /// Other files, and no version that tells them apart.
    Files,
    /// Only the CLI can find out.
    Unknown,
}

/// An installed plugin next to what its marketplace offers now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    /// The installed version.
    pub from: String,
    pub new: Option<New>,
    /// As the marketplace has it, with the version that the CLI would install.
    pub plugin: Plugin,
}

/// What the user saw before a change.
#[derive(Clone, Debug)]
pub(crate) struct Review {
    pub plugin: Plugin,
    /// The installed version that an update replaces.
    pub from: Option<String>,
    pub marks: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Install,
    Remove,
    TurnOn,
    TurnOff,
    Update,
}

/// An app whose account the plugin uses, with the page to connect it.
pub(crate) type App = (String, String);

#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Done {
        note: String,
        apps: Vec<App>,
        /// Other plugins that were installed or turned on too.
        also: Vec<String>,
    },
    /// The marketplace has something else now than the user saw. Nothing was changed.
    Moved(Box<Plugin>),
    /// Nothing is installed yet. The marketplace wants to run this command, and the CLI
    /// accepts it only with its hash.
    Command { command: String, hash: String },
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Catalogue {
    pub saved: i64,
    /// When the marketplaces themselves were last asked. Claude Code answers from its own copy.
    pub checked: i64,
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
        Provider::Claude => claude::installed(info, &NEVER),
        Provider::Codex => codex::installed(info),
    }?;
    plugins.iter_mut().for_each(Plugin::index);
    Ok(plugins)
}

/// Let the CLI ask its marketplaces what they have now. This changes no plugin.
pub(crate) fn refresh(p: Provider, info: &Installation) -> Result<()> {
    match p {
        Provider::Claude => claude::refresh(info),
        // Codex asks its service for each list.
        Provider::Codex => Ok(()),
    }
}

/// Ask for the whole catalogue and keep it for the next time.
pub(crate) fn catalogue(
    p: Provider,
    info: &Installation,
    dir: &Path,
    refreshed: bool,
) -> Result<Catalogue> {
    let mut plugins = match p {
        Provider::Claude => claude::catalogue(info),
        Provider::Codex => codex::catalogue(info),
    }?;
    plugins.sort_by_key(|plugin| plugin.place);
    let saved = jiff::Timestamp::now().as_second();
    let list = Catalogue {
        saved,
        checked: if refreshed || p == Provider::Codex {
            saved
        } else {
            self::saved(dir, p).map_or(0, |list| list.checked)
        },
        plugins,
    };
    // Without a saved list the next visit only starts slower.
    let _ = save(dir, p, &list);
    let mut list = list;
    list.plugins.iter_mut().for_each(Plugin::index);
    Ok(list)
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
        Provider::Codex => codex::details(info, plugin, cancel),
    }
}

/// Compare what is installed with what the marketplaces offer. `known` are the last answers, which
/// save a download where nothing moved. Codex has no command to update one plugin.
pub(crate) fn offers(
    p: Provider,
    installed: &[Plugin],
    offered: &[Plugin],
    known: &HashMap<String, Offer>,
    cancel: &AtomicBool,
) -> Result<HashMap<String, Offer>> {
    match p {
        Provider::Claude => claude::offers(installed, offered, known, cancel),
        Provider::Codex => Ok(HashMap::new()),
    }
}

/// What an update adds, compared with the installed version.
pub(crate) fn news(
    p: Provider,
    info: &Installation,
    installed: &Plugin,
    offered: &Plugin,
    cancel: &AtomicBool,
) -> Result<Details> {
    ensure!(p == Provider::Claude, "{} has no such command", p.name());
    claude::news(info, installed, offered, cancel)
}

/// Whether the marketplace still offers what the user saw, and if not, what it has now.
fn moved(p: Provider, info: &Installation, review: &Review) -> Result<Option<Plugin>> {
    let (mut now, marks) = match p {
        Provider::Claude => claude::again(info, review),
        Provider::Codex => codex::again(info, review),
    }?;
    now.index();
    let seen = &review.plugin;
    let same = now.source == seen.source
        && now.along == seen.along
        && now.inline == seen.inline
        && marks == review.marks;
    Ok((!same).then_some(now))
}

/// Change one plugin, then ask the CLI again whether it did.
pub(crate) fn change(
    p: Provider,
    info: &Installation,
    review: &Review,
    change: Change,
    accept: Option<&str>,
) -> Result<(Outcome, Vec<Plugin>)> {
    let plugin = &review.plugin;
    ensure!(valid_id(&plugin.id), "Invalid plugin name");
    let before = installed(p, info)?;
    let state = before.iter().find(|other| other.id == plugin.id);
    if let Some(fixed) = state.and_then(|other| other.state.as_ref()?.fixed) {
        bail!("{fixed}");
    }
    // Two plugins of Codex can share a name, and someone can swap them outside initd.
    ensure!(
        state.is_none_or(|other| other.remote == plugin.remote),
        "Another plugin with this name is installed now. Nothing was changed."
    );
    if change == Change::Update {
        ensure!(
            state.is_some() && state.map(|now| &now.version) == review.from.as_ref(),
            "Another version is installed now. Nothing was changed."
        );
    }
    let fetches = change == Change::Update || change == Change::Install && state.is_none();
    if fetches && let Some(now) = moved(p, info, review)? {
        return Ok((Outcome::Moved(Box::new(now)), before));
    }
    let mut outcome = match p {
        Provider::Claude => claude::change(info, plugin, change, accept),
        Provider::Codex => codex::change(info, plugin, change),
    }?;
    let now = installed(p, info).with_context(|| {
        format!(
            "{} finished, but its plugins could not be read again",
            p.name()
        )
    })?;
    if let Outcome::Done { also, .. } = &mut outcome {
        let on = |list: &[Plugin], id: &str| {
            let mut list = list.iter().filter(|plugin| plugin.id == id);
            list.any(|plugin| plugin.state.as_ref().is_some_and(|s| s.enabled))
        };
        let new = |other: &&Plugin| {
            other.id != plugin.id && on(&now, &other.id) && !on(&before, &other.id)
        };
        also.extend(now.iter().filter(new).map(|other| other.id.clone()));
    }
    if matches!(outcome, Outcome::Done { .. }) {
        let state = now
            .iter()
            .find(|other| other.id == plugin.id)
            .and_then(|other| other.state.as_ref());
        let (done, still) = match change {
            Change::Install | Change::Update => (state.is_some(), "did not install it"),
            Change::Remove => (state.is_none(), "still has it"),
            Change::TurnOn => (state.is_some_and(|s| s.enabled), "keeps it off"),
            Change::TurnOff => (state.is_none_or(|s| !s.enabled), "keeps it on"),
        };
        ensure!(
            done,
            "{} {still}. Another setting may decide this.",
            p.name()
        );
        let version = now.iter().find(|other| other.id == plugin.id);
        let version = version.map_or("", |other| &other.version);
        ensure!(
            change != Change::Update || plugin.version.is_empty() || version == plugin.version,
            "{} now has version {version}, not {}. Check what it does.",
            p.name(),
            plugin.version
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
    let key = |plugin: &Plugin| plugin.name().to_ascii_lowercase();
    let mut named: HashMap<String, [Vec<&Plugin>; 2]> = HashMap::new();
    for plugin in codex {
        named.entry(key(plugin)).or_default()[1].push(plugin);
    }
    for plugin in claude {
        if let Some([ours, _]) = named.get_mut(&key(plugin)) {
            ours.push(plugin);
        }
    }
    let mut found = vec![];
    for [ours, theirs] in named.values() {
        let of = |codex: &Plugin| -> Vec<(&Plugin, Evidence)> {
            let ours = ours.iter();
            ours.filter_map(|claude| Some((*claude, evidence(claude, codex)?)))
                .collect()
        };
        for codex in theirs {
            let mut same = of(codex);
            // Where Claude gets the files is a fact, so such a plugin beats one that only names the
            // address. A claim on both sides counts when nobody else makes it.
            if same.iter().any(|(_, evidence)| evidence.proven) {
                same.retain(|(_, evidence)| evidence.proven);
            } else if same.len() > 1 {
                continue;
            }
            // One plugin can be in two marketplaces. Prefer the installed, then the most used.
            same.sort_by_key(|(plugin, _)| (plugin.state.is_none(), plugin.place));
            let Some((claude, evidence)) = same.into_iter().next() else {
                continue;
            };
            // Two plugins of Codex that fit leave it open as well.
            let mut others = theirs.iter().filter(|other| other.id != codex.id);
            if others.all(|other| of(other).iter().all(|(plugin, _)| plugin.id != claude.id)) {
                found.push((claude.id.clone(), codex.id.clone(), evidence.text));
            }
        }
    }
    found
}

struct Evidence {
    /// The files of the Claude plugin come from the repository that Codex names.
    proven: bool,
    text: String,
}

fn evidence(claude: &Plugin, codex: &Plugin) -> Option<Evidence> {
    let site = |plugin: &Plugin| repository(&plugin.website);
    let theirs = [codex.source.repository(), site(codex)];
    if let Some(ours) = claude.source.repository() {
        if theirs[0].as_ref() == Some(&ours) {
            return Some(Evidence {
                proven: true,
                text: format!("Same repository: {ours}"),
            });
        }
        if theirs[1].as_ref() == Some(&ours) {
            return Some(Evidence {
                proven: true,
                text: format!("Codex links to the repository of Claude’s: {ours}"),
            });
        }
    }
    let claim = |place: String| Evidence {
        proven: false,
        text: format!("Both say their website is {place}, which nobody checks"),
    };
    if let Some(ours) = site(claude)
        && theirs.iter().flatten().any(|other| *other == ours)
    {
        return Some(claim(ours));
    }
    let ours = own_site(&claude.website)?;
    (own_site(&codex.website)? == ours).then(|| claim(ours))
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
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Whether the page can show all of this as it is.
fn visible(text: &str) -> bool {
    let plain = |c: char| matches!(c, ' ' | '\n' | '\t');
    !text
        .chars()
        .any(|c| hidden(c) || !plain(c) && (c.is_control() || c.is_whitespace()))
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
    // An address can hold a login, but its host says what went wrong where.
    let words = text.trim_start_matches(['✘', ' ']).split(' ').map(|word| {
        let start = word.find("https://").or_else(|| word.find("http://"));
        let place = start.and_then(|at| Some(format!("{}{}", &word[..at], host(&word[at..])?)));
        place.unwrap_or_else(|| word.to_owned())
    });
    let text = process::failure_detail(&words.collect::<Vec<_>>().join(" "));
    match text.as_str() {
        "" => "No reason was given".into(),
        process::HIDDEN => "The reason is not shown, as it may hold a password or key".into(),
        _ => clean(&text, 500),
    }
}

/// A hook runs a command. The rest is what a chat may use without asking.
pub fn does(permission: &str) -> &'static str {
    if permission.starts_with("Hook ") {
        "Runs"
    } else {
        "May use"
    }
}

/// An error for the page. Some of its words can come from the internet.
pub(crate) fn told(error: &anyhow::Error) -> String {
    clean(&format!("{error:#}"), 600)
}
