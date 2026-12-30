//! What agents can ask of initd itself: how the app works, and a place for the files of a chat
//! that has no folder yet. A tool never moves anything. It leaves an offer, and the window acts on
//! it once the reply is done.
use crate::{model::Provider, workspace::loose};
use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub(crate) const TOOLS: [&str; 2] = ["initd_help", "keep_files"];

const GUIDE: &str = include_str!("app_tools/guide.md");
const MANUAL: [&str; 5] = [
    include_str!("../docs/manual/getting-started.md"),
    include_str!("../docs/manual/chat.md"),
    include_str!("../docs/manual/workspace.md"),
    include_str!("../docs/manual/workflows.md"),
    include_str!("../docs/manual/data.md"),
];
/// Enough for the few lines that matter, and little enough to read on every question.
const ANSWER: usize = 7000;
const LINE: usize = 1700;

pub(crate) const INSTRUCTIONS: &str = "Tools of the initd app that you run in. Call initd_help before you explain the app or say that it cannot do something. Use keep_files when a chat without a folder should get one.";

/// The short version, which goes with every message.
pub(crate) const NOTE: &str = "You run inside initd, a desktop app with chats, files, an editor, Git, a browser and terminals. Its views follow your file changes on their own. The initd_app tool initd_help says what you can do here and where the person finds each feature. Discover it via tool search if needed. Call it before you explain initd, or say that something is not possible in it.";
pub(crate) const LOOSE: &str = " This chat has no project folder yet. You work in a temporary folder that initd keeps. If the user wants to keep the files or names a place for them, call keep_files of initd_app with the full path. Do not move them there yourself. All files, the Files list and this chat then go there together once your reply is done, so it has to be a folder for this project alone. If the user only wants a copy of a file somewhere, copy it as usual. If you do not have that tool, tell the user to choose “Keep these files…” above the file list.";

pub(crate) fn tools() -> Value {
    let tool = |name: &str, description: &str, properties: Value, required: Value, only: bool| {
        json!({
            "name":name,"description":description,
            "annotations":{"readOnlyHint":only,"destructiveHint":false,"openWorldHint":false},
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}
        })
    };
    json!({"tools":[
        tool(TOOLS[0],"How initd works: what you can do in it yourself, and where the person finds chats, folders, Git, worktrees, the browser, terminals, automations and settings. With search it returns the matching parts of the manual.",
            json!({"search":{"type":"string","maxLength":160,"description":"A few words, such as: worktree, push, automation. Leave it out for the overview."}}),json!([]),true),
        tool(TOOLS[1],"Give the files of a chat without a folder a home of their own. Call it when the user wants to keep the files or names a place. initd moves them once your reply is done, after the user agrees where that is needed, and switches this chat, the Files list and open files to that folder. It moves everything, so do not call it when the user only wants a copy of one file. Nothing is replaced.",
            json!({"folder":{"type":"string","minLength":1,"maxLength":1024,"description":"Full path of the project folder. ~ is the home folder. A new folder is created if the one around it exists."}}),json!(["folder"]),false)
    ]})
}

/// A place that an agent found for the files of a chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    /// The ID of the chat.
    pub chat: String,
    pub who: Provider,
    pub from: PathBuf,
    pub to: PathBuf,
    /// Without a question, because the chat is in a mode that never asks.
    pub at_once: bool,
}

/// What the window has not seen yet, the latest last.
#[derive(Clone, Default)]
pub(crate) struct Offers(Arc<Mutex<Vec<Offer>>>);

impl Offers {
    pub fn take(&self) -> Vec<Offer> {
        std::mem::take(&mut self.0.lock().unwrap())
    }

    pub fn ask_first(&self, chat: &str) {
        for offer in self.0.lock().unwrap().iter_mut() {
            offer.at_once &= offer.chat != chat;
        }
    }
}

/// What one provider process may ask for.
#[derive(Clone)]
pub(crate) struct Grant {
    pub offers: Offers,
    pub chat: String,
    pub who: Provider,
    pub folders: Vec<PathBuf>,
    pub at_once: bool,
}

impl Grant {
    pub fn answer(&self, params: &Value) -> Result<String, String> {
        let args = &params["arguments"];
        let text = |name: &str| args[name].as_str().map(str::trim).filter(|s| !s.is_empty());
        match params["name"].as_str() {
            Some("initd_help") => Ok(help(text("search"))),
            Some("keep_files") => text("folder")
                .context("Name the folder")
                .and_then(|folder| self.keep(folder))
                .map_err(|e| format!("{e:#}")),
            _ => Err("Unknown initd tool".into()),
        }
    }

    fn keep(&self, folder: &str) -> Result<String> {
        let from = self.folders.iter().find(|dir| loose::is(dir));
        let from = from.context(
            "This chat has a project folder already, so nothing has to move. For another folder the user starts a new session.",
        )?;
        let to = place(folder, from)?;
        self.offers.0.lock().unwrap().push(Offer {
            chat: self.chat.clone(),
            who: self.who,
            from: from.clone(),
            to: to.clone(),
            at_once: self.at_once,
        });
        let how = if self.at_once {
            "initd moves the files there as soon as your reply is done. If the user stops it, something still runs or waits in this chat, or another chat is busy in the same folder, it shows a button for that above the message box instead. It does the same if the user writes or answers something before your reply is done, so call keep_files again after that if the place still fits".to_owned()
        } else {
            format!(
                "Once your reply is done, initd shows the button “{}” above the message box, which moves the files there. Ask the user to press it",
                button(&to)
            )
        };
        Ok(format!(
            "{} is free to use. {how}. Until then keep working in the current folder, and do not move the files yourself. Then the chat, the Files list and open files switch to the new folder, and the next message starts there. The files have not moved yet, so do not say that they have.",
            to.display()
        ))
    }
}

/// Checks a place before anyone is asked about it. The move itself checks everything again.
fn place(folder: &str, from: &Path) -> Result<PathBuf> {
    let to = match folder.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            let home = std::env::home_dir().context("Give the full path")?;
            home.join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(folder),
    };
    ensure!(to.is_absolute(), "Give the full path of the folder");
    // Looking at a network path already signs in to that computer, with nobody asked.
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let drive = matches!(to.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
        ensure!(
            drive,
            "Give a folder on a drive. The user can choose a network folder with Keep these files…"
        );
    }
    let to = if to.try_exists()? {
        ensure!(to.is_dir(), "{} is a file, not a folder", to.display());
        crate::model::normalise(&to)?
    } else {
        let name = to.file_name().context("Name the folder")?;
        let parent = to.parent().context("Name the folder")?;
        ensure!(
            parent.is_dir(),
            "{} does not exist. Choose a place in a folder that does, or ask the user",
            parent.display()
        );
        crate::model::normalise(parent)?.join(name)
    };
    // The person decides by what the path looks like.
    let name = to.to_str().context("The path is not plain text")?;
    ensure!(
        !name.chars().any(|c| c == '\t' || crate::text::hidden(c)),
        "The path has characters that do not show"
    );
    let home = std::env::home_dir().and_then(|home| crate::model::normalise(&home).ok());
    ensure!(
        to.parent().is_some() && home.as_deref() != Some(&to),
        "Give the project a folder of its own, for example {}",
        to.join("my-project").display()
    );
    ensure!(
        !to.starts_with(from) && !from.starts_with(&to),
        "Choose a folder outside of the temporary one"
    );
    if to.exists() {
        // The disk knows whether Readme.md and README.md are the same.
        let mut taken = vec![];
        for entry in from.read_dir()? {
            let name = entry?.file_name();
            if taken.len() < 5 && to.join(&name).symlink_metadata().is_ok() {
                taken.push(name.to_string_lossy().into_owned());
            }
        }
        taken.sort();
        if !taken.is_empty() {
            bail!(
                "{} has these names already: {}. Nothing is replaced. Choose another folder or ask the user",
                to.display(),
                taken.join(", ")
            );
        }
    }
    Ok(to)
}

/// What the button says that takes the place.
pub(crate) fn button(to: &Path) -> String {
    let name = to.file_name().unwrap_or(to.as_os_str()).to_string_lossy();
    format!("Keep in {}", crate::model::short(&name, 28))
}

/// A place as the person knows it, with `~` for the home folder.
pub(crate) fn shown(path: &Path) -> String {
    let home = std::env::home_dir().and_then(|home| crate::model::normalise(&home).ok());
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) if cfg!(unix) && !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => path.display().to_string(),
    }
}

/// The overview, or the lines of the manual that have the most of the words.
fn help(search: Option<&str>) -> String {
    let Some(search) = search else {
        return GUIDE.into();
    };
    let words: BTreeSet<String> = search
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .map(|w| match w {
            "pr" | "prs" | "mr" | "mrs" => "request",
            _ => w,
        })
        .filter(|w| {
            let little = [
                "the", "and", "how", "can", "initd", "where", "what", "does", "for",
            ];
            w.chars().count() > 2 && !little.contains(w)
        })
        // One form for `worktree` and `worktrees`, and also for `blocker` and `blocked`.
        .map(|w| {
            let w = w.strip_suffix('s').unwrap_or(w);
            let known = |w: &str| MANUAL.iter().any(|page| page.to_lowercase().contains(w));
            match w.char_indices().nth(5) {
                Some((end, _)) if !known(w) => w[..end].to_owned(),
                _ => w.to_owned(),
            }
        })
        .collect();
    if words.is_empty() {
        return GUIDE.into();
    }
    // The heading of a line counts too, and most where the section is about nothing else. A name
    // in bold counts more, because that line explains the control.
    let mut lines = vec![];
    let mut heading = "";
    for line in MANUAL.iter().flat_map(|page| page.lines()) {
        let line = line.trim();
        if line.starts_with('#') {
            heading = line.trim_start_matches('#').trim();
            continue;
        }
        let layout = line.starts_with(['<', '!'])
            || line.starts_with("| ---")
            || line == "---"
            || line.contains(") · [");
        if !line.is_empty() && !layout {
            let (text, above) = (line.to_lowercase(), heading.to_lowercase());
            let asked = |part: &str| words.iter().any(|w| part.contains(w));
            let title = if above.split(' ').all(asked) { 3 } else { 1 };
            let has = |w: &String| {
                2 * usize::from(text.contains(w))
                    + 2 * usize::from(text.contains(&format!("**{w}")))
                    + title * usize::from(above.contains(w))
            };
            let hits: Vec<_> = words.iter().map(has).collect();
            lines.push((heading, line, hits));
        }
    }
    // A word that is everywhere says little.
    let worth = |n: usize| 10_000 / (10 + lines.iter().filter(|(.., hits)| hits[n] > 0).count());
    let worth: Vec<_> = (0..words.len()).map(worth).collect();
    let mut found = vec![];
    for (place, (heading, line, hits)) in lines.into_iter().enumerate() {
        let score: usize = hits
            .iter()
            .zip(&worth)
            .map(|(hit, worth)| hit * worth)
            .sum();
        if score > 0 {
            found.push((score, place, heading, line));
        }
    }
    if found.is_empty() {
        return format!("The manual has nothing about that. This is the overview.\n\n{GUIDE}");
    }
    found.sort_by_key(|&(score, place, ..)| (std::cmp::Reverse(score), place));
    let mut room = ANSWER;
    let mut chosen = vec![];
    for (_, place, heading, line) in found {
        let line = crate::coordination::cut(line, LINE);
        if line.len() + heading.len() + 8 > room {
            break;
        }
        room -= line.len() + heading.len() + 8;
        chosen.push((place, heading, line));
    }
    // In the order of the manual again, where one line explains the next.
    chosen.sort_unstable();
    let mut out = String::from("From the manual of initd, written for the person who uses it.\n");
    let mut last = "";
    for (_, heading, line) in chosen {
        if heading != last {
            out += &format!("\n## {heading}\n");
            last = heading;
        }
        out += line;
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn grant(chat: &str, from: &Path) -> Grant {
        Grant {
            offers: Offers::default(),
            chat: chat.into(),
            who: Provider::Claude,
            folders: vec![from.into()],
            at_once: false,
        }
    }

    fn keep(grant: &Grant, folder: &str) -> Result<String, String> {
        grant.answer(&json!({"name":"keep_files","arguments":{"folder":folder}}))
    }

    #[test]
    fn a_place_is_checked_before_anyone_is_asked_and_nothing_moves() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = crate::model::normalise(dir.path())?;
        fs::create_dir(root.join("data"))?;
        let from = loose::create(&root.join("data"))?;
        fs::write(from.join("notes.md"), "Notes")?;
        let grant = grant("a", &from);
        let shop = root.join("shop");
        let said = keep(&grant, shop.to_str().unwrap()).unwrap();
        assert!(
            said.contains("have not moved yet") && said.contains("“Keep in shop”"),
            "{said}"
        );
        assert!(!shop.exists() && from.join("notes.md").exists());
        let offer = Offer {
            chat: "a".into(),
            who: Provider::Claude,
            from: from.clone(),
            to: shop.clone(),
            at_once: false,
        };
        assert_eq!(grant.offers.take(), [offer]);

        // A correction in one chat leaves the move of another alone.
        let calls = ["a", "b"].map(|chat| Grant {
            chat: chat.into(),
            at_once: true,
            ..grant.clone()
        });
        for call in &calls {
            keep(call, shop.to_str().unwrap()).unwrap();
        }
        grant.offers.ask_first("a");
        let left = grant.offers.take();
        assert_eq!(
            left.iter().map(|o| o.at_once).collect::<Vec<_>>(),
            [false, true]
        );
        assert_eq!(grant.offers.take(), []);

        // A folder that is there will do, also through another way to write it.
        fs::create_dir(&shop)?;
        fs::write(shop.join("README.md"), "Shop")?;
        keep(&grant, root.join("data/../shop").to_str().unwrap()).unwrap();
        assert_eq!(grant.offers.take()[0].to, shop);

        fs::write(shop.join("notes.md"), "Mine")?;
        fs::write(from.join("Readme.md"), "")?;
        // Only the disk knows whether that is the README.md which is there.
        let same = shop.join("Readme.md").exists();
        let names = if same {
            "Readme.md, notes.md"
        } else {
            "notes.md"
        };
        let names = format!("these names already: {names}.");
        fs::write(root.join("file"), "")?;
        let home = std::env::home_dir().context("No home folder")?;
        let deep = root.join("new/deep");
        let odd = root.join("shop\u{202e}gnp");
        let inside = from.join("sub");
        for (folder, why) in [
            ("shop", "full path"),
            ("../shop", "full path"),
            ("~other/shop", "full path"),
            (" ", "Name the folder"),
            ("~", "folder of its own"),
            (home.to_str().unwrap(), "folder of its own"),
            (if cfg!(windows) { "C:\\" } else { "/" }, "folder"),
            (shop.to_str().unwrap(), &*names),
            (root.join("file").to_str().unwrap(), "is a file"),
            (deep.to_str().unwrap(), "does not exist"),
            (odd.to_str().unwrap(), "do not show"),
            (inside.to_str().unwrap(), "outside of the temporary"),
            (from.to_str().unwrap(), "outside of the temporary"),
            (root.to_str().unwrap(), "outside of the temporary"),
        ] {
            let error = keep(&grant, folder).unwrap_err();
            assert!(error.contains(why), "{folder}: {error}");
        }
        #[cfg(windows)]
        for share in [
            r"\\192.0.2.1\s\shop",
            r"\\?\UNC\192.0.2.1\s\shop",
            r"\\.\pipe\shop",
        ] {
            assert!(keep(&grant, share).unwrap_err().contains("on a drive"));
        }
        assert_eq!(grant.offers.take(), []);
        assert_eq!(fs::read_to_string(shop.join("notes.md"))?, "Mine");
        assert!(grant.answer(&json!({"name":"keep_files"})).is_err());
        Ok(())
    }

    #[test]
    fn a_chat_with_a_folder_has_nothing_to_move() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = crate::model::normalise(dir.path())?;
        let grant = grant("a", &root);
        let error = keep(&grant, root.join("shop").to_str().unwrap()).unwrap_err();
        assert!(error.contains("has a project folder already"), "{error}");
        assert_eq!(grant.offers.take(), []);
        Ok(())
    }

    #[test]
    fn help_is_the_overview_or_the_part_of_the_manual_that_fits() {
        let grant = grant("a", Path::new("/shop"));
        let ask = |search: Value| {
            let call = json!({"name":"initd_help","arguments":{"search":search}});
            grant.answer(&call).unwrap()
        };
        assert_eq!(ask(Value::Null), GUIDE);
        assert_eq!(ask(json!("  ")), GUIDE);
        assert_eq!(grant.answer(&json!({"name":"initd_help"})).unwrap(), GUIDE);
        for (search, part) in [
            ("worktrees", "Switch to worktree…"),
            ("how can I push to GitLab?", "Push 3 commits"),
            ("automation weekdays", "Schedule draft"),
            ("keep the temporary folder", "Keep these files…"),
            ("default model", "Set as default"),
            ("terminal", "**Terminal** opens"),
            ("browser", "**Browser** uses"),
            ("open side panel", "split rectangle on the right rail"),
            ("PR", "## Pull and merge requests"),
            (
                "Is there an ad blocker?",
                "Local addresses are never blocked",
            ),
        ] {
            let found = ask(json!(search));
            assert!(found.contains(part), "{search}: {found}");
            assert!(found.len() < ANSWER + 200, "{search}: {}", found.len());
        }
        assert_eq!(ask(json!("How does initd do?")), GUIDE);
        assert!(ask(json!("xylophone")).ends_with(GUIDE));
        let mut lines = MANUAL.iter().flat_map(|page| page.lines());
        assert!(
            lines.all(|line| line.len() <= LINE),
            "a line would be cut off"
        );
        assert!(grant.answer(&json!({"name":"other"})).is_err());
    }

    /// What the guide has in bold is on a control. An agent would send the person to it.
    #[test]
    fn every_name_in_the_guide_is_in_the_app() -> Result<()> {
        fn read(dir: &Path, all: &mut String) -> Result<()> {
            for entry in fs::read_dir(dir)? {
                let path = entry?.path();
                if path.is_dir() && path.file_name() != Some("tests".as_ref()) {
                    read(&path, all)?;
                } else if path.extension() == Some("rs".as_ref()) && !path.ends_with("tests.rs") {
                    *all += &fs::read_to_string(path)?;
                }
            }
            Ok(())
        }
        let mut app = String::new();
        read(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui"),
            &mut app,
        )?;
        let names: Vec<_> = GUIDE.split("**").skip(1).step_by(2).collect();
        assert!(names.len() > 20, "{names:?}");
        for name in names {
            assert!(app.contains(&format!("\"{name}\"")), "{name}");
        }
        assert!(GUIDE.len() < ANSWER, "{}", GUIDE.len());
        Ok(())
    }
}
