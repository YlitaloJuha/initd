//! Push one branch to its remote. It is plain Git, so it works with every host.
//! What is new is asked from the server, because the last fetch may be weeks old.
use super::{
    changes, history,
    leaks::{self, Report},
    own_git::{self, Env, OwnGit, known_as},
    process, trees,
};
use crate::{
    provider::interaction::visible,
    secrets::{Fine, Id},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::HashMap,
    io::{Seek, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Reads the commits that are about to leave this computer and names each key or password in
/// them with its commit, file and line, and what it could not read.
type Check = fn(&Path, &[String], &Fine, &AtomicBool) -> Result<Report>;

/// Without it no release offers a push.
const CHECK: Option<Check> = Some(leaks::commits);
pub(crate) const CHECKED: bool = CHECK.is_some();

/// Whether this build may push at all.
pub(crate) fn offered() -> bool {
    allowed(CHECKED, cfg!(debug_assertions))
}
fn allowed(checked: bool, debug: bool) -> bool {
    checked || debug
}

/// What the person chose for one branch where Git's settings do not say it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Want {
    pub branch: String,
    pub remote: Option<String>,
    pub name: Option<String>,
}
impl Want {
    /// Another branch starts without a choice.
    pub fn on(&self, branch: &str) -> Self {
        if self.branch == branch {
            return self.clone();
        }
        Self {
            branch: branch.into(),
            ..Self::default()
        }
    }
}

#[derive(Debug)]
pub(crate) enum Look {
    /// Choose one of these remotes for this branch.
    Remotes(String, Vec<String>),
    /// The branch follows one of another name. Choose that one or a new one.
    Names(String, String),
    Ready(Box<Plan>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    New,
    Ahead,
    /// The server has commits that this branch does not have.
    Behind,
    Same,
}

/// What a push would do.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub branch: String,
    /// As it is shown. It can be an address, then without a sign-in.
    pub remote: String,
    /// Without a sign-in.
    pub address: String,
    /// The name of the branch on the server.
    pub name: String,
    pub head: String,
    pub state: State,
    /// ID and subject, newest first.
    pub commits: Vec<(String, String)>,
    /// How many of them were on the server at the last fetch. Others can have added to a branch
    /// since, and then nobody here can tell whether it still has them.
    pub old: usize,
    /// It goes straight to the server's default branch.
    pub main: bool,
    /// Nothing is on the server yet.
    pub first: bool,
    /// Changed files, which stay here.
    pub left: usize,
    /// The last commit of that branch on the server.
    tip: Option<String>,
    /// The default branch there, if the server names one.
    pub default: Option<String>,
    server: Arc<Server>,
    want: Want,
    /// A remote can be a path from here, so another folder is another place.
    root: PathBuf,
    way: Way,
}
/// The commit of a branch at one place. A page about it counts for no other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    root: PathBuf,
    way: Way,
    name: String,
    head: String,
}
impl Plan {
    pub fn spot(&self) -> Spot {
        Spot {
            root: self.root.clone(),
            way: self.way.clone(),
            name: self.name.clone(),
            head: self.head.clone(),
        }
    }
    /// Whether everything that the person agreed to is the same.
    fn same(&self, other: &Self) -> bool {
        let place = |p: &Self| {
            let place = (p.root.clone(), p.branch.clone());
            (place, p.way.clone(), p.name.clone())
        };
        let what = |p: &Self| (p.head.clone(), p.tip.clone(), p.state, p.main, p.first);
        place(self) == place(other) && what(self) == what(other) && self.ids() == other.ids()
    }
    fn ids(&self) -> Vec<String> {
        self.commits.iter().map(|c| c.0.clone()).collect()
    }
    /// Where it goes, with a sign-in. It is never shown.
    pub(super) fn address(&self) -> &str {
        &self.way.address
    }
    /// Whether it is the branch that others go into.
    pub fn trunk(&self) -> bool {
        self.server.main(&self.name)
    }
    pub fn has(&self, branch: &str) -> bool {
        self.server.tips.contains_key(branch)
    }
    /// What a pull request into `base` would bring, oldest first, as subject and text. When this
    /// computer does not have `base`, only what no other branch there has.
    pub(super) fn brings(&self, base: &str, stop: &AtomicBool) -> Result<Vec<(String, String)>> {
        let tips = &self.server.tips;
        let known = tips.get(base).filter(|tip| {
            history::git(&self.root).is_ok_and(|mut git| {
                git.args(["cat-file", "-e", &format!("{tip}^{{commit}}")]);
                process::output(&mut git, 20, 1024).is_ok()
            })
        });
        // The branch of a fork can be old. The one of the original is here if it was fetched.
        let mut git = history::git(&self.root)?;
        let format = "--format=%(objectname) %(refname:lstrip=3)";
        git.args(["for-each-ref", format, "refs/remotes"]);
        let fetched = process::output(&mut git, 20, 16 * 1024 * 1024)?;
        let fetched = String::from_utf8_lossy(&fetched);
        let fetched = fetched.lines().filter_map(|line| line.split_once(' '));
        let mut without: Vec<_> = fetched
            .filter(|(_, name)| *name == base)
            .map(|(tip, _)| tip)
            .collect();
        match known {
            Some(tip) => without.push(tip),
            None => {
                let others = tips.iter().filter(|(name, _)| **name != self.name);
                without.extend(others.map(|(_, tip)| tip.as_str()));
            }
        }
        let args = ["--reverse", "--no-merges", "--format=%s%x00%b"];
        log(&self.root, &args, &self.head, without.into_iter(), stop)
    }
    /// The files that this commit has in these folders. Those end with a slash.
    pub(super) fn files(&self, folders: &[&str]) -> Vec<String> {
        let read = || {
            let mut git = history::git(&self.root)?;
            git.args(["ls-tree", "-z", "--name-only", &self.head, "--"]);
            process::output(git.args(folders), 20, 4 * 1024 * 1024)
        };
        let text = String::from_utf8_lossy(&read().unwrap_or_default()).into_owned();
        text.split_terminator('\0').map(str::to_owned).collect()
    }
    pub(super) fn file(&self, path: &str) -> Option<String> {
        let mut git = history::git(&self.root).ok()?;
        git.args(["show", "--no-textconv", &format!("{}:{path}", self.head)]);
        String::from_utf8(process::output(&mut git, 20, 64 * 1024).ok()?).ok()
    }
    /// The other remotes with their addresses, which can have a sign-in.
    pub(super) fn others(&self, env: Env, stop: &AtomicBool) -> Result<Vec<(String, String)>> {
        let git = OwnGit::new(&self.root, env, stop)?;
        let names = git.read(&["remote"], 10)?;
        let names = names.lines().filter(|name| *name != self.way.remote);
        Ok(names
            .filter_map(|name| {
                let address = git.read(&["remote", "get-url", "--", name], 10).ok()?;
                Some((name.to_owned(), address.lines().next()?.to_owned()))
            })
            .collect())
    }
    /// The branch on the server, for the person.
    pub fn place(&self) -> String {
        if self.way.listed {
            format!("{}/{}", self.remote, self.name)
        } else {
            format!("{} on {}", self.name, self.remote)
        }
    }
}

/// Where Git sends a push to a remote. These can have a sign-in and are never shown.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Way {
    /// A name, or the address itself where the settings have one instead.
    remote: String,
    listed: bool,
    address: String,
    /// The push address, or the remote's name when Git also asks there.
    ask: String,
}
impl Way {
    fn of(git: &mut OwnGit, remote: &str) -> Result<Self> {
        git.hide(remote);
        let line = |git: &OwnGit, args: &[&str]| {
            let text = git.read(args, 10)?;
            anyhow::Ok(text.trim_end_matches(['\r', '\n']).to_owned())
        };
        let asked = ["ls-remote", "--get-url", "--"];
        let remotes = git.read(&["remote"], 10)?;
        // Git does not list one that is a file in `.git/remotes` or `.git/branches`, as was usual
        // long ago. It knows no address by such a name.
        let listed = remotes.lines().any(|name| name == remote)
            || git.read(&["remote", "get-url", "--", remote], 10).is_ok();
        let (mut ask, address) = (remote.to_owned(), remote);
        let address = if listed {
            let from = line(git, &["remote", "get-url", "--", address])?;
            let to = line(
                git,
                &["remote", "get-url", "--push", "--all", "--", address],
            )?;
            git.hide(&to);
            ensure!(
                !to.contains('\n'),
                "{} has several push addresses. Push in a terminal.",
                shown(remote, listed)
            );
            // Git asks at the address for fetching, which can be another server.
            if from != to {
                ensure!(
                    line(git, &[&asked[..], &[&to]].concat())? == to,
                    "Git's insteadOf settings ask another server than the one that gets the \
                     push. Push in a terminal."
                );
                ask = to.clone();
            }
            to
        } else {
            let settings = git.read(&["config", "-z", "--list"], 10)?;
            let mut settings = settings.split('\0').filter_map(|s| s.split_once('\n'));
            ensure!(
                !settings.any(|(key, start)| key.starts_with("url.")
                    && key.ends_with(".pushinsteadof")
                    && remote.starts_with(start)),
                "Git's pushInsteadOf setting sends a push to {} elsewhere. Push in a \
                 terminal. Or add that address as a remote and put its name where the address is \
                 now, for example with git config branch.<name>.pushRemote <remote>.",
                shown(remote, listed)
            );
            line(git, &[&asked[..], &[address]].concat())?
        };
        git.hide(&address);
        Ok(Self {
            remote: remote.into(),
            listed,
            address,
            ask,
        })
    }
}

/// The name of a remote for a button.
pub(crate) fn named(remote: &str) -> String {
    shown(remote, true)
}

/// The name of a remote. An address can stand there too, and that can have a sign-in.
fn shown(remote: &str, listed: bool) -> String {
    if listed && !remote.contains("://") {
        remote.into()
    } else {
        known_as(remote)
    }
}

/// What the check found. Only a check makes one, and it counts for nothing but what was checked.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    plan: Box<Plan>,
    pub report: Report,
}
impl Found {
    /// Returns whether there is still something to look at.
    pub fn forget(&mut self, id: Id) -> bool {
        self.report.forget(id);
        !self.report.clear()
    }
    pub fn is_for(&self, plan: &Plan) -> bool {
        self.plan.same(plan)
    }
    #[cfg(test)]
    pub fn made_up(plan: &Plan) -> Self {
        Self {
            plan: Box::new(plan.clone()),
            report: leaks::made_up(),
        }
    }
}

/// What the person agreed to. A push that is anything else is refused.
pub(crate) struct Order {
    pub root: PathBuf,
    pub plan: Plan,
    /// The tick for the server's default branch.
    pub straight: bool,
    /// Push although the check found this.
    pub anyway: Option<Found>,
    pub fine: Fine,
}

#[derive(Debug)]
pub(crate) enum Done {
    Pushed {
        report: String,
        links: Vec<String>,
        /// Git reported an error, but the server has the commit.
        broken: bool,
    },
    /// Something is new since the person looked. Nothing was sent.
    Changed(Look),
    /// The check found these. Nothing was sent.
    Held(Found),
    /// The server said no.
    Refused(String),
    /// The server does not have it. After a broken connection it can still arrive.
    Missing(String),
    /// The branch has other commits there now, so nobody here can tell.
    Moved(String),
    /// The server does not answer.
    Unknown(String),
}

/// Whether the server has the commit that was pushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum There {
    Yes,
    No,
    Moved,
    Unknown,
}

/// What the server has now.
#[derive(Debug)]
struct Server {
    default: Option<String>,
    tips: HashMap<String, String>,
}
impl Server {
    /// A sign-in can open a window, so this may take a while.
    fn ask(git: &OwnGit, address: &str, seconds: u64) -> Result<Self> {
        let args = [
            "ls-remote",
            "--symref",
            "--",
            address,
            "HEAD",
            "refs/heads/*",
        ];
        let text = git.ask(&args, seconds)?;
        let mut server = Self {
            default: None,
            tips: HashMap::new(),
        };
        for (value, name) in text.lines().filter_map(|line| line.split_once('\t')) {
            // A branch may be called HEAD too, so only the full name counts.
            if name == "HEAD" {
                let default = value.strip_prefix("ref: refs/heads/").map(str::to_owned);
                server.default = server.default.or(default);
            } else if let Some(name) = name.strip_prefix("refs/heads/")
                && history::object_id(value)
            {
                server.tips.insert(name.into(), value.into());
            }
        }
        Ok(server)
    }

    fn main(&self, name: &str) -> bool {
        match &self.default {
            Some(default) => default == name,
            None => matches!(name, "main" | "master"),
        }
    }

    /// Whether a push needs the tick. A server names no default branch while that is not there
    /// yet, so any new one could be it.
    fn guards(&self, name: &str) -> bool {
        !self.tips.is_empty() && (self.default.is_none() || self.main(name))
    }
}

const ASK: u64 = 120;

/// Ask the server what a push of the branch in this folder would do.
pub(crate) fn look(root: &Path, want: &Want, stop: &AtomicBool) -> Result<Look> {
    ensure!(root.is_dir(), "This folder is no longer there.");
    look_with(root, want, own_git::shell(), stop)
}

fn look_with(root: &Path, want: &Want, env: Env, stop: &AtomicBool) -> Result<Look> {
    trees::root(root)
        .ok()
        .context("This folder is no longer a Git repository.")?;
    let branch = trees::branch(root)
        .ok()
        .context("No branch is checked out here. Switch to one first.")?;
    if let Some(what) = trees::unfinished(&trees::admin(root)?)? {
        bail!("A {what} is not finished here. Finish or cancel it in a terminal first.");
    }
    let head = trees::head(root)
        .ok()
        .context("There is no commit to push yet.")?;

    let want = want.on(&branch);
    let mut git = OwnGit::new(root, env, stop)?;
    let get = |args: &[&str]| {
        let args = [&["config"], args].concat();
        let text = git.read(&args, 10).ok()?;
        Some(text.trim_end_matches(['\r', '\n']).to_owned()).filter(|text| !text.is_empty())
    };
    let own = |key: &str| get(&["--get", &format!("branch.{branch}.{key}")]);
    let remotes = git.read(&["remote"], 10)?;
    let follows = own("remote");
    // The same order as Git's. A remote named "." is this repository itself.
    let push = own("pushRemote").or_else(|| get(&["--get", "remote.pushDefault"]));
    let named = [push, follows.clone()];
    let remote = match named.into_iter().flatten().find(|r| r != ".") {
        Some(remote) => remote,
        None => {
            // A setting for every repository, such as remote.origin.prune, brings a name that has
            // no address here.
            let here = |name: &&str| git.read(&["remote", "get-url", "--", name], 10).is_ok();
            let remotes: Vec<_> = remotes.lines().filter(here).map(str::to_owned).collect();
            match &remotes[..] {
                [] => bail!(
                    "This repository has no remote. Add one in a terminal, then look again.\n\
                     git remote add origin <address>"
                ),
                [one] => one.clone(),
                many if many.iter().any(|r| r == "origin") => "origin".into(),
                many => match want.remote.clone().filter(|r| many.contains(r)) {
                    Some(chosen) => chosen,
                    None => return Ok(Look::Remotes(branch, remotes)),
                },
            }
        }
    };
    let upstream = own("merge")
        .filter(|_| follows.as_ref() == Some(&remote))
        .and_then(|name| name.strip_prefix("refs/heads/").map(str::to_owned));
    let mirror = format!("remote.{remote}.mirror");
    ensure!(
        get(&["--type=bool", "--get", &mirror]).as_deref() != Some("true"),
        "{} is a mirror. A push there would change every branch, so do it in a terminal.",
        shown(&remote, true)
    );
    let way = Way::of(&mut git, &remote)?;
    let server = Server::ask(&git, &way.ask, ASK)?;
    let name = match (&want.name, upstream) {
        (Some(name), other) if *name == branch || other.as_ref() == Some(name) => name.clone(),
        (_, Some(other))
            if other != branch && server.tips.contains_key(&other) && !server.main(&other) =>
        {
            return Ok(Look::Names(other, branch));
        }
        _ => branch.clone(),
    };

    let tips = server.tips.values().map(String::as_str);
    let commits = missing(root, &head, tips.clone(), stop)?;
    let before = fetched(&git, &way, &server).unwrap_or_default();
    let old = match commits.is_empty() || before.is_empty() {
        true => 0,
        false => {
            let tips = tips.chain(before.iter().map(String::as_str));
            commits.len() - missing(root, &head, tips, stop)?.len()
        }
    };
    let state = match server.tips.get(&name) {
        None => State::New,
        Some(tip) if *tip == head => State::Same,
        // An unknown commit is an error here, and then the server is ahead too.
        Some(tip) if contains(root, &head, tip) => State::Ahead,
        Some(_) => State::Behind,
    };
    Ok(Look::Ready(Box::new(Plan {
        main: server.guards(&name),
        first: server.tips.is_empty(),
        left: changes(root).map_or(0, |(_, _, rows)| rows.len()),
        address: known_as(&way.address),
        remote: shown(&remote, way.listed),
        tip: server.tips.get(&name).cloned(),
        branch,
        name,
        head,
        state,
        commits,
        old,
        default: server.default.clone(),
        server: Arc::new(server),
        want,
        root: root.to_owned(),
        way,
    })))
}

/// Whether `head` has everything that the commit `tip` has.
fn contains(root: &Path, head: &str, tip: &str) -> bool {
    let read = || {
        let mut git = history::git(root)?;
        git.args(["rev-list", "--max-count=1", tip, &format!("^{head}"), "--"]);
        process::output(&mut git, 60, 1024)
    };
    read().is_ok_and(|rest| rest.is_empty())
}

/// Where branches of the server were at the last fetch that are somewhere else now.
fn fetched(git: &OwnGit, way: &Way, server: &Server) -> Result<Vec<String>> {
    // A push can go to a fork while a fetch asks the original. The same place often has one
    // address for HTTPS and one for SSH.
    let from = git.read(&["remote", "get-url", "--", &way.remote], 10)?;
    let place = |address: &str| known_as(address.trim_end()).replace(':', "/");
    // Over SSH a path can begin in the folder of the user.
    let user = |address: &str| {
        let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
        let user = own_git::sign_in(rest).filter(|_| !address.starts_with("http"));
        user.map(|(name, _)| name.to_owned())
    };
    let users = user(&from).zip(user(&way.address));
    if place(&from) != place(&way.address) || users.is_some_and(|(a, b)| a != b) {
        return Ok(vec![]);
    }
    let place = format!("refs/remotes/{}/", way.remote);
    let format = "--format=%(objectname) %(refname)";
    let refs = git.read(&["for-each-ref", format, &place], 10)?;
    let refs = refs.lines().filter_map(|line| line.split_once(' '));
    // Another fetch would leave the rest as it is.
    let rules = format!("remote.{}.fetch", way.remote);
    let rules = git.read(&["config", "--get-all", &rules], 10)?;
    let renews = |head: &str, name: &str| {
        let fits = |rule: &str, name: &str| match rule.split_once('*') {
            Some((start, end)) => name.starts_with(start) && name.ends_with(end),
            None => rule == name,
        };
        let mut rules = rules.lines().filter_map(|rule| rule.split_once(':'));
        rules.any(|(from, to)| fits(from.trim_start_matches('+'), head) && fits(to, name))
    };
    let moved = refs.filter(|(id, full)| {
        let name = full.strip_prefix(&place).unwrap_or_default();
        server.tips.get(name).is_some_and(|tip| tip != id)
            && renews(&format!("refs/heads/{name}"), full)
    });
    Ok(moved.map(|(id, _)| id.to_owned()).collect())
}

/// The commits that are on none of the server's branches. A tip that this computer does not
/// have is left out, so there may be too many but never too few.
fn missing<'a>(
    root: &Path,
    head: &str,
    tips: impl Iterator<Item = &'a str>,
    stop: &AtomicBool,
) -> Result<Vec<(String, String)>> {
    let mut commits = log(root, &["--format=%H%x00%s"], head, tips, stop)?;
    for (id, subject) in &mut commits {
        ensure!(history::object_id(id), "Invalid Git log");
        // A character that turns the text around could make it read as another one.
        *subject = visible(subject, &[]);
    }
    Ok(commits)
}

/// Two fields of every commit that `head` has and these tips do not.
fn log<'a>(
    root: &Path,
    options: &[&str],
    head: &str,
    tips: impl Iterator<Item = &'a str>,
    stop: &AtomicBool,
) -> Result<Vec<(String, String)>> {
    let mut list = tempfile::tempfile()?;
    for tip in tips {
        writeln!(list, "^{tip}")?;
    }
    list.rewind()?;
    let mut git = history::git(root)?;
    git.args([
        "log",
        "-z",
        "--encoding=UTF-8",
        "--no-color",
        "--no-notes",
        "--no-show-signature",
        "--no-patch",
        // By date, but never a commit after an earlier one that it builds on. The check needs that.
        "--date-order",
        "--ignore-missing",
        "--stdin",
    ]);
    git.args(options).arg(head);
    let bytes = process::read_output(&mut git, 60, 64 * 1024 * 1024, list.into(), stop)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut fields = text.split_terminator('\0');
    let mut commits = vec![];
    while let (Some(one), Some(two)) = (fields.next(), fields.next()) {
        commits.push((one.to_owned(), two.to_owned()));
    }
    Ok(commits)
}

/// Push what the person saw, or say what is different now.
pub(crate) fn push(order: &Order, stop: &AtomicBool) -> Result<Done> {
    ensure!(offered(), "This build cannot push yet.");
    push_with(order, own_git::shell(), CHECK, stop)
}

fn push_with(order: &Order, env: Env, check: Option<Check>, stop: &AtomicBool) -> Result<Done> {
    let (root, plan) = (&order.root, &order.plan);
    ensure!(root.is_dir(), "This folder is no longer there.");
    ensure!(*root == plan.root, "This was looked up for another folder.");
    let branch = trees::branch(root).unwrap_or_default();
    ensure!(
        branch == plan.branch,
        "This folder is not on {} any more. Look again.",
        plan.branch
    );
    let now = look_with(root, &plan.want, env.clone(), stop)?;
    match &now {
        Look::Ready(now) if now.same(plan) => {}
        _ => return Ok(Done::Changed(now)),
    }
    ensure!(
        matches!(plan.state, State::New | State::Ahead),
        "There is nothing to push."
    );
    ensure!(
        !plan.main || order.straight,
        "{} is or may be the main branch on the server. Tick the box for it first.",
        plan.name
    );
    let agreed = order.anyway.as_ref().is_some_and(|f| f.is_for(plan));
    if let Some(check) = check.filter(|_| !agreed) {
        let report = check(root, &plan.ids(), &order.fine, stop)?;
        if !report.clear() {
            let plan = Box::new(plan.clone());
            return Ok(Done::Held(Found { plan, report }));
        }
    }
    ensure!(!stop.load(Ordering::Acquire), "Stopped.");

    let mut git = OwnGit::new(root, env.clone(), stop)?;
    // The check can take long, and Git reads the address of a remote only now.
    if Way::of(&mut git, &plan.way.remote)? != plan.way {
        return Ok(Done::Changed(look_with(root, &plan.want, env, stop)?));
    }
    // The commit by its ID, so nothing newer slips in. Nothing else goes along.
    let what = format!("{}:refs/heads/{}", plan.head, plan.name);
    let result = git.run(&[
        "push",
        "--porcelain",
        "--no-follow-tags",
        "--recurse-submodules=check",
        "--",
        &plan.way.remote,
        &what,
    ]);
    let (report, broken) = match result {
        Ok(report) => (report, false),
        // These words are for programs, so Git does not translate them.
        Err(e) if refused(&e.to_string()) => return Ok(Done::Refused(e.to_string())),
        Err(e) => match arrived(root, plan, env.clone()) {
            There::Yes => (e.to_string(), true),
            There::No => return Ok(Done::Missing(e.to_string())),
            There::Moved => return Ok(Done::Moved(e.to_string())),
            There::Unknown => return Ok(Done::Unknown(e.to_string())),
        },
    };
    // It is there, so Stop comes too late, and nothing here is a reason to fail.
    let never = AtomicBool::new(false);
    if let Ok(git) = OwnGit::new(root, env, &never).as_ref()
        && plan.way.listed
    {
        let own = format!("branch.{}.merge", plan.branch);
        if git.read(&["config", "--get", &own], 10).is_err() {
            // Without this the next push would be a first one again.
            let to = format!("--set-upstream-to={}/{}", plan.way.remote, plan.name);
            let _ = git.run(&["branch", "--quiet", &to, &plan.branch]);
        }
    }
    Ok(Done::Pushed {
        links: own_git::server_links(&report),
        report,
        broken,
    })
}

fn refused(report: &str) -> bool {
    let mut lines = report.lines().filter(|line| line.starts_with("!\t"));
    lines.any(|line| line.contains("\t[rejected]") || line.contains("\t[remote rejected]"))
}

/// Whether the branch on the server still ends with this commit.
pub(super) fn stands(plan: &Plan, stop: &AtomicBool) -> Result<bool> {
    let mut git = OwnGit::new(&plan.root, own_git::shell(), stop)?;
    if Way::of(&mut git, &plan.way.remote)? != plan.way {
        return Ok(false);
    }
    let server = Server::ask(&git, &plan.way.ask, 60)?;
    Ok(server.tips.get(&plan.name) == Some(&plan.head))
}

/// Whether the server has the commit now.
pub(crate) fn landed(root: &Path, plan: &Plan) -> There {
    arrived(root, plan, own_git::shell())
}

fn arrived(root: &Path, plan: &Plan, env: Env) -> There {
    let stop = AtomicBool::new(false);
    let ask = || {
        let mut git = OwnGit::new(root, env, &stop)?;
        // A remote with a new address would answer for another server.
        ensure!(Way::of(&mut git, &plan.way.remote)? == plan.way);
        Server::ask(&git, &plan.way.ask, 20)
    };
    let Ok(server) = ask() else {
        return There::Unknown;
    };
    match server.tips.get(&plan.name) {
        tip if tip == plan.tip.as_ref() => There::No,
        // Someone may have built on it already.
        Some(tip) if *tip == plan.head || contains(root, tip, &plan.head) => There::Yes,
        _ => There::Moved,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::normalise, workspace::fixture_git};
    use std::fs;

    #[test]
    fn a_release_offers_no_push_before_commits_are_checked_for_keys() {
        assert!(!allowed(false, false));
        assert!(allowed(true, false) && allowed(false, true) && allowed(true, true));
        assert_eq!(offered(), CHECKED || cfg!(debug_assertions));
    }

    /// A folder with a repository and a bare one beside it as its server.
    struct Shop {
        _temp: tempfile::TempDir,
        root: PathBuf,
        dir: PathBuf,
    }
    impl Shop {
        fn new() -> Result<Self> {
            let temp = tempfile::tempdir()?;
            let dir = normalise(temp.path())?;
            let shop = Self {
                _temp: temp,
                root: dir.join("shop"),
                dir,
            };
            shop.server("server")?;
            fs::create_dir(&shop.root)?;
            shop.git(&["init", "-q", "-b", "main"])?;
            for (key, value) in [
                ("user.name", "Mira Chen"),
                ("user.email", "mira@example.invalid"),
                ("commit.gpgSign", "false"),
                ("core.hooksPath", ".git/hooks"),
            ] {
                shop.git(&["config", key, value])?;
            }
            shop.commit("base")?;
            shop.git(&["remote", "add", "origin", "../server"])?;
            Ok(shop)
        }
        fn server(&self, name: &str) -> Result<PathBuf> {
            let path = self.dir.join(name);
            fixture_git(&self.dir, &["init", "-q", "--bare", "-b", "main", name])?;
            Ok(path)
        }
        fn git(&self, args: &[&str]) -> Result<String> {
            fixture_git(&self.root, args)
        }
        fn commit(&self, subject: &str) -> Result<String> {
            self.git(&["commit", "-q", "--allow-empty", "-m", subject])?;
            self.git(&["rev-parse", "HEAD"])
        }
        fn on_server(&self, name: &str) -> Option<String> {
            let name = format!("refs/heads/{name}");
            fixture_git(&self.dir.join("server"), &["rev-parse", "--verify", &name]).ok()
        }
        fn look(&self, want: &Want) -> Result<Look> {
            look(&self.root, want, &AtomicBool::new(false))
        }
        #[track_caller]
        fn plan(&self) -> Plan {
            match self.look(&Want::default()) {
                Ok(Look::Ready(plan)) => *plan,
                other => panic!("{other:?}"),
            }
        }
        fn choose(&self, remote: Option<&str>, name: Option<&str>) -> Want {
            Want {
                branch: self.git(&["branch", "--show-current"]).unwrap(),
                remote: remote.map(Into::into),
                name: name.map(Into::into),
            }
        }
        fn why(&self) -> String {
            self.look(&Want::default()).unwrap_err().to_string()
        }
        fn order(&self, plan: Plan) -> Order {
            Order {
                root: self.root.clone(),
                plan,
                straight: true,
                anyway: None,
                fine: Fine::default(),
            }
        }
        fn push(&self, plan: Plan) -> Result<Done> {
            push(&self.order(plan), &AtomicBool::new(false))
        }
        #[track_caller]
        fn pushed(&self) -> (String, Vec<String>) {
            match self.push(self.plan()) {
                Ok(Done::Pushed {
                    report,
                    links,
                    broken: false,
                }) => (report, links),
                other => panic!("{other:?}"),
            }
        }
    }
    fn subjects(plan: &Plan) -> Vec<&str> {
        plan.commits.iter().map(|c| c.1.as_str()).collect()
    }

    #[test]
    fn the_first_and_the_next_push_send_what_was_shown_and_nothing_else() -> Result<()> {
        let shop = Shop::new()?;
        let plan = shop.plan();
        assert!(plan.first && !plan.main && plan.state == State::New);
        shop.pushed();

        shop.git(&["switch", "-qc", "fix/#1-cart"])?;
        // A personal setting would send this tag too.
        shop.git(&["config", "push.followTags", "true"])?;
        shop.git(&["tag", "-am", "one", "v1"])?;
        shop.commit("first")?;
        let head = shop.commit("second")?;
        fs::write(shop.root.join("left"), "1\n")?;
        let plan = shop.plan();
        assert_eq!(
            (plan.state, subjects(&plan)),
            (State::New, vec!["second", "first"])
        );
        assert_eq!((plan.left, plan.main, plan.first), (1, false, false));
        assert_eq!((&*plan.remote, &*plan.address), ("origin", "../server"));
        shop.pushed();
        assert_eq!(shop.on_server("fix/#1-cart"), Some(head));
        assert_eq!(fixture_git(&shop.dir.join("server"), &["tag"])?, "");
        let follows = shop.git(&["rev-parse", "--abbrev-ref", "@{upstream}"])?;
        assert_eq!(follows, "origin/fix/#1-cart");

        assert_eq!(shop.plan().state, State::Same);
        assert!(shop.push(shop.plan()).is_err());
        shop.commit("third")?;
        let plan = shop.plan();
        assert_eq!((plan.state, subjects(&plan)), (State::Ahead, vec!["third"]));
        shop.pushed();
        assert_eq!(shop.plan().state, State::Same);
        Ok(())
    }

    #[test]
    fn a_push_goes_where_git_would_send_it() -> Result<()> {
        let shop = Shop::new()?;
        let remote = || match shop.look(&Want::default()) {
            Ok(Look::Ready(plan)) => plan.remote + " " + &plan.address,
            other => format!("{other:?}"),
        };
        shop.server("fork")?;
        shop.git(&["remote", "add", "fork", "../fork"])?;
        assert_eq!(remote(), "origin ../server");
        shop.git(&["config", "branch.main.remote", "fork"])?;
        assert_eq!(remote(), "fork ../fork");
        // This very repository. Git would say that everything is there already.
        shop.git(&["config", "branch.main.remote", "."])?;
        assert_eq!(remote(), "origin ../server");
        shop.git(&["config", "remote.pushDefault", "fork"])?;
        assert_eq!(remote(), "fork ../fork");
        shop.git(&["config", "branch.main.pushRemote", "origin"])?;
        assert_eq!(remote(), "origin ../server");
        shop.git(&["config", "branch.main.pushRemote", "../fork"])?;
        assert_eq!(remote(), "../fork ../fork");
        shop.pushed();
        shop.git(&["config", "--unset", "branch.main.pushRemote"])?;
        shop.git(&["config", "--unset", "remote.pushDefault"])?;

        shop.git(&["remote", "rename", "origin", "work"])?;
        assert_eq!(remote(), r#"Ok(Remotes("main", ["fork", "work"]))"#);
        let want = shop.choose(Some("work"), None);
        assert!(matches!(shop.look(&want)?, Look::Ready(plan) if plan.remote == "work"));

        shop.git(&["remote", "remove", "fork"])?;
        assert_eq!(remote(), "work ../server");
        // It fetches from one server and pushes to the other, where something is already.
        shop.git(&["remote", "set-url", "--push", "work", "../fork"])?;
        let plan = shop.plan();
        assert_eq!((&*plan.address, plan.state), ("../fork", State::Same));
        shop.git(&["config", "--unset", "remote.work.pushurl"])?;
        shop.git(&["config", "url.../fork.pushInsteadOf", "../server"])?;
        let plan = shop.plan();
        assert_eq!((&*plan.address, plan.state), ("../fork", State::Same));
        shop.git(&["config", "--unset", "url.../fork.pushInsteadOf"])?;

        shop.git(&["config", "remote.work.mirror", "yes"])?;
        assert!(shop.why().contains("work is a mirror."));
        shop.git(&["config", "--unset", "remote.work.mirror"])?;
        for address in ["../server", "../fork"] {
            shop.git(&["remote", "set-url", "--add", "--push", "work", address])?;
        }
        assert!(shop.why().contains("several push addresses"));
        // Git still pushes to all addresses in such a file, and does not list the remote.
        let old = shop.root.join(".git/remotes");
        fs::create_dir(&old)?;
        fs::write(old.join("old"), "URL: ../server\nURL: ../fork\n")?;
        shop.git(&["config", "branch.main.remote", "old"])?;
        assert!(shop.why().contains("old has several push addresses"));
        fs::write(old.join("old"), "URL: ../fork\n")?;
        let plan = shop.plan();
        assert_eq!((&*plan.place(), &*plan.address), ("old/main", "../fork"));
        fs::remove_file(old.join("old"))?;
        shop.git(&["config", "--unset", "branch.main.remote"])?;
        shop.git(&["remote", "remove", "work"])?;
        assert!(shop.why().contains("This repository has no remote."));
        // The settings for all repositories can name a remote that this one does not have.
        let global = shop.dir.join("global");
        fs::write(&global, "[remote \"origin\"]\n\tprune = true\n")?;
        let mut env = own_git::shell();
        env.push(("GIT_CONFIG_GLOBAL", global.into()));
        let look = || look_with(&shop.root, &Want::default(), env.clone(), &false.into());
        let why = look().unwrap_err().to_string();
        assert!(why.contains("This repository has no remote."), "{why}");
        shop.git(&["remote", "add", "work", "../fork"])?;
        let found = look()?;
        let Look::Ready(plan) = &found else {
            panic!("{found:?}")
        };
        assert_eq!(plan.place(), "work/main");
        assert_eq!(plan.others(env.clone(), &false.into())?, []);
        // Nor is it offered when there are several.
        shop.git(&["remote", "add", "home", "../server"])?;
        let found = look()?;
        assert!(
            matches!(&found, Look::Remotes(_, names) if *names == ["home", "work"]),
            "{found:?}"
        );
        Ok(())
    }

    #[test]
    fn an_address_instead_of_a_remote_shows_no_token_and_where_it_really_goes() -> Result<()> {
        let shop = Shop::new()?;
        shop.server("fork")?;
        shop.git(&["switch", "-qc", "fix"])?;
        let token = ["made0up0", "name0as0token"].concat();
        let address = format!("https://mira:{token}@git.example.com/shop.git");
        shop.git(&["config", "branch.fix.pushRemote", &address])?;
        let why = shop.why();
        assert!(
            why.contains("not allowed") && !why.contains(&token),
            "{why}"
        );
        // Git's settings can put any server behind it.
        let instead = "url.../server.insteadOf";
        shop.git(&["config", instead, &address])?;
        let plan = shop.plan();
        assert_eq!(plan.place(), "fix on git.example.com/shop");
        assert_eq!(plan.address, "../server");
        assert!(matches!(shop.push(plan)?, Done::Pushed { .. }));
        assert!(shop.on_server("fix").is_some());
        shop.git(&["config", "--unset", instead])?;

        // The settings can also bring the token, and a server can repeat it.
        let instead = format!("url.ssh://{token}@git.example.com/.insteadOf");
        shop.git(&["config", &instead, "work:"])?;
        shop.git(&["config", "branch.fix.pushRemote", "work:shop"])?;
        shop.git(&["config", "initd.server", &format!("no {token}")])?;
        let why = shop.why();
        assert!(why.contains("no •••") && !why.contains(&token), "{why}");
        shop.git(&["config", "--unset", &instead])?;
        shop.git(&["config", "--unset", "initd.server"])?;

        // Only a push goes elsewhere. Git cannot be asked where, so initd refuses.
        shop.git(&["config", "branch.fix.pushRemote", "../server"])?;
        shop.git(&["config", "url.../fork.pushInsteadOf", "../ser"])?;
        assert!(shop.why().contains("pushInsteadOf"), "{}", shop.why());
        // Asked by the push address, Git would answer for another server.
        shop.git(&["config", "--unset", "branch.fix.pushRemote"])?;
        shop.git(&["config", "--unset", "url.../fork.pushInsteadOf"])?;
        shop.git(&["config", "url.../fork.pushInsteadOf", "../server"])?;
        assert_eq!(shop.plan().address, "../fork");
        shop.git(&["config", "url.../server.insteadOf", "../fork"])?;
        assert!(shop.why().contains("insteadOf"), "{}", shop.why());
        Ok(())
    }

    #[test]
    fn a_push_is_refused_when_the_person_did_not_agree_to_all_of_it() -> Result<()> {
        let shop = Shop::new()?;
        shop.pushed();
        shop.server("fork")?;
        shop.commit("two")?;
        let before = shop.on_server("main");
        let mut order = shop.order(shop.plan());
        order.straight = false;
        let error = push(&order, &false.into()).unwrap_err().to_string();
        assert!(error.contains("Tick the box"), "{error}");
        assert_eq!(shop.on_server("main"), before);

        // The remote gets another address while the commits are checked.
        let check: Check = |root, _, _, _| {
            fixture_git(root, &["remote", "set-url", "origin", "../fork"])?;
            Ok(Report::default())
        };
        order.straight = true;
        // From a copy of the folder, the same address can lead to another server.
        let copy = Order {
            root: shop.dir.join("fork"),
            ..shop.order(order.plan.clone())
        };
        let error = push(&copy, &false.into()).unwrap_err().to_string();
        assert!(error.contains("another folder"), "{error}");
        let done = push_with(&order, own_git::shell(), Some(check), &false.into())?;
        assert!(
            matches!(&done, Done::Changed(Look::Ready(plan)) if plan.address == "../fork"),
            "{done:?}"
        );
        assert_eq!(shop.on_server("main"), before);
        assert_eq!(fixture_git(&shop.dir.join("fork"), &["branch"])?, "");
        Ok(())
    }

    /// The check can take minutes, and both sides go on meanwhile.
    #[test]
    fn what_comes_during_the_check_is_neither_sent_nor_overwritten() -> Result<()> {
        let shop = Shop::new()?;
        shop.pushed();
        let shown = shop.commit("shown")?;
        let order = shop.order(shop.plan());
        let mine: Check = |root, _, _, _| {
            fixture_git(root, &["commit", "-q", "--allow-empty", "-m", "later"])?;
            Ok(Report::default())
        };
        let done = push_with(&order, own_git::shell(), Some(mine), &false.into())?;
        assert!(matches!(done, Done::Pushed { .. }), "{done:?}");
        assert_eq!(shop.on_server("main"), Some(shown));

        let order = shop.order(shop.plan());
        let theirs: Check = |root, _, _, _| {
            let args = ["commit-tree", "-p", "HEAD~1", "-m", "theirs", "HEAD^{tree}"];
            let id = fixture_git(root, &args)?;
            fixture_git(root, &["push", "-q", "../server", &format!("{id}:main")])?;
            fixture_git(root, &["branch", "theirs", &id])?;
            Ok(Report::default())
        };
        let done = push_with(&order, own_git::shell(), Some(theirs), &false.into())?;
        assert!(matches!(done, Done::Refused(_)), "{done:?}");
        assert_eq!(
            shop.on_server("main"),
            Some(shop.git(&["rev-parse", "theirs"])?)
        );
        Ok(())
    }

    #[test]
    fn a_choice_is_only_for_the_branch_it_was_made_for() -> Result<()> {
        let shop = Shop::new()?;
        shop.git(&["push", "-q", "origin", "main", "main:mira/fix"])?;
        shop.git(&["fetch", "-q"])?;
        shop.git(&["switch", "-qc", "fix", "--track", "origin/mira/fix"])?;
        shop.commit("fix")?;
        let want = shop.choose(None, Some("mira/fix"));
        assert!(matches!(shop.look(&want)?, Look::Ready(plan) if plan.name == "mira/fix"));
        shop.git(&["switch", "-qc", "next"])?;
        assert!(matches!(shop.look(&want)?, Look::Ready(plan) if plan.name == "next"));
        // A choice that Git's settings do not offer any more is none.
        shop.git(&["switch", "-q", "fix"])?;
        shop.git(&["config", "branch.fix.merge", "refs/heads/other"])?;
        assert!(matches!(shop.look(&want)?, Look::Ready(plan) if plan.name == "fix"));

        shop.server("fork")?;
        shop.git(&["remote", "rename", "origin", "work"])?;
        shop.git(&["remote", "add", "fork", "../fork"])?;
        shop.git(&["switch", "-q", "next"])?;
        let want = shop.choose(Some("work"), None);
        assert!(matches!(shop.look(&want)?, Look::Ready(plan) if plan.remote == "work"));
        shop.git(&["switch", "-qc", "more"])?;
        assert!(matches!(shop.look(&want)?, Look::Remotes(branch, _) if branch == "more"));
        shop.git(&["switch", "-q", "next"])?;
        shop.git(&["config", "branch.next.pushRemote", "fork"])?;
        assert!(matches!(shop.look(&want)?, Look::Ready(plan) if plan.remote == "fork"));
        Ok(())
    }

    #[test]
    fn a_branch_that_others_moved_on_is_not_called_missing() -> Result<()> {
        let shop = Shop::new()?;
        shop.pushed();
        shop.git(&["switch", "-qc", "fix"])?;
        let head = shop.commit("fix")?;
        let plan = shop.plan();
        let there = || landed(&shop.root, &plan);
        assert_eq!(there(), There::No);
        shop.git(&["push", "-q", "origin", "fix"])?;
        assert_eq!(there(), There::Yes);
        fixture_git(&shop.dir, &["clone", "-q", "-b", "fix", "server", "other"])?;
        let other = shop.dir.join("other");
        fixture_git(&other, &["commit", "-q", "--allow-empty", "-m", "theirs"])?;
        fixture_git(&other, &["push", "-q", "origin", "fix"])?;
        assert_eq!(there(), There::Moved, "their commit is not here");
        shop.git(&["fetch", "-q"])?;
        assert_eq!(there(), There::Yes, "it builds on ours");
        assert_eq!(shop.git(&["rev-parse", "HEAD"])?, head);
        shop.git(&["push", "-q", "-f", "origin", "main:fix"])?;
        assert_eq!(there(), There::Moved);
        // Another server under the same name says nothing about the first one.
        shop.server("fork")?;
        shop.git(&["push", "-q", "../fork", &format!("{head}:refs/heads/fix")])?;
        shop.git(&["remote", "set-url", "origin", "../fork"])?;
        assert_eq!(there(), There::Unknown);
        Ok(())
    }

    #[test]
    fn any_branch_can_be_the_main_one_while_the_server_does_not_name_it() -> Result<()> {
        let shop = Shop::new()?;
        shop.pushed();
        shop.git(&["switch", "-qc", "trunk"])?;
        shop.commit("trunk")?;
        assert!(!shop.plan().main);
        let server = shop.dir.join("server");
        fixture_git(&server, &["symbolic-ref", "HEAD", "refs/heads/trunk"])?;
        assert!(shop.plan().main);
        Ok(())
    }

    #[test]
    fn hidden_characters_in_a_subject_are_spelled_out() -> Result<()> {
        let shop = Shop::new()?;
        shop.commit("Größe \u{202e}txet")?;
        assert_eq!(subjects(&shop.plan())[0], "Größe \\u{202e}txet");
        Ok(())
    }

    #[test]
    fn a_branch_that_follows_another_never_lands_there_unasked() -> Result<()> {
        let shop = Shop::new()?;
        shop.git(&[
            "push",
            "-q",
            "origin",
            "main",
            "main:mira/fix",
            "main:refs/heads/HEAD",
        ])?;
        shop.git(&["fetch", "-q"])?;
        shop.git(&["switch", "-qc", "totals", "--track", "origin/main"])?;
        shop.commit("totals")?;
        assert_eq!(shop.plan().name, "totals");
        shop.pushed();
        assert_ne!(shop.on_server("main"), shop.on_server("totals"));
        let follows = shop.git(&["rev-parse", "--abbrev-ref", "@{upstream}"])?;
        assert_eq!(follows, "origin/main", "it goes on following what it did");

        shop.git(&["switch", "-qc", "fix", "--track", "origin/mira/fix"])?;
        let head = shop.commit("fix")?;
        let Look::Names(there, here) = shop.look(&Want::default())? else {
            panic!("two names are possible");
        };
        assert_eq!((&*there, &*here), ("mira/fix", "fix"));
        for (name, state) in [(there, State::Ahead), (here, State::New)] {
            let want = shop.choose(None, Some(&name));
            let Look::Ready(plan) = shop.look(&want)? else {
                panic!("the name is chosen");
            };
            assert_eq!((&plan.name, plan.state), (&name, state));
            assert!(matches!(shop.push(*plan)?, Done::Pushed { .. }));
            assert_eq!(shop.on_server(&name), Some(head.clone()));
        }
        // Once that branch is gone, only the own name is left.
        shop.git(&["push", "-q", "origin", ":mira/fix"])?;
        assert_eq!(shop.plan().name, "fix");

        shop.git(&["switch", "-q", "main"])?;
        assert!(shop.plan().main);
        Ok(())
    }

    #[test]
    fn the_list_comes_from_the_server_and_not_from_the_last_fetch() -> Result<()> {
        let shop = Shop::new()?;
        shop.git(&["push", "-q", "origin", "main"])?;
        shop.git(&["switch", "-qc", "old"])?;
        shop.commit("old")?;
        shop.git(&["push", "-q", "origin", "old"])?;
        shop.git(&["switch", "-qc", "fix"])?;
        shop.commit("fix")?;
        assert_eq!(subjects(&shop.plan()), ["fix"]);
        // Deleted there by someone else. It would come back with this push.
        fixture_git(&shop.dir.join("server"), &["branch", "-qD", "old"])?;
        assert_eq!(subjects(&shop.plan()), ["fix", "old"]);
        // Someone else added to a branch, and what it had is only known from the last fetch.
        assert_eq!(shop.plan().old, 0);
        fixture_git(&shop.dir, &["clone", "-q", "server", "mate"])?;
        let mate = shop.dir.join("mate");
        fixture_git(&mate, &["commit", "-q", "--allow-empty", "-m", "more"])?;
        fixture_git(&mate, &["push", "-q", "origin", "main"])?;
        let plan = shop.plan();
        assert_eq!((subjects(&plan), plan.old), (vec!["fix", "old", "base"], 1));
        shop.git(&["fetch", "-q"])?;
        let plan = shop.plan();
        assert_eq!((subjects(&plan), plan.old), (vec!["fix", "old"], 0));
        // Never fetched, but it has the first commit.
        shop.git(&["update-ref", "-d", "refs/remotes/origin/main"])?;
        assert_eq!(subjects(&shop.plan()), ["fix", "old"]);
        shop.pushed();

        let clone = |args: &[&str]| fixture_git(&shop.dir, args);
        clone(&["clone", "-q", "-b", "fix", "server", "other"])?;
        let other = shop.dir.join("other");
        fixture_git(&other, &["commit", "-q", "--allow-empty", "-m", "theirs"])?;
        fixture_git(&other, &["push", "-q", "origin", "fix"])?;
        shop.commit("mine")?;
        let behind = shop.plan();
        assert_eq!(behind.state, State::Behind, "their commit is not here");
        shop.git(&["fetch", "-q"])?;
        assert_eq!(
            shop.plan().state,
            State::Behind,
            "now it is, but not in the branch"
        );
        assert!(matches!(shop.push(behind)?, Done::Changed(_)));
        assert!(shop.push(shop.plan()).is_err());
        shop.git(&["reset", "-q", "--hard", "origin/fix"])?;
        shop.git(&["commit", "-q", "--amend", "--allow-empty", "-m", "changed"])?;
        assert_eq!(
            shop.plan().state,
            State::Behind,
            "changed after it was pushed"
        );

        // A partial clone downloads what it is asked about, unless it is told not to.
        fixture_git(
            &shop.dir.join("server"),
            &["config", "uploadpack.allowFilter", "true"],
        )?;
        let address = format!("file://{}", shop.dir.join("server").display());
        clone(&[
            "clone",
            "-q",
            "--filter=tree:0",
            "-b",
            "main",
            &address,
            "part",
        ])?;
        fixture_git(&other, &["commit", "-q", "--allow-empty", "-m", "more"])?;
        fixture_git(&other, &["push", "-q", "origin", "fix:more"])?;
        let part = shop.dir.join("part");
        fixture_git(&part, &["commit", "-q", "--allow-empty", "-m", "part"])?;
        let Look::Ready(plan) = look(&part, &Want::default(), &AtomicBool::new(false))? else {
            panic!("there is one remote");
        };
        assert_eq!((plan.state, subjects(&plan)), (State::Ahead, vec!["part"]));
        let more = fixture_git(&other, &["rev-parse", "HEAD"])?;
        let known = ["cat-file", "--batch-all-objects", "--batch-check"];
        assert!(
            !fixture_git(&part, &known)?.contains(&more),
            "it was downloaded"
        );
        Ok(())
    }

    #[test]
    fn what_is_new_since_the_look_is_shown_before_anything_is_sent() -> Result<()> {
        let shop = Shop::new()?;
        shop.git(&["push", "-q", "origin", "main"])?;
        shop.git(&["switch", "-qc", "fix"])?;
        shop.commit("one")?;
        let old = shop.plan();
        shop.commit("two")?;
        let Done::Changed(Look::Ready(plan)) = shop.push(old)? else {
            panic!("a commit was added");
        };
        assert_eq!(subjects(&plan), ["two", "one"]);
        // The same commits here, but the server lost one that they build on.
        let head = shop.commit("three")?;
        shop.git(&["push", "-q", "origin", "HEAD~1:refs/heads/base"])?;
        let old = shop.plan();
        assert_eq!(subjects(&old), ["three"]);
        shop.git(&["push", "-q", "origin", ":base"])?;
        let Done::Changed(Look::Ready(plan)) = shop.push(old)? else {
            panic!("the server changed");
        };
        assert_eq!(subjects(&plan), ["three", "two", "one"]);
        assert_eq!(shop.on_server("fix"), None);

        // Every commit goes through the check, also one that a later one took back.
        let commits = plan.commits.iter().map(|c| c.0.clone()).collect::<Vec<_>>();
        static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
        let check: Check = |_, commits, _, _| {
            *SEEN.lock().unwrap() = commits.to_vec();
            Ok(leaks::made_up())
        };
        let mut order = shop.order(*plan);
        let go = |order: &Order| push_with(order, own_git::shell(), Some(check), &false.into());
        let Done::Held(found) = go(&order)? else {
            panic!("the check found a key");
        };
        assert_eq!(found.report.leaks.len(), 1);
        assert_eq!(*SEEN.lock().unwrap(), commits);
        assert_eq!(shop.on_server("fix"), None);
        let failed: Check = |_, _, _, _| bail!("The check failed.");
        assert!(push_with(&order, own_git::shell(), Some(failed), &false.into()).is_err());
        assert_eq!(shop.on_server("fix"), None);
        // "Push anyway" is for those commits. One more is checked like any other.
        let four = shop.commit("four")?;
        let later = Order {
            anyway: Some(found.clone()),
            ..shop.order(shop.plan())
        };
        let Done::Held(again) = go(&later)? else {
            panic!("a commit went out unchecked");
        };
        assert_eq!(SEEN.lock().unwrap().first(), Some(&four));
        assert!(again.is_for(&later.plan) && !found.is_for(&later.plan));
        assert_eq!(shop.on_server("fix"), None);
        shop.git(&["reset", "-q", "--hard", &head])?;
        order.anyway = Some(found);
        assert!(matches!(go(&order)?, Done::Pushed { .. }));
        assert_eq!(shop.on_server("fix"), Some(head));

        shop.commit("five")?;
        let plan = shop.plan();
        shop.git(&["switch", "-qc", "else"])?;
        let error = shop.push(plan).unwrap_err().to_string();
        assert!(error.contains("not on fix any more"), "{error}");
        Ok(())
    }

    #[test]
    fn only_a_fetch_from_the_same_place_says_what_the_server_had() -> Result<()> {
        let shop = Shop::new()?;
        shop.pushed();
        shop.git(&["fetch", "-q"])?;
        // A fork that is behind gets the push, and the original has more by now.
        fixture_git(&shop.dir, &["clone", "-q", "--bare", "server", "fork"])?;
        shop.commit("theirs")?;
        shop.git(&["push", "-q", "origin", "main"])?;
        shop.git(&["config", "remote.origin.pushurl", "../fork"])?;
        shop.git(&["switch", "-qc", "fix"])?;
        shop.commit("fix")?;
        let plan = shop.plan();
        assert_eq!((subjects(&plan), plan.old), (vec!["fix", "theirs"], 0));
        // Two addresses of one server, which someone else added to.
        let server = shop.dir.join("server");
        fixture_git(&shop.dir, &["clone", "-q", "server", "mate"])?;
        let mate = shop.dir.join("mate");
        fixture_git(&mate, &["commit", "-q", "--allow-empty", "-m", "more"])?;
        fixture_git(&mate, &["push", "-q", "origin", "main"])?;
        for (key, value) in [
            ("initd.server", server.to_str().unwrap()),
            (
                "remote.origin.url",
                "https://mira@git.example.com/mira/shop.git",
            ),
            ("remote.origin.pushurl", "git@git.example.com:mira/shop"),
        ] {
            shop.git(&["config", key, value])?;
        }
        let plan = shop.plan();
        let all = vec!["fix", "theirs", "base"];
        assert_eq!((subjects(&plan), plan.old), (all.clone(), 2));
        // One server, but a path from the folder of another user there.
        for (key, user) in [("url", "tom"), ("pushurl", "mira")] {
            let address = format!("{user}@git.example.com:shop.git");
            shop.git(&["config", &format!("remote.origin.{key}"), &address])?;
        }
        let plan = shop.plan();
        assert_eq!((subjects(&plan), plan.old), (all, 0));
        Ok(())
    }

    #[test]
    fn a_fetch_is_advised_only_where_it_gets_the_branch() -> Result<()> {
        let shop = Shop::new()?;
        shop.pushed();
        shop.git(&["push", "-q", "origin", "main:dev"])?;
        shop.commit("one")?;
        shop.git(&["push", "-q", "origin", "main"])?;
        fixture_git(&shop.dir, &["clone", "-q", "server", "mate"])?;
        let mate = shop.dir.join("mate");
        fixture_git(&mate, &["commit", "-q", "--allow-empty", "-m", "more"])?;
        fixture_git(&mate, &["push", "-q", "origin", "main"])?;
        shop.commit("fix")?;
        shop.git(&["switch", "-qc", "fix"])?;
        // As a clone of one branch has it. The other one came from a fetch by hand.
        for (from, to, old) in [
            ("heads/main", "origin/main", 1),
            ("heads/dev", "origin/dev", 0),
            ("pull/*/head", "origin/*", 0),
            ("heads/*", "up/*", 0),
            ("heads/*", "origin/*", 1),
        ] {
            let rule = format!("+refs/{from}:refs/remotes/{to}");
            shop.git(&["config", "remote.origin.fetch", &rule])?;
            let plan = shop.plan();
            assert_eq!(
                (subjects(&plan), plan.old),
                (vec!["fix", "one"], old),
                "{rule}"
            );
        }
        shop.git(&["fetch", "-q", "origin"])?;
        let plan = shop.plan();
        assert_eq!((subjects(&plan), plan.old), (vec!["fix"], 0));
        Ok(())
    }

    /// Another computer can have another time, and a rebase makes many commits in one second.
    #[test]
    fn a_new_key_is_found_whatever_the_time_of_a_commit_says() -> Result<()> {
        let shop = Shop::new()?;
        shop.pushed();
        shop.git(&["switch", "-qc", "fix"])?;
        let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
        let key = ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb01"].concat();
        let commit = |hour: u32, file: &str, text: &str| -> Result<()> {
            fs::write(shop.root.join(file), text)?;
            shop.git(&["add", "-A"])?;
            let mut git = process::command(&process::locate("git").unwrap());
            git.current_dir(&shop.root)
                .env("GIT_COMMITTER_DATE", format!("2026-06-01T{hour}:00:00Z"))
                .args(["commit", "-q", "-m", file]);
            process::output(&mut git, 60, 1024).map(|_| ())
        };
        commit(20, "one", &format!("{lines}{key}\n"))?;
        shop.git(&["branch", "side"])?;
        for (hour, from, to) in [(10, "one", "two"), (11, "two", "one")] {
            shop.git(&["mv", from, to])?;
            commit(hour, to, &format!("{lines}{hour}\n{key}\n"))?;
        }
        shop.git(&["switch", "-q", "side"])?;
        commit(21, "other", "other")?;
        shop.git(&["switch", "-q", "fix"])?;
        shop.git(&["merge", "-q", "--no-edit", "side"])?;
        let Done::Held(found) = shop.push(shop.plan())? else {
            panic!("a key went out");
        };
        let leaks = found.report.leaks.iter();
        let first = shop.git(&["rev-parse", "side~1"])?;
        assert_eq!(leaks.map(|l| &l.commit).collect::<Vec<_>>(), [&first]);
        Ok(())
    }

    #[test]
    fn what_stands_in_the_way_of_a_push_is_said_at_once() -> Result<()> {
        let shop = Shop::new()?;
        fs::write(shop.root.join(".git/MERGE_HEAD"), "")?;
        assert!(shop.why().contains("A merge is not finished here."));
        fs::remove_file(shop.root.join(".git/MERGE_HEAD"))?;
        shop.git(&["checkout", "-q", "--detach"])?;
        assert!(shop.why().contains("No branch is checked out here."));
        shop.git(&["switch", "-q", "--orphan", "empty"])?;
        assert!(shop.why().contains("There is no commit to push yet."));
        shop.git(&["switch", "-q", "main"])?;
        shop.git(&["remote", "set-url", "origin", "../nowhere"])?;
        assert!(shop.why().contains("nowhere"), "{}", shop.why());
        // Nothing gets out of a test.
        shop.git(&[
            "remote",
            "set-url",
            "origin",
            "https://a:b@example.invalid/x",
        ])?;
        let why = shop.why();
        assert!(why.contains("not allowed") && !why.contains("a:b"), "{why}");
        fs::remove_dir_all(&shop.root)?;
        assert!(shop.why().contains("no longer there"));
        Ok(())
    }

    #[test]
    fn commits_of_a_submodule_that_are_only_here_hold_the_push() -> Result<()> {
        let shop = Shop::new()?;
        shop.server("part")?;
        let part = shop.root.join("part");
        fs::create_dir(&part)?;
        let git = |args: &[&str]| fixture_git(&part, args);
        git(&["init", "-q", "-b", "main"])?;
        git(&["commit", "-q", "--allow-empty", "-m", "part"])?;
        git(&["remote", "add", "origin", "../../part"])?;
        git(&["push", "-q", "origin", "main"])?;
        git(&["commit", "-q", "--allow-empty", "-m", "only here"])?;
        shop.git(&["-c", "advice.addEmbeddedRepo=false", "add", "part"])?;
        fs::write(
            shop.root.join(".gitmodules"),
            "[submodule \"part\"]\npath = part\nurl = ../part\n",
        )?;
        shop.git(&["add", ".gitmodules"])?;
        shop.git(&["commit", "-qm", "with a part"])?;
        shop.git(&["config", "push.recurseSubmodules", "no"])?;
        let done = shop.push(shop.plan())?;
        assert!(
            matches!(&done, Done::Missing(why) if why.contains("part")),
            "{done:?}"
        );
        assert_eq!(shop.on_server("main"), None);
        git(&["push", "-q", "origin", "main"])?;
        shop.pushed();
        Ok(())
    }

    #[cfg(unix)]
    fn script(file: &Path, text: &str) -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, text)?;
        Ok(fs::set_permissions(
            file,
            fs::Permissions::from_mode(0o755),
        )?)
    }

    #[cfg(unix)]
    #[test]
    fn hooks_can_refuse_and_the_server_can_print_a_link() -> Result<()> {
        let shop = Shop::new()?;
        let mine = shop.root.join(".git/hooks/pre-push");
        script(&mine, "#!/bin/sh\necho 'tests failed'; exit 1\n")?;
        let done = shop.push(shop.plan())?;
        assert!(
            matches!(&done, Done::Missing(why) if why.contains("tests failed")),
            "{done:?}"
        );
        fs::remove_file(mine)?;

        let hooks = shop.dir.join("server/hooks");
        script(
            &hooks.join("pre-receive"),
            "#!/bin/sh\necho 'not on a Friday'; exit 1\n",
        )?;
        let done = shop.push(shop.plan())?;
        let said = |why: &str| why.contains("remote: not on a Friday");
        assert!(matches!(&done, Done::Refused(why) if said(why)), "{done:?}");
        assert_eq!(shop.on_server("main"), None);
        fs::remove_file(hooks.join("pre-receive"))?;

        let link = "https://git.example.com/mira/shop/-/merge_requests/new?a=1&b=2";
        script(
            &hooks.join("post-receive"),
            &format!("#!/bin/sh\necho; echo '  {link}'\n"),
        )?;
        assert_eq!(shop.pushed().1, [link]);
        Ok(())
    }

    /// Git can have started `gh`, which loses the sign-in if it is killed while it renews that.
    #[cfg(unix)]
    #[test]
    fn a_question_to_the_server_ends_by_itself_when_nobody_waits_any_more() -> Result<()> {
        use std::{
            thread,
            time::{Duration, Instant},
        };
        let shop = Shop::new()?;
        shop.git(&[
            "remote",
            "set-url",
            "origin",
            "git@github.com:mira/shop.git",
        ])?;
        let at = |name: &str| shop.dir.join(name);
        let ssh = at("ssh");
        let here = shop.dir.display();
        script(
            &ssh,
            &format!(
                "#!/bin/sh\necho > '{here}/began'\n\
                 for i in $(seq 400); do [ -e '{here}/go' ] && break; sleep 0.05; done\n\
                 echo > '{here}/ended'\n"
            ),
        )?;
        let mut env = own_git::shell();
        env.retain(|(name, _)| *name != "GIT_SSH_COMMAND");
        env.push(("GIT_SSH", ssh.into()));
        let wait = |name: &str| {
            let end = Instant::now() + Duration::from_secs(20);
            while !at(name).exists() {
                assert!(Instant::now() < end, "it never {name}");
                thread::sleep(Duration::from_millis(10));
            }
        };
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            let job = scope.spawn(|| look_with(&shop.root, &Want::default(), env, &stop));
            wait("began");
            stop.store(true, std::sync::atomic::Ordering::Release);
            assert_eq!(job.join().unwrap().unwrap_err().to_string(), "Stopped.");
        });
        assert!(!at("ended").exists());
        fs::write(at("go"), "")?;
        wait("ended");
        Ok(())
    }

    /// SSH to a server that goes on by itself when this side ends.
    #[cfg(unix)]
    #[test]
    fn a_stopped_or_broken_push_is_never_called_undone_without_asking() -> Result<()> {
        use std::time::{Duration, Instant};
        let shop = Shop::new()?;
        let ssh = shop.dir.join("ssh");
        script(
            &ssh,
            "#!/usr/bin/perl\nuse POSIX; my $server = fork;\n\
             if (!$server) { setsid(); exec '/bin/sh', '-c', $ARGV[-1]; }\n\
             waitpid $server, 0; exit $? >> 8;\n",
        )?;
        let env = || -> Env {
            let mut env = own_git::shell();
            env.retain(|(name, _)| *name != "GIT_SSH_COMMAND");
            env.extend([
                ("GIT_SSH", ssh.clone().into()),
                ("GIT_SSH_VARIANT", "ssh".into()),
            ]);
            env
        };
        let token = ["made0up0", "name0as0token"].concat();
        let server = shop.dir.join("server");
        let address = format!("ssh://{token}@git.example.com{}", server.display());
        shop.git(&["remote", "set-url", "origin", &address])?;
        let hidden = shop.root.join(".git/hooks/pre-push");
        script(&hidden, &format!("#!/bin/sh\necho \"to $2 as {token}\"\n"))?;
        let look = || match look_with(&shop.root, &Want::default(), env(), &false.into())? {
            Look::Ready(plan) => anyhow::Ok(*plan),
            other => panic!("{other:?}"),
        };

        // The server has everything and still works when the person stops it.
        script(
            &server.join("hooks/pre-receive"),
            "#!/bin/sh\necho > started\n\
             for i in $(seq 400); do [ -e go ] && exit 0; sleep 0.05; done\n",
        )?;
        let plan = look()?;
        assert!(!plan.address.contains(&token), "{}", plan.address);
        let order = shop.order(plan.clone());
        let (start, stop) = (Instant::now(), AtomicBool::new(false));
        let done = std::thread::scope(|scope| {
            let job = scope.spawn(|| push_with(&order, env(), None, &stop));
            while !server.join("started").exists() && start.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
            }
            stop.store(true, Ordering::Release);
            job.join().unwrap()
        })?;
        assert!(
            matches!(&done, Done::Missing(why) if why == "Stopped."),
            "{done:?}"
        );
        fs::write(server.join("go"), "")?;
        while arrived(&shop.root, &plan, env()) == There::No
            && start.elapsed() < Duration::from_secs(20)
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(shop.on_server("main"), Some(plan.head));
        fs::remove_file(server.join("hooks/pre-receive"))?;

        // It has the commit already when the person stops it. The branch follows what it did.
        shop.git(&["switch", "-qc", "totals"])?;
        shop.git(&["config", "branch.totals.remote", "origin"])?;
        shop.git(&["config", "branch.totals.merge", "refs/heads/main"])?;
        shop.git(&["update-ref", "refs/remotes/origin/totals", "HEAD"])?;
        let head = shop.commit("totals")?;
        let slow = server.join("hooks/post-receive");
        script(&slow, "#!/bin/sh\necho > done; sleep 2\n")?;
        let (order, start) = (shop.order(look()?), Instant::now());
        let stop = AtomicBool::new(false);
        let done = std::thread::scope(|scope| {
            let job = scope.spawn(|| push_with(&order, env(), None, &stop));
            while !server.join("done").exists() && start.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
            }
            stop.store(true, Ordering::Release);
            job.join().unwrap()
        })?;
        assert!(
            matches!(&done, Done::Pushed { broken: true, .. }),
            "{done:?}"
        );
        assert_eq!(shop.on_server("totals"), Some(head));
        let follows = shop.git(&["config", "branch.totals.merge"])?;
        assert_eq!(follows, "refs/heads/main");
        shop.git(&["switch", "-q", "main"])?;

        // The connection breaks after the server took it.
        script(
            &server.join("hooks/post-receive"),
            "#!/bin/sh\nkill -9 $PPID\n",
        )?;
        let head = shop.commit("two")?;
        let done = push_with(&shop.order(look()?), env(), None, &false.into())?;
        let Done::Pushed { report, broken, .. } = done else {
            panic!("{done:?}");
        };
        assert!(
            broken && report.contains("to ssh://git.example.com/"),
            "{report}"
        );
        assert!(!report.contains(&token), "{report}");
        assert_eq!(shop.on_server("main"), Some(head));

        // Nobody answers afterwards.
        fs::remove_file(server.join("hooks/post-receive"))?;
        shop.commit("three")?;
        let order = shop.order(look()?);
        script(
            &hidden,
            &format!("#!/bin/sh\nrm '{}'; exit 1\n", ssh.display()),
        )?;
        let done = push_with(&order, env(), None, &false.into())?;
        assert!(matches!(done, Done::Unknown(_)), "{done:?}");
        Ok(())
    }
}
