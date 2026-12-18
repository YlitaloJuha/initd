use super::*;
use crate::{duet, process};
use sha2::{Digest, Sha256};
use std::fmt::Write;

const MAX: usize = 128 * 1024;
#[derive(Clone, Debug)]
pub struct Packet {
    pub revision: String,
    pub text: String,
}
fn hash(data: &str) -> String {
    format!("{:x}", Sha256::digest(data.as_bytes()))
}

pub(super) fn safe(text: &str) -> Result<()> {
    let lower = text.to_ascii_lowercase();
    let compact: String = lower
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
        .collect();
    ensure!(
        ![
            "api_key:",
            "api_key=",
            "password:",
            "password=",
            "access_token:",
            "access_token=",
            "client_secret:",
            "client_secret="
        ]
        .iter()
        .any(|key| compact.contains(key))
            && !text.contains('\0')
            && ![
                "private key-----",
                "sk-ant-",
                "sk-proj-",
                "ghp_",
                "github_pat_",
                "authorization: bearer ",
                "password=",
                "api_key=",
                "access_token=",
                "aws_secret_access_key",
                "client_secret=",
                "xoxb-"
            ]
            .iter()
            .any(|k| lower.contains(k)),
        "Binary data or possible credentials. Narrow or redact the shared material."
    );
    Ok(())
}
pub(super) fn resolve(roots: &[PathBuf], name: &str) -> Result<(usize, PathBuf)> {
    let (i, rel) = if roots.len() > 1 {
        let (prefix, rel) = name
            .split_once('/')
            .context("Prefix each path with its folder number, e.g. 1/src/lib.rs")?;
        (
            prefix
                .parse::<usize>()?
                .checked_sub(1)
                .context("Folder numbers start at 1")?,
            rel,
        )
    } else {
        (0, name)
    };
    let rel = Path::new(rel);
    ensure!(
        i < roots.len()
            && !rel.as_os_str().is_empty()
            && duet::allowed(rel)
            && !name.contains('\\')
            && !name.chars().any(char::is_control),
        "Invalid path {name}"
    );
    let mut current = roots[i].clone();
    for component in rel.iter() {
        let part = component.to_string_lossy();
        let lower = part.to_ascii_lowercase();
        ensure!(
            !duet::excluded(&part)
                && !part.ends_with(['.', ' '])
                && ![
                    ".pem",
                    ".key",
                    ".pfx",
                    ".netrc",
                    ".npmrc",
                    "id_rsa",
                    "id_ed25519",
                    "credentials",
                    "secrets",
                    "auth.json"
                ]
                .iter()
                .any(|s| lower.contains(s)),
            "Excluded path {name}"
        );
        current.push(component);
        match current.symlink_metadata() {
            Ok(md) => ensure!(!duet::link(&md), "Link in {name}"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok((i, rel.into()))
}
fn baseline(root: &Path, rel: &Path) -> Result<Option<String>> {
    if !root.ancestors().any(|dir| dir.join(".git").exists()) {
        return Ok(None);
    }
    let git = process::locate("git").context("Git is required for a repository diff")?;
    let run = |args: &[&str]| {
        let mut cmd = process::command(&git);
        cmd.current_dir(root)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .args(["--literal-pathspecs", "-c", "core.fsmonitor=false"])
            .args(args);
        process::output(&mut cmd, 5, MAX)
    };
    let file = rel.to_str().context("Unsupported path")?;
    let entry = match run(&["ls-tree", "-z", "HEAD", "--", file]) {
        Ok(bytes) => bytes,
        Err(e) => {
            // An unborn local branch has no baseline tree.
            if run(&["symbolic-ref", "-q", "HEAD"]).is_ok()
                && run(&["rev-list", "--all", "--max-count=1"])?.is_empty()
            {
                return Ok(None);
            }
            return Err(e);
        }
    };
    if entry.is_empty() {
        return Ok(None);
    }
    let entry = std::str::from_utf8(&entry)?;
    ensure!(entry.starts_with("100"), "Only regular files are supported");
    let object = entry
        .split_whitespace()
        .nth(2)
        .context("Missing baseline object")?;
    Ok(Some(String::from_utf8(run(&[
        "cat-file", "blob", object,
    ])?)?))
}
impl Packet {
    pub fn capture(roots: &[PathBuf], paths: &[String]) -> Result<Self> {
        ensure!(
            model::folders(roots)? == roots,
            "The working folders changed"
        );
        let mut text = String::new();
        for name in paths {
            let (i, rel) = resolve(roots, name)?;
            let root = &roots[i];
            let file = root.join(&rel);
            let saved = match file.symlink_metadata() {
                Ok(md) => {
                    ensure!(
                        md.is_file() && md.len() <= MAX as u64,
                        "Select smaller regular text files"
                    );
                    let wanted = file.clone();
                    let visible = ignore::WalkBuilder::new(root)
                        .hidden(false)
                        .parents(false)
                        .git_global(false)
                        .git_exclude(true)
                        .require_git(false)
                        .filter_entry(move |e| wanted.starts_with(e.path()))
                        .build()
                        .any(|entry| entry.is_ok_and(|e| e.path() == file));
                    ensure!(visible, "Ignored path {name}");
                    Some(fs::read_to_string(&file)?)
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            let base = baseline(root, &rel)?;
            ensure!(
                saved.is_some() || base.is_some(),
                "No saved file or tracked deletion at {name}"
            );
            let before = base.as_deref().unwrap_or_default();
            let after = saved.as_deref().unwrap_or_default();
            safe(before)?;
            safe(after)?;
            writeln!(
                text,
                "File {name} · HEAD {} · saved {}",
                base.as_deref().map(hash).as_deref().unwrap_or("absent"),
                saved.as_deref().map(hash).as_deref().unwrap_or("deleted")
            )?;
            if before == after {
                writeln!(text, "{after}")?;
            } else {
                writeln!(
                    text,
                    "{}",
                    similar::TextDiff::from_lines(before, after)
                        .unified_diff()
                        .context_radius(5)
                        .header("HEAD", "saved")
                )?;
            }
            ensure!(
                text.len() <= MAX,
                "Evidence exceeds 128 KiB. Narrow the scope."
            );
        }
        Ok(Self {
            revision: hash(&text),
            text,
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Verdict {
    pub verdict: String,
    revision: String,
    findings: Vec<Finding>,
    checks: Vec<String>,
    uncertainties: Vec<String>,
    feedback: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finding {
    location: String,
    evidence: String,
    action: String,
}
impl Verdict {
    pub fn parse(raw: &str, revision: &str) -> Result<Self> {
        let v: Self = serde_json::from_str(raw).context("Expected a single JSON verdict")?;
        ensure!(v.revision == revision, "Review is for a different revision");
        ensure!(
            !v.feedback.trim().is_empty()
                && v.findings
                    .iter()
                    .all(|f| [&f.location, &f.evidence, &f.action]
                        .iter()
                        .all(|s| !s.trim().is_empty()))
                && v.uncertainties
                    .iter()
                    .chain(&v.checks)
                    .all(|s| !s.trim().is_empty()),
            "Incomplete evidence"
        );
        ensure!(
            match v.verdict.as_str() {
                "agree" => v.findings.is_empty() && !v.checks.is_empty(),
                "concerns" => !v.findings.is_empty(),
                "insufficient" => !v.uncertainties.is_empty(),
                _ => false,
            },
            "Invalid verdict or missing evidence"
        );
        Ok(v)
    }
}
