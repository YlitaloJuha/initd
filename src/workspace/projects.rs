//! On-demand project directories. Only the chosen API receives the listing
//! credential. Clone with Git's own credentials, never with an API response URL.
use super::{Remote, normalise, process};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use url::Url;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Host {
    #[default]
    GitHub,
    GitLab,
    Forgejo,
    Gitea,
    Bitbucket,
    Azure,
    Direct,
    Local,
}
impl Host {
    pub const CHOICES: [(Self, &'static str); 8] = [
        (Self::GitHub, "GitHub"),
        (Self::GitLab, "GitLab"),
        (Self::Forgejo, "Forgejo"),
        (Self::Gitea, "Gitea"),
        (Self::Bitbucket, "Bitbucket Cloud"),
        (Self::Azure, "Azure DevOps"),
        (Self::Direct, "Git URL"),
        (Self::Local, "Local"),
    ];
}
#[derive(Default, Clone)]
pub(crate) struct Account {
    pub host: Host,
    pub server: String,
    pub scope: String,
    pub email: String,
    pub token: String,
}
#[derive(Clone)]
pub(crate) enum Source {
    Github(Remote),
    Git(Url),
    Local(PathBuf),
}
#[derive(Clone)]
pub(crate) struct Project {
    pub name: String,
    pub source: Source,
}
#[derive(Default)]
pub(crate) struct Listing {
    pub items: Vec<Project>,
    pub next: Option<String>,
}

fn base(text: &str) -> Result<Url> {
    let url = Url::parse(text.trim()).context("Enter an HTTPS server address")?;
    ensure!(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Use an HTTPS address without credentials, query or fragment"
    );
    Ok(url)
}
fn segment(s: &str) -> Result<&str> {
    ensure!(
        !s.is_empty()
            && !matches!(s, "." | "..")
            && !s.starts_with('-')
            && !s.ends_with(['.', ' '])
            && !s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            && !s.chars().any(char::is_control),
        "Invalid project or workspace name"
    );
    Ok(s)
}
fn append(mut url: Url, parts: &[&str]) -> Url {
    url.path_segments_mut()
        .expect("HTTPS base")
        .pop_if_empty()
        .extend(parts);
    url
}
impl Account {
    fn endpoint(&self, page: u32) -> Result<(Url, String)> {
        use Host::*;
        let token = self.token.trim();
        ensure!(
            !token.is_empty() && token.len() <= 1024 && token.bytes().all(|b| b.is_ascii_graphic()),
            "Enter a valid API token"
        );
        let basic = |user: &str| {
            format!(
                "Authorization: Basic {}",
                STANDARD.encode(format!("{user}:{token}"))
            )
        };
        let mut url;
        let header = match self.host {
            GitHub => {
                url = base("https://api.github.com/user/repos")?;
                url.set_query(Some("per_page=50&sort=pushed"));
                format!("Authorization: Bearer {token}")
            }
            GitLab => {
                url = append(base(&self.server)?, &["api", "v4", "projects"]);
                url.set_query(Some(
                    "membership=true&simple=true&per_page=50&order_by=last_activity_at",
                ));
                format!("PRIVATE-TOKEN: {token}")
            }
            Gitea | Forgejo => {
                url = append(base(&self.server)?, &["api", "v1", "user", "repos"]);
                url.set_query(Some("limit=50"));
                format!("Authorization: token {token}")
            }
            Bitbucket => {
                let email = self.email.trim();
                ensure!(
                    email.contains('@') && !email.contains(':') && email.len() < 256,
                    "Enter your Atlassian account email"
                );
                url = append(
                    base("https://api.bitbucket.org/2.0/repositories")?,
                    &[segment(self.scope.trim())?],
                );
                url.set_query(Some("pagelen=50"));
                basic(email)
            }
            Azure => {
                url = append(
                    base("https://dev.azure.com")?,
                    &[segment(self.scope.trim())?, "_apis", "git", "repositories"],
                );
                url.set_query(Some("api-version=7.1"));
                basic("")
            }
            Direct | Local => bail!("Choose a provider"),
        };
        if self.host != Azure {
            url.query_pairs_mut().append_pair("page", &page.to_string());
        }
        Ok((url, header))
    }

    pub fn list(&self, cursor: Option<String>) -> Result<Listing> {
        if self.host == Host::GitHub && self.token.is_empty() {
            let page = super::github(false, cursor)?;
            return Ok(Listing {
                items: page
                    .items
                    .into_iter()
                    .map(|r| Project {
                        name: r.name.clone(),
                        source: Source::Github(r),
                    })
                    .collect(),
                next: page.cursor,
            });
        }
        let page = cursor.as_deref().unwrap_or("1").parse()?;
        let (url, header) = self.endpoint(page)?;
        let curl = process::locate("curl").context("Install curl to list repositories")?;
        let mut cmd = process::command(&curl);
        cmd.args([
            "-q",
            "--silent",
            "--proto",
            "=https",
            "--max-time",
            "30",
            "--globoff",
            "--header",
            "@-",
            "--write-out",
            "\n%{http_code}",
            url.as_str(),
        ]);
        // No token in argv, files or diagnostic output. Never follow redirects.
        let (reader, mut writer) = std::io::pipe()?;
        writeln!(writer, "{header}")?;
        drop(writer);
        let bytes = process::read_output(
            &mut cmd,
            35,
            16 * 1024 * 1024,
            reader.into(),
            &AtomicBool::new(false),
        )
        .map_err(|_| {
            anyhow::anyhow!(
                "Could not reach the provider. Check the server address and HTTPS connection."
            )
        })?;
        let split = bytes
            .iter()
            .rposition(|b| *b == b'\n')
            .context("Incomplete provider response")?;
        let (body, status) = (&bytes[..split], &bytes[split + 1..]);
        match status {
            b"200" => self.parse(body, page),
            b"401" | b"403" => {
                bail!("Access denied. Check the token and repository read permissions.")
            }
            b"404" => bail!("Project directory not found. Check the server or workspace."),
            b"429" => bail!("Provider rate limit reached. Try again later."),
            _ => bail!("Listing failed. Check the API address, account and permissions."),
        }
    }

    fn parse(&self, bytes: &[u8], page: u32) -> Result<Listing> {
        use Host::*;
        let data: Value = serde_json::from_slice(bytes)?;
        let rows = match self.host {
            Bitbucket => &data["values"],
            Azure => &data["value"],
            _ => &data,
        }
        .as_array()
        .context("Unexpected repository list")?;
        let more = match self.host {
            Azure => false,
            Bitbucket => data["next"].is_string(),
            Forgejo | Gitea => !rows.is_empty(),
            _ => rows.len() >= 50,
        };
        let mut items = vec![];
        for row in rows {
            let (origin, raw) = match self.host {
                GitHub => (base("https://github.com")?, row["full_name"].as_str()),
                GitLab => (base(&self.server)?, row["path_with_namespace"].as_str()),
                Forgejo | Gitea => (base(&self.server)?, row["full_name"].as_str()),
                Bitbucket => (base("https://bitbucket.org")?, row["full_name"].as_str()),
                Azure => {
                    let project = segment(
                        row["project"]["name"]
                            .as_str()
                            .context("Missing Azure project")?,
                    )?;
                    let name = segment(row["name"].as_str().context("Missing Azure repository")?)?;
                    let url = append(
                        base("https://dev.azure.com")?,
                        &[segment(self.scope.trim())?, project, "_git", name],
                    );
                    items.push(Project {
                        name: format!("{project}/{name}"),
                        source: Source::Git(url),
                    });
                    continue;
                }
                _ => bail!("Invalid directory"),
            };
            let name = raw.context("Missing repository name")?;
            let parts = name.split('/').map(segment).collect::<Result<Vec<_>>>()?;
            ensure!(parts.len() >= 2, "Missing repository owner");
            let mut url = append(origin, &parts);
            url.set_path(&format!("{}.git", url.path()));
            items.push(Project {
                name: name.to_owned(),
                source: Source::Git(url),
            });
        }
        Ok(Listing {
            items,
            next: more.then(|| (page + 1).to_string()),
        })
    }
}

impl Project {
    pub fn direct(text: &str) -> Result<Self> {
        let url = base(text)?;
        let name = segment(
            url.path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .trim_end_matches(".git"),
        )?;
        Ok(Self {
            name: name.into(),
            source: Source::Git(url),
        })
    }
    pub fn add(self, parent: PathBuf) -> Result<PathBuf> {
        match self.source {
            Source::Local(path) => normalise(&path),
            Source::Github(repo) => super::clone_repo(repo, parent),
            Source::Git(url) => {
                let parent = normalise(&parent)?;
                let dest = parent.join(segment(self.name.rsplit('/').next().unwrap_or_default())?);
                let mut cmd = super::history::git(&parent)?;
                cmd.env("GIT_ALLOW_PROTOCOL", "https")
                    .args([
                        "-c",
                        "core.hooksPath=/dev/null",
                        "clone",
                        "--",
                        url.as_str(),
                    ])
                    .arg(&dest);
                // Reserve a new directory atomically. Never erase a partial checkout.
                fs::create_dir(&dest).with_context(|| {
                    format!(
                        "Choose a writable parent without an existing {}",
                        dest.display()
                    )
                })?;
                if process::output(&mut cmd, 600, 65536).is_err() {
                    let _ = fs::remove_dir(&dest);
                    bail!(
                        "Git clone failed. Check Git credentials and inspect {} for partial files.",
                        dest.display()
                    );
                }
                normalise(&dest)
            }
        }
    }
}

pub(crate) fn local(folder: &Path) -> Result<Listing> {
    let mut items = vec![];
    let root = normalise(folder)?;
    for dir in std::iter::once(root.clone())
        .chain(fs::read_dir(&root)?.filter_map(|e| e.ok().map(|e| e.path())))
    {
        if dir.is_dir() && !dir.is_symlink() && dir.join(".git").exists() {
            items.push(Project {
                name: dir.display().to_string(),
                source: Source::Local(dir),
            });
        }
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Listing { items, next: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Host::*;

    fn account(host: Host) -> Account {
        Account {
            host,
            server: "https://code.example.org/team".into(),
            scope: "studio".into(),
            email: "test@example.org".into(),
            token: "fixture-secret".into(),
        }
    }

    #[test]
    fn list_contracts_keep_auth_and_clone_hosts_separate() -> Result<()> {
        let common = r#"[{"full_name":"a/b","clone_url":"https://other.invalid/a/b"}]"#;
        for (host, api, response, clone, header) in [
            (
                GitHub,
                "https://api.github.com/user/repos",
                common,
                "https://github.com/a/b.git",
                "Authorization: Bearer ",
            ),
            (
                GitLab,
                "https://code.example.org/team/api/v4/projects",
                r#"[{"path_with_namespace":"group/sub/repo"}]"#,
                "https://code.example.org/team/group/sub/repo.git",
                "PRIVATE-TOKEN: ",
            ),
            (
                Forgejo,
                "https://code.example.org/team/api/v1/user/repos",
                common,
                "https://code.example.org/team/a/b.git",
                "Authorization: token ",
            ),
            (
                Gitea,
                "https://code.example.org/team/api/v1/user/repos",
                common,
                "https://code.example.org/team/a/b.git",
                "Authorization: token ",
            ),
            (
                Bitbucket,
                "https://api.bitbucket.org/2.0/repositories/studio",
                r#"{"values":[{"full_name":"studio/site"}],"next":"https://other.invalid"}"#,
                "https://bitbucket.org/studio/site.git",
                "Authorization: Basic ",
            ),
            (
                Azure,
                "https://dev.azure.com/studio/_apis/git/repositories",
                r#"{"value":[{"name":"web ui","project":{"name":"Admin tools"}}]}"#,
                "https://dev.azure.com/studio/Admin%20tools/_git/web%20ui",
                "Authorization: Basic ",
            ),
        ] {
            let account = account(host);
            let (url, auth) = account.endpoint(2)?;
            assert_eq!(url.as_str().split('?').next(), Some(api));
            assert!(!url.as_str().contains(&account.token));
            assert!(auth.starts_with(header));
            if host != Azure {
                assert!(url.query_pairs().any(|(k, v)| k == "page" && v == "2"));
                // A page is full at 50 rows, so the server has to use the same size.
                assert!(url.query_pairs().any(|(_, v)| v == "50"));
            }
            let out = account.parse(response.as_bytes(), 2)?;
            let Source::Git(actual) = &out.items[0].source else {
                panic!("missing clone URL")
            };
            assert_eq!(actual.as_str(), clone);
            let more = matches!(host, Bitbucket | Forgejo | Gitea);
            assert_eq!(out.next.as_deref(), more.then_some("3"));
        }
        Ok(())
    }

    #[test]
    fn a_full_page_offers_the_next_and_an_empty_one_ends_the_list() -> Result<()> {
        for (host, rows, more) in [
            (GitHub, 50, true),
            (GitHub, 49, false),
            (Gitea, 1, true),
            (Gitea, 0, false),
        ] {
            let page = vec![r#"{"full_name":"a/b"}"#; rows].join(",");
            let out = account(host).parse(format!("[{page}]").as_bytes(), 1)?;
            assert_eq!(out.items.len(), rows);
            assert_eq!(out.next.as_deref(), more.then_some("2"));
        }
        Ok(())
    }

    #[test]
    fn invalid_urls_credentials_and_paths_never_start_network_requests() {
        for raw in [
            "file:///etc/passwd",
            "http://host/repo",
            "https://user:pass@host/a",
            "https://host/a?token=x",
            "https://host/",
            "-u",
        ] {
            assert!(Project::direct(raw).is_err());
        }
        let mut a = account(Forgejo);
        // GitHub without a token goes through the GitHub CLI. Nothing else does.
        for (host, token) in [
            (Forgejo, "token\nHeader: value"),
            (GitLab, ""),
            (GitHub, "a b"),
        ] {
            (a.host, a.token) = (host, token.into());
            let error = a.list(None).err().unwrap().to_string();
            assert_eq!(error, "Enter a valid API token");
        }
        a = account(Forgejo);
        for body in [
            r#"[{"full_name":"x/.."}]"#,
            r#"[{"full_name":"x/../y"}]"#,
            r#"[{"full_name":"x/-option"}]"#,
            r#"{"message":"no access"}"#,
        ] {
            assert!(a.parse(body.as_bytes(), 1).is_err());
        }
    }

    #[test]
    fn local_search_is_shallow_and_clone_preserves_existing_directory() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let repo = root.join("site");
        fs::create_dir_all(repo.join(".git"))?;
        fs::create_dir_all(repo.join("nested/.git"))?;
        fs::write(repo.join("pending"), "safe")?;
        let mut page = local(&root)?;
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items.pop().unwrap().add(PathBuf::new())?, repo);
        let clone = Project::direct("https://example.invalid/team/site.git")?.add(root);
        let error = clone.unwrap_err().to_string();
        assert!(error.contains("without an existing"), "{error}");
        assert_eq!(fs::read(repo.join("pending"))?, b"safe");
        Ok(())
    }
}
