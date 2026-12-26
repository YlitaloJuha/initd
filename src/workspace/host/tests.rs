//! Every host is a folder, and `gh` and `glab` are scripts that answer from a list.
use super::*;
use crate::{model::normalise, workspace::fixture_git};
use std::fs;
#[cfg(unix)]
use std::path::Path;

static NO: AtomicBool = AtomicBool::new(false);

fn at(address: &str) -> Address {
    Address::read(address).unwrap()
}

#[test]
fn every_address_leads_to_the_page_of_its_repository() {
    use Kind::*;
    let own = "https://git.example.com";
    for (address, kind, start, page) in [
        (
            "https://github.com/mira/shop.git",
            GitHub,
            "",
            "https://github.com/mira/shop",
        ),
        (
            "git@github.com:mira/shop.git",
            GitHub,
            "",
            "https://github.com/mira/shop",
        ),
        (
            "ssh://git@ssh.github.com:443/mira/shop",
            GitHub,
            "",
            "https://github.com/mira/shop",
        ),
        (
            "git@shop.ghe.com:mira/shop.git",
            GitHub,
            "",
            "https://shop.ghe.com/mira/shop",
        ),
        (
            "https://a:b@gitlab.com/shop/web/cart.git/",
            GitLab,
            "",
            "https://gitlab.com/shop/web/cart",
        ),
        (
            "ssh://git@altssh.gitlab.com:443/shop/cart.git",
            GitLab,
            "",
            "https://gitlab.com/shop/cart",
        ),
        (
            "git@codeberg.org:mira/shop.git",
            Forgejo,
            "",
            "https://codeberg.org/mira/shop",
        ),
        (
            "git@gitea.com:mira/shop.git",
            Gitea,
            "",
            "https://gitea.com/mira/shop",
        ),
        (
            "git@ssh.bitbucket.org:mira/shop.git",
            Bitbucket,
            "",
            "https://bitbucket.org/mira/shop",
        ),
        (
            "https://mira@bitbucket.org/mira/shop.git",
            Bitbucket,
            "",
            "https://bitbucket.org/mira/shop",
        ),
        (
            "https://org@dev.azure.com/org/My%20Shop/_git/cart",
            Azure,
            "",
            "https://dev.azure.com/org/My%20Shop/_git/cart",
        ),
        (
            "git@ssh.dev.azure.com:v3/org/My Shop/cart",
            Azure,
            "",
            "https://dev.azure.com/org/My%20Shop/_git/cart",
        ),
        (
            "org@vs-ssh.visualstudio.com:v3/org/shop/cart",
            Azure,
            "",
            "https://dev.azure.com/org/shop/_git/cart",
        ),
        (
            "ssh://Org@vs-ssh.visualstudio.com:22/DefaultCollection/shop/_ssh/cart",
            Azure,
            "",
            "https://org.visualstudio.com/DefaultCollection/shop/_git/cart",
        ),
        (
            "ssh://org@vs-ssh.visualstudio.com/_ssh/_full/shop",
            Azure,
            "",
            "https://org.visualstudio.com/_git/shop",
        ),
        (
            "https://org.visualstudio.com/shop/_git/cart",
            Azure,
            "",
            "https://org.visualstudio.com/shop/_git/cart",
        ),
        (
            "ssh://tfs.example.com:22/tfs/Main/shop/_ssh/cart",
            Azure,
            "https://tfs.example.com",
            "https://tfs.example.com/tfs/Main/shop/_git/cart",
        ),
        (
            "https://git.example.com:8443/bb/scm/shop/cart.git",
            BitbucketServer,
            "https://git.example.com:8443",
            "https://git.example.com:8443/bb/projects/shop/repos/cart",
        ),
        (
            "https://git.example.com/scm/~mira/cart.git",
            BitbucketServer,
            own,
            "https://git.example.com/users/mira/repos/cart",
        ),
        (
            "ssh://git@git.example.com:7999/shop/cart.git",
            BitbucketServer,
            own,
            "https://git.example.com/projects/shop/repos/cart",
        ),
        (
            "git@git.example.com:shop/a/b.git",
            GitLab,
            "https://git.example.com:8443/git",
            "https://git.example.com:8443/git/shop/a/b",
        ),
        (
            "http://git.example.com:3000/mira/shop#1",
            Gitea,
            "http://git.example.com:3000",
            "http://git.example.com:3000/mira/shop",
        ),
        (
            "git@work:mira/shop #1%.git",
            Forgejo,
            own,
            "https://git.example.com/mira/shop%20%231%25",
        ),
    ] {
        let at = at(address);
        let start = if start.is_empty() {
            let (found, start) = known(&at).unwrap();
            assert_eq!(found, kind, "{address}");
            start
        } else {
            assert_eq!(known(&at), None, "{address}");
            start.into()
        };
        assert_eq!(at.page(kind, &start).as_deref(), Some(page), "{address}");
    }
    for folder in [
        "../server",
        "/srv/a:b/shop",
        "C:\\shop",
        "C:/shop",
        "file:///srv/shop",
        "shop",
    ] {
        assert_eq!(Address::read(folder), None, "{folder}");
    }
    for odd in [
        "git@git.example.com;touch$ifs:mira/shop",
        "ssh://git@git.example.com;touch$ifs/mira/shop",
        "https://git.example.com$(id)/mira/shop",
        "git@-oProxy:mira/shop",
        "git@git.example.com`id`:mira/shop",
    ] {
        assert_eq!(Address::read(odd), None, "{odd}");
    }
    let six = "ssh://git@[2001:db8::1]:2222/mira/shop";
    assert_eq!(at(six).host, "[2001:db8::1]");
    let org = at("evil.example?@vs-ssh.visualstudio.com:v3/org/shop/cart");
    assert_eq!(known(&org), None);
    let web = at("https://a:b@git.example.com:8443/x/y").web;
    assert_eq!(web.as_deref(), Some("https://git.example.com:8443"));
}

#[test]
fn an_answer_about_a_host_is_kept_by_its_name() {
    let mut saved = vec![];
    save(&mut saved, "git.example.com", Some(Kind::Gitea), None);
    save(
        &mut saved,
        "work",
        Some(Kind::GitLab),
        Some("https://git.example.com"),
    );
    save(
        &mut saved,
        "git.example.com",
        None,
        Some("https://git.example.com/git"),
    );
    save(&mut saved, "git.example.com", Some(Kind::Forgejo), None);
    let own = saved.iter().find(|s| s.name == "git.example.com").unwrap();
    assert_eq!(
        (&*own.kind, &*own.web),
        ("forgejo", "https://git.example.com/git")
    );
    assert_eq!(saved.len(), 2);
    for (i, kind) in KINDS.into_iter().enumerate() {
        assert_eq!(KINDS.iter().position(|k| k.id() == kind.id()), Some(i));
    }
    assert_eq!(
        web_start(" https://git.example.com:8443/git/ ").as_deref(),
        Some("https://git.example.com:8443/git")
    );
    for no in [
        "git.example.com",
        "https://",
        "https://a:b@git.example.com",
        "file:///x",
        "https://git.example.com/?a=b",
        "https://git.example.com;id/",
    ] {
        assert_eq!(web_start(no), None, "{no}");
    }
}

#[test]
fn a_shape_or_a_link_is_a_hint_and_nothing_else_is() {
    assert_eq!(
        shape(&at("https://git.example.com/tfs/shop/_git/cart")),
        Some(Kind::Azure)
    );
    assert_eq!(
        shape(&at("https://git.example.com/scm/shop/cart.git")),
        Some(Kind::BitbucketServer)
    );
    assert_eq!(shape(&at("git@git.example.com:scm/cart.git")), None);
    assert_eq!(shape(&at("git@gitlab.example.com:mira/shop.git")), None);
    let link = |path: &str| hint(&[format!("https://git.example.com/mira/shop{path}")]);
    assert_eq!(
        link("/-/merge_requests/new?merge_request%5Bsource_branch%5D=fix"),
        Some(Kind::GitLab)
    );
    assert_eq!(link("/pulls/new/fix"), Some(Kind::Gitea));
    assert_eq!(link("/pull/new/fix"), Some(Kind::GitHub));
    // Forgejo prints this one, and others have it too.
    assert_eq!(link("/compare/main...fix"), None);
}

/// A repository with a pushed branch, whose server has any address.
struct Shop {
    _temp: tempfile::TempDir,
    root: PathBuf,
}
impl Shop {
    fn new(address: &str, branch: &str) -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let dir = normalise(temp.path())?;
        fixture_git(&dir, &["init", "-q", "--bare", "-b", "main", "server"])?;
        fixture_git(&dir, &["init", "-q", "-b", "main", "shop"])?;
        let shop = Self {
            root: dir.join("shop"),
            _temp: temp,
        };
        for (key, value) in [
            ("user.name", "Mira Chen"),
            ("user.email", "mira@example.invalid"),
            ("commit.gpgSign", "false"),
            ("initd.server", "../server"),
        ] {
            shop.git(&["config", key, value])?;
        }
        shop.git(&["commit", "-q", "--allow-empty", "-m", "base"])?;
        shop.git(&["push", "-q", "../server", "main"])?;
        shop.git(&["remote", "add", "origin", address])?;
        shop.git(&["switch", "-qc", branch])?;
        shop.commit("Round totals once\n\nThey were rounded twice.")?;
        Ok(shop)
    }
    fn git(&self, args: &[&str]) -> Result<String> {
        fixture_git(&self.root, args)
    }
    /// Commits and pushes.
    fn commit(&self, message: &str) -> Result<String> {
        self.git(&["commit", "-q", "--allow-empty", "-m", message])?;
        self.git(&["push", "-q", "../server", "HEAD"])?;
        self.git(&["rev-parse", "HEAD"])
    }
    fn plan(&self) -> Result<Plan> {
        match push::look(&self.root, &push::Want::default(), &NO)? {
            push::Look::Ready(plan) => Ok(*plan),
            other => panic!("{other:?}"),
        }
    }
    fn ask(&self, tools: Tools) -> Result<Look> {
        Ok(Look {
            plan: self.plan()?,
            source: None,
            links: vec![],
            saved: vec![],
            tools: Some(tools),
        })
    }
    fn look(&self, tools: Tools) -> Result<Page> {
        look(&self.ask(tools)?, &NO)
    }
    #[cfg(unix)]
    fn look_until(&self, tools: Tools, stop: &AtomicBool) -> Result<Page> {
        look(&self.ask(tools)?, stop)
    }
    #[cfg(unix)]
    fn tool(
        &self,
        name: &str,
        hosts: &[&str],
        answers: Vec<(&str, i32, Value)>,
    ) -> Result<PathBuf> {
        tool(self.root.parent().unwrap(), name, hosts, answers)
    }
}

/// A tool that knows these hosts and gives these answers. An answer is its exit code and
/// what it prints, and a second one for the same question follows the first.
#[cfg(unix)]
pub(crate) fn tool(
    dir: &Path,
    name: &str,
    hosts: &[&str],
    answers: Vec<(&str, i32, Value)>,
) -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let file = dir.join(name);
    fs::write(
        &file,
        r#"#!/usr/bin/env python3
import json, os, sys
here = os.path.abspath(__file__)
data = json.load(open(here + '.json'))
args = sys.argv[1:]
assert os.listdir('.') == [], 'it runs in an empty folder'
assert os.environ['GH_PROMPT_DISABLED'] and 'GH_REPO' not in os.environ
if args[:3] == ['auth', 'status', '--hostname']:
    assert args[4:] == (['--active'] if here.endswith('gh') else []), args
    sys.exit(0 if args[3] in data['hosts'] else 'run auth login first')
assert args[:2] == ['api', '--hostname'] and args[3:5] == ['--include', '--method'], args
args.remove('--include')
question, rest, body = f'{args[4]} {args[2]} {args[5]}', args[6:], None
if rest:
    assert rest[:3] == ['--header', 'Content-Type: application/json', '--input'], rest
    body = json.load(open(rest[3]))
if args[2] not in data['hosts']:
    sys.exit('no call before the sign-in')
log = open(here + '.log', 'a+')
log.seek(0)
before = sum(json.loads(line)[0] == question for line in log)
print(json.dumps([question, body]), file=log)
answers = [a for a in data['answers'] if a[0] == question]
if question.endswith(' user') and not answers:
    answers = [[question, 0, {'login': 'mira', 'username': 'mira.chen'}]]
if not answers:
    sys.exit('nobody expected ' + question)
_, code, text = answers[min(before, len(answers) - 1)]
if text is not None:
    print(f'HTTP/2.0 {code or 200} So', end='\n')
    print('Content-Type: application/json\r\nX-Text: {}\r\n\r', flush=True)
    print(json.dumps(text))
else:
    print('error connecting to the host', file=sys.stderr)
if code >= 400:
    # `glab` names no code when the reasons are a list.
    sys.exit('it said no')
sys.exit(code)
"#,
    )?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700))?;
    let answers: Vec<_> = answers
        .into_iter()
        .map(|(q, code, text)| serde_json::json!([q, code, text]))
        .collect();
    let data = serde_json::json!({ "hosts": hosts, "answers": answers });
    fs::write(file.with_extension("json"), data.to_string())?;
    Ok(file)
}
/// What a tool was told to change.
#[cfg(unix)]
pub(crate) fn sent(tool: &Path) -> Vec<(String, Value)> {
    let log = fs::read_to_string(tool.with_extension("log")).unwrap_or_default();
    let all = log
        .lines()
        .map(|line| serde_json::from_str::<(String, Value)>(line).unwrap());
    all.filter(|(_, body)| !body.is_null()).collect()
}

fn order(plan: Plan, page: Page) -> Order {
    Order {
        into: page.into[0].clone(),
        base: page.base.clone(),
        title: page.title.clone(),
        text: page.text.clone(),
        draft: false,
        edits: true,
        anyway: None,
        fine: Fine::default(),
        plan,
        page,
    }
}

#[track_caller]
fn formed(order: &Order) -> (String, bool) {
    match form(order) {
        Ok(Done::Form(address, cut)) => (address, cut),
        other => panic!("{other:?}"),
    }
}

/// Without a tool every host has a page, with all that its address takes.
#[test]
fn every_host_gets_its_own_form_in_the_browser() -> Result<()> {
    let branch = "fix/#1-a%b&c";
    let name = "fix/%231-a%25b%26c";
    let value = "fix%2F%231-a%25b%26c";
    let words = "title=Round%20totals%20once&body=They%20were%20rounded%20twice.";
    for (address, form) in [
        (
            "git@github.com:mira/shop.git",
            format!("https://github.com/mira/shop/compare/main...{name}?quick_pull=1&{words}"),
        ),
        (
            "git@gitea.com:mira/shop.git",
            format!("https://gitea.com/mira/shop/compare/main...{name}?expand=1&{words}"),
        ),
        (
            "git@codeberg.org:mira/shop.git",
            format!("https://codeberg.org/mira/shop/compare/main...{name}"),
        ),
        (
            "git@gitlab.com:a/b/shop.git",
            format!(
                "https://gitlab.com/a/b/shop/-/merge_requests/new?merge_request%5Bsource_branch%5D={value}&merge_request%5Btarget_branch%5D=main&\
             merge_request%5Btitle%5D=Round%20totals%20once&merge_request%5Bdescription%5D=They%20were%20rounded%20twice."
            ),
        ),
        (
            "git@ssh.dev.azure.com:v3/org/shop/cart",
            format!(
                "https://dev.azure.com/org/shop/_git/cart/pullrequestcreate?sourceRef={value}&targetRef=main"
            ),
        ),
        (
            "git@bitbucket.org:mira/shop.git",
            format!("https://bitbucket.org/mira/shop/pull-requests/new?source={value}&dest=main"),
        ),
    ] {
        let shop = Shop::new(address, branch)?;
        let page = shop.look(Tools::default())?;
        assert!(
            !page.guess && page.start.is_none() && page.found.is_none(),
            "{page:?}"
        );
        let kind = page.kind.unwrap();
        let ready = if kind.tool().is_some() {
            Ready::Missing
        } else {
            Ready::None
        };
        assert_eq!(page.ready, ready);
        assert_eq!(formed(&order(shop.plan()?, page)), (form, false));
    }

    // The original is only known from another remote.
    let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
    shop.git(&["remote", "add", "other", "git@gitlab.com:acme/shop.git"])?;
    shop.git(&["remote", "add", "team", "git@github.com:team/shop.git"])?;
    shop.git(&["remote", "add", "upstream", "https://github.com/acme/shop"])?;
    let page = shop.look(Tools::default())?;
    let names: Vec<_> = page.into.iter().map(|repo| repo.name.as_str()).collect();
    assert_eq!(names, ["acme/shop", "mira/shop", "team/shop"]);
    let mut order = order(shop.plan()?, page);
    let start = "https://github.com/acme/shop/compare/main...mira:fix?quick_pull=1&title=";
    assert!(formed(&order).0.starts_with(start), "{}", formed(&order).0);

    // Inside one organization the owner alone would name the original.
    order.page.repo.name = "Acme/shop-fork".into();
    let start =
        "https://github.com/acme/shop/compare/main...Acme:shop-fork:fix?quick_pull=1&title=";
    assert!(formed(&order).0.starts_with(start), "{}", formed(&order).0);
    order.page.repo.name = "mira/shop".into();

    // Too long for an address, but not lost.
    let title = order.title.clone();
    order.title = "ä".repeat(1000);
    assert!(formed(&order).1 && !formed(&order).0.contains("title="));
    order.title = title;
    order.text = "ä".repeat(1000);
    assert!(formed(&order).1 && !formed(&order).0.contains("body="));
    Ok(())
}

#[test]
fn an_own_server_is_asked_about_only_when_nothing_tells_what_it_is() -> Result<()> {
    let shop = Shop::new("ssh://git@git.example.com:7999/shop/cart.git", "fix")?;
    let page = shop.look(Tools::default())?;
    assert_eq!((page.kind, &*page.host), (None, "git.example.com"));

    let mut ask = shop.ask(Tools::default())?;
    ask.links = vec!["https://git.example.com/shop/cart/pulls/new/fix".into()];
    let page = look(&ask, &NO)?;
    assert_eq!((page.kind, page.guess), (Some(Kind::Gitea), true));
    // Its pages do not follow from the port for SSH, so the person says it first.
    assert_eq!(page.start.as_deref(), Some("https://git.example.com"));
    assert!(form(&order(shop.plan()?, page)).is_err());

    save(
        &mut ask.saved,
        "git.example.com",
        Some(Kind::BitbucketServer),
        Some("https://code.example.com/bb"),
    );
    let page = look(&ask, &NO)?;
    assert_eq!(
        (page.kind, page.guess, &page.start),
        (Some(Kind::BitbucketServer), false, &None)
    );
    let start = "https://code.example.com/bb/projects/shop/repos/cart/pull-requests?create&sourceBranch=fix&targetBranch=main";
    assert_eq!(formed(&order(shop.plan()?, page)).0, start);

    // The same server in a folder, once by SSH and once by HTTPS.
    let start = "https://git.example.com/git";
    save(
        &mut ask.saved,
        "git.example.com",
        Some(Kind::Gitea),
        Some(start),
    );
    for address in [
        "git@git.example.com:mira/shop.git",
        "https://git.example.com/git/mira/shop.git",
    ] {
        let (at, _) = placed(address, &ask.saved).unwrap();
        assert_eq!(at.path, "mira/shop");
    }
    let theirs = "https://git.example.com/git/acme/shop";
    shop.git(&["remote", "add", "upstream", theirs])?;
    let page = look(&ask, &NO)?;
    assert_eq!(page.into[0].web, theirs);
    shop.git(&["remote", "remove", "upstream"])?;

    // The same name for SSH that people give a second account.
    shop.git(&[
        "remote",
        "set-url",
        "origin",
        "git@github.com-work:mira/shop.git",
    ])?;
    let page = shop.look(Tools::default())?;
    assert_eq!((page.kind, page.guess), (Some(Kind::GitHub), true));
    assert_eq!(page.start.as_deref(), Some("https://github.com"));

    // A folder is no host.
    shop.git(&["remote", "set-url", "origin", "../server"])?;
    assert_eq!(shop.look(Tools::default())?.host, "");
    Ok(())
}

#[test]
fn the_form_starts_with_the_commits_or_the_template_of_the_project() -> Result<()> {
    let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
    let page = shop.look(Tools::default())?;
    assert_eq!((&*page.base, &*page.title), ("main", "Round totals once"));
    assert_eq!(page.text, "They were rounded twice.");
    shop.commit("Test it")?;
    let page = shop.look(Tools::default())?;
    assert_eq!(page.title, "Round totals once");
    assert_eq!(page.text, "- Round totals once\n- Test it");
    // A worktree goes back to the branch it was made from, when the server has that.
    shop.git(&["push", "-q", "../server", "HEAD~1:refs/heads/next"])?;
    for (source, base, title) in [
        ("next", "next", "Test it"),
        ("only here", "main", "Round totals once"),
    ] {
        let mut ask = shop.ask(Tools::default())?;
        ask.source = Some(source.into());
        let page = look(&ask, &NO)?;
        assert_eq!((&*page.base, &*page.title), (base, title));
    }
    // The main branch of a fork is old, but the one of the original was fetched.
    let first = shop.git(&["rev-parse", "HEAD~1"])?;
    shop.git(&["update-ref", "refs/remotes/upstream/main", &first])?;
    assert_eq!(shop.look(Tools::default())?.title, "Test it");
    let file = shop.root.join(".github/PULL_REQUEST_TEMPLATE.md");
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(&file, "## Why\r\n")?;
    shop.git(&["add", "."])?;
    shop.commit("Add a template")?;
    assert_eq!(shop.look(Tools::default())?.text, "## Why\n");
    Ok(())
}

#[test]
fn a_commit_gives_no_endless_title_and_nothing_hidden() -> Result<()> {
    let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
    let message = format!("Fix \u{202e}{}\n\nOne\u{202e}\n\tTwo", "ä".repeat(9000));
    shop.git(&["commit", "-q", "--amend", "--allow-empty", "-m", &message])?;
    shop.git(&["push", "-qf", "../server", "HEAD"])?;
    let page = shop.look(Tools::default())?;
    assert!(page.title.starts_with("Fix \\u{202e}ä") && page.title.ends_with("ä…"));
    assert_eq!(page.title.chars().count(), 201);
    assert_eq!(page.text, "One\\u{202e}\n\tTwo");
    Ok(())
}

/// GitLab carries out lines such as `/target_branch production` in a description.
#[test]
fn a_commit_gives_gitlab_no_orders() -> Result<()> {
    let shop = Shop::new("git@gitlab.com:mira/shop.git", "fix")?;
    let body = "/target_branch production\n\nSee /usr/bin and\n/usr/bin/env\n  /Close";
    shop.git(&[
        "commit",
        "-q",
        "--amend",
        "--allow-empty",
        "-m",
        "Fix",
        "-m",
        body,
    ])?;
    shop.git(&["push", "-qf", "../server", "HEAD"])?;
    assert_eq!(
        Kind::GitLab.orders(body),
        ["/target_branch production", "/Close"]
    );
    assert_eq!(Kind::GitLab.orders("a\n\r/close\r\n/\n// no"), ["/close"]);
    assert!(Kind::GitHub.orders(body).is_empty());
    let text = shop.look(Tools::default())?.text;
    let safe = "\\/target_branch production\n\nSee /usr/bin and\n/usr/bin/env\n  \\/Close";
    assert_eq!(text, safe);
    assert!(Kind::GitLab.orders(&text).is_empty());
    // The template of a project may have some on purpose. The view names them.
    let file = shop.root.join(".gitlab/merge_request_templates/Default.md");
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(&file, "/label ~shop\n")?;
    shop.git(&["add", "."])?;
    shop.commit("Add a template")?;
    let text = shop.look(Tools::default())?.text;
    assert_eq!(Kind::GitLab.orders(&text), ["/label ~shop"]);
    Ok(())
}

#[test]
fn a_find_holds_a_title_and_text_until_the_person_agrees_to_exactly_those() -> Result<()> {
    let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
    let mut order = order(shop.plan()?, shop.look(Tools::default())?);
    // Made up, and in parts so that no check reports this file.
    let key = |end: &str| ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb", end].concat();
    order.title = format!("Use {}", key("01"));
    order.text = format!("one\n{}", key("02"));
    let places = |done: Done| -> Vec<_> {
        let Done::Held(found) = done else {
            return vec![];
        };
        found.report.leaks.iter().map(|l| l.place()).collect()
    };
    let done = form(&order)?;
    assert_eq!(places(done.clone()), ["title", "description, line 2"]);
    let Done::Held(found) = done else {
        panic!("the address would have the key");
    };
    order.anyway = Some(found);
    assert!(matches!(form(&order)?, Done::Form(..)));
    order.text += &format!("\n{}", key("03"));
    assert_eq!(places(form(&order)?).len(), 3);
    // A host whose address takes no text gets none.
    order.anyway = None;
    order.page.kind = Some(Kind::Forgejo);
    let Done::Form(address, _) = form(&order)? else {
        panic!("nothing of the text leaves");
    };
    assert!(!address.contains("ghp_"));
    // What the person marked as no secret goes along.
    order.page.kind = Some(Kind::GitHub);
    let profile = tempfile::tempdir()?;
    let Done::Held(found) = form(&order)? else {
        panic!("nothing was marked yet");
    };
    for leak in &found.report.leaks[1..] {
        Fine::add(profile.path(), leak.id)?;
    }
    order.fine = Fine::load(profile.path());
    assert_eq!(places(form(&order)?), ["title"]);
    Ok(())
}

#[cfg(unix)]
mod with_tools {
    use super::*;
    use serde_json::json;
    use std::{
        sync::atomic::Ordering,
        thread,
        time::{Duration, Instant},
    };

    fn github(name: &str, parent: Option<Value>) -> Value {
        json!({ "id": 1, "full_name": name, "html_url": format!("https://github.com/{name}"),
            "default_branch": "main", "parent": parent })
    }
    fn pull(number: u64, state: &str, merged: Option<&str>, head: Value) -> Value {
        json!({ "number": number, "title": "Round \u{202e}totals", "state": state, "draft": false,
            "html_url": format!("https://github.com/acme/shop/pull/{number}"),
            "merged_at": merged, "closed_at": merged,
            "base": { "ref": "main", "repo": { "full_name": "acme/shop" } }, "head": head })
    }
    fn gh(path: PathBuf) -> Tools {
        Tools {
            gh: Some(path),
            glab: None,
        }
    }
    fn glab(path: PathBuf) -> Tools {
        Tools {
            gh: None,
            glab: Some(path),
        }
    }

    #[test]
    fn github_gets_a_pull_request_from_a_fork() -> Result<()> {
        let shop = Shop::new("git@github.com:mira/shop-fork.git", "fix/#1")?;
        let head = shop.git(&["rev-parse", "HEAD"])?;
        let from =
            |name: &str| json!({ "ref": "fix/#1", "sha": head, "repo": { "full_name": name } });
        let acme =
            "GET github.com repos/acme/shop/pulls?state=all&per_page=50&head=mira%3Afix/%231";
        let mira =
            "GET github.com repos/mira/shop-fork/pulls?state=all&per_page=50&head=mira%3Afix/%231";
        let make = "POST github.com repos/acme/shop/pulls";
        let gone = json!({ "ref": "fix/#1", "sha": head, "repo": null });
        // The branch of another fork of the same person, a fork that is gone, and an old one.
        let others = json!([
            pull(1, "open", None, from("mira/shop-old")),
            pull(2, "open", None, gone),
            pull(
                3,
                "closed",
                Some("2026-12-01T10:00:00Z"),
                json!({ "ref": "fix/#1", "sha": "1", "repo": { "full_name": "mira/shop-fork" } })
            ),
        ]);
        let tool = shop.tool(
            "gh",
            &["github.com"],
            vec![
                (
                    "GET github.com repos/mira/shop-fork",
                    0,
                    github("mira/shop-fork", Some(github("acme/shop", None))),
                ),
                (acme, 0, others.clone()),
                (mira, 0, json!([])),
                (make, 0, pull(42, "open", None, from("mira/shop-fork"))),
            ],
        )?;
        let page = shop.look(gh(tool.clone()))?;
        assert_eq!(
            (page.kind, &page.ready, &page.trouble),
            (Some(Kind::GitHub), &Ready::Yes, &None)
        );
        let old = page.found.clone().unwrap();
        assert_eq!(
            (old.number, old.state, &*old.day),
            (3, State::Merged, "2026-12-01")
        );
        assert_eq!(old.title, "Round \\u{202e}totals");
        let names: Vec<_> = page.into.iter().map(|repo| repo.name.as_str()).collect();
        assert_eq!(names, ["acme/shop", "mira/shop-fork"]);

        let mut order = order(shop.plan()?, page);
        order.title = "--title \"@file\" \u{1f600}".into();
        order.text = "@/etc/passwd\n`$(id)`".into();
        order.draft = true;
        // Only a place that the page names, and never into itself.
        let mut elsewhere = order.clone();
        elsewhere.into.name = "acme/other".into();
        let own = Order {
            into: order.page.into[1].clone(),
            base: order.plan.name.clone(),
            ..order.clone()
        };
        for (odd, why) in [(elsewhere, "somewhere else"), (own, "into itself")] {
            let error = create(&odd, &NO).unwrap_err().to_string();
            assert!(error.contains(why), "{error}");
        }
        let Done::Made(made) = create(&order, &NO)? else {
            panic!("it was created");
        };
        assert_eq!((made.number, made.open()), (42, true));
        assert_eq!(
            sent(&tool),
            [(
                make.to_owned(),
                json!({
                    "title": order.title, "body": order.text, "draft": true, "base": "main",
                    "head": "mira:fix/#1", "maintainer_can_modify": true,
                })
            )]
        );

        // The page is about one repository, and the branch goes to another one now.
        shop.git(&[
            "remote",
            "set-url",
            "origin",
            "git@github.com:acme/other.git",
        ])?;
        let moved = Order {
            plan: shop.plan()?,
            ..order.clone()
        };
        for error in [create(&moved, &NO), form(&moved)] {
            let error = error.unwrap_err().to_string();
            assert!(error.contains("has changed"), "{error}");
        }
        let old = "git@github.com:mira/shop-fork.git";
        shop.git(&["remote", "set-url", "origin", old])?;

        // Nothing is sent for what the person did not see.
        shop.commit("One more")?;
        let error = create(&order, &NO).unwrap_err().to_string();
        assert!(error.contains("has changed"), "{error}");
        assert_eq!(sent(&tool).len(), 1);
        Ok(())
    }

    /// `gh auth switch` in a terminal, after the person has read who it is from.
    #[test]
    fn nothing_is_created_from_another_account_than_the_one_shown() -> Result<()> {
        for (kind, address, name) in [
            (Kind::GitHub, "git@github.com:mira/shop.git", "login"),
            (Kind::GitLab, "git@gitlab.com:mira/shop.git", "username"),
        ] {
            let shop = Shop::new(address, "fix")?;
            let mut order = order(shop.plan()?, shop.look(Tools::default())?);
            let host = order.page.host.clone();
            let who = format!("GET {host} user");
            let mut answers = ["mira", "work"]
                .map(|who_is| (&*who, 0, json!({ name: who_is })))
                .to_vec();
            // The token of the other one may not ask, or the host does not answer.
            answers.push((&who, 403, json!({ "message": "Not allowed" })));
            let tool = shop.tool("tool", &[&host], answers)?;
            let api = Api {
                kind,
                tool: tool.clone(),
                host,
                env: vec![],
                patience: 60,
            };
            order.page.account = api.account(&NO);
            assert_eq!(order.page.account, "mira");
            order.page.api = Some(api);
            let error = create(&order, &NO).unwrap_err().to_string();
            assert_eq!(
                error,
                "It would be from work now, not from mira. Look again first."
            );
            let error = create(&order, &NO).unwrap_err().to_string();
            assert_eq!(
                error,
                "It is not known any more who it would be from. Before, it was mira. \
                 Look again first."
            );
            assert!(sent(&tool).is_empty());
        }
        Ok(())
    }

    /// GitHub finds neither the fork nor its requests by owner and branch then.
    #[test]
    fn a_fork_inside_one_organization_is_named_in_full() -> Result<()> {
        let shop = Shop::new("git@github.com:acme/shop-fork.git", "fix")?;
        let head = shop.git(&["rev-parse", "HEAD"])?;
        let from = |name: &str| json!({ "ref": "fix", "sha": head, "repo": { "full_name": name } });
        let page = |repo: &str, n| {
            format!("GET github.com repos/acme/{repo}/pulls?state=all&per_page=100&page={n}")
        };
        let (one, two) = (page("shop", 1), page("shop", 2));
        let fork = page("shop-fork", 1);
        let own = github("acme/shop-fork", Some(github("acme/shop", None)));
        let full = vec![pull(9, "open", None, from("acme/shop")); 100];
        let make = "POST github.com repos/acme/shop/pulls";
        let tool = shop.tool(
            "gh",
            &["github.com"],
            vec![
                ("GET github.com repos/acme/shop-fork", 0, own),
                (&one, 0, json!(full)),
                (&two, 0, json!([])),
                (
                    &two,
                    0,
                    json!([pull(7, "open", None, from("acme/shop-fork"))]),
                ),
                (&fork, 0, json!([])),
                (make, 0, pull(7, "open", None, from("acme/shop-fork"))),
            ],
        )?;
        let page = shop.look(gh(tool.clone()))?;
        assert_eq!((&page.found, &page.trouble), (&None, &None));
        let mut order = order(shop.plan()?, page);
        order.edits = false;
        assert!(matches!(create(&order, &NO)?, Done::Made(_)));
        let (_, body) = &sent(&tool)[0];
        assert_eq!(
            (&body["head"], &body["head_repo"]),
            (&json!("fix"), &json!("acme/shop-fork"))
        );
        let found = shop.look(gh(tool))?.found.unwrap();
        assert_eq!(found.number, 7);
        // An old server may not know `head_repo` and take the branch of the original.
        let (fork, new) = ("acme/shop-fork", head.as_str());
        for (name, branch, sha) in [
            ("acme/shop", "fix", new),
            (fork, "x", new),
            (fork, "fix", "1"),
        ] {
            let head = json!({ "ref": branch, "sha": sha, "repo": { "full_name": name } });
            let answers = vec![(make, 0, pull(8, "open", None, head))];
            shop.tool("gh", &["github.com"], answers)?;
            let made = create(&order, &NO)?;
            assert!(
                matches!(&made, Done::Strange(r) if r.number == 8),
                "{made:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn an_answer_that_is_no_list_is_not_taken_for_none() -> Result<()> {
        let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
        let there = "GET github.com repos/mira/shop/pulls?state=all&per_page=50&head=mira%3Afix";
        let tool = shop.tool(
            "gh",
            &["github.com"],
            vec![
                (
                    "GET github.com repos/mira/shop",
                    0,
                    github("mira/shop", None),
                ),
                (there, 0, json!({ "message": "Moved" })),
            ],
        )?;
        let page = shop.look(gh(tool))?;
        assert_eq!(page.trouble.as_deref(), Some("The host gave no list"));

        shop.git(&[
            "remote",
            "set-url",
            "origin",
            "git@gitlab.com:mira/shop.git",
        ])?;
        let own = json!({ "id": 7, "path_with_namespace": "mira/shop",
            "web_url": "https://gitlab.com/mira/shop", "default_branch": "main" });
        let there = "GET gitlab.com projects/7/merge_requests?scope=all&state=all&per_page=50&source_branch=fix";
        let answers = vec![
            ("GET gitlab.com projects/mira%2Fshop", 0, own),
            (there, 0, json!({ "message": "Moved" })),
        ];
        let page = shop.look(glab(shop.tool("glab", &["gitlab.com"], answers)?))?;
        assert_eq!(page.trouble.as_deref(), Some("The host gave no list"));
        Ok(())
    }

    #[test]
    fn gitlab_gets_a_merge_request_inside_groups_and_from_a_fork() -> Result<()> {
        let project = |id: u64, name: &str| {
            json!({ "id": id, "path_with_namespace": name,
            "web_url": format!("https://git.example.com/{name}"), "default_branch": "trunk" })
        };
        let shop = Shop::new("ssh://git@git.example.com:2222/a/b/shop.git", "fix/#1")?;
        let mut own = project(7, "a/b/shop");
        own["forked_from_project"] = project(3, "acme/shop");
        let head = shop.git(&["rev-parse", "HEAD"])?;
        let there = |id: u64| {
            format!(
                "GET git.example.com projects/{id}/merge_requests?scope=all&state=all&per_page=50&source_branch=fix%2F%231"
            )
        };
        let request = |iid: u64, from: u64, state: &str| {
            json!({ "iid": iid, "title": "Round totals", "state": state,
            "web_url": format!("https://git.example.com/acme/shop/-/merge_requests/{iid}"), "draft": state == "opened",
            "source_project_id": from, "source_branch": "fix/#1", "target_branch": "trunk", "sha": head, "closed_at": "2026-12-02T10:00:00Z" })
        };
        let make = "POST git.example.com projects/7/merge_requests";
        let tool = shop.tool(
            "glab",
            &["git.example.com"],
            vec![
                ("GET git.example.com projects/a%2Fb%2Fshop", 0, own),
                (
                    &there(3),
                    0,
                    json!([request(1, 9, "opened"), request(2, 7, "closed")]),
                ),
                (&there(7), 0, json!([])),
                (make, 0, request(5, 7, "opened")),
            ],
        )?;
        // Nobody had to say that this is GitLab, nor where its pages are.
        let page = shop.look(glab(tool.clone()))?;
        assert_eq!(
            (page.kind, page.guess, &page.start),
            (Some(Kind::GitLab), false, &None)
        );
        assert_eq!(
            (page.found.as_ref().unwrap().state, &*page.base),
            (State::Closed, "trunk")
        );
        let mut order = order(shop.plan()?, page);
        order.draft = true;
        assert_eq!(order.page.account, "mira.chen");
        assert!(matches!(create(&order, &NO)?, Done::Made(made) if made.number == 5));
        assert_eq!(
            sent(&tool),
            [(
                make.to_owned(),
                json!({
                    "title": "Draft: Round totals once", "description": "They were rounded twice.",
                    "source_branch": "fix/#1", "target_branch": "trunk", "target_project_id": 3,
                })
            )]
        );
        let wrong = [
            ("source_project_id", json!(3)),
            ("source_branch", json!("x")),
            ("sha", json!("1")),
            ("sha", Value::Null),
        ];
        for (field, value) in wrong {
            let mut made = request(6, 7, "opened");
            made[field] = value.clone();
            shop.tool("glab", &["git.example.com"], vec![(make, 0, made)])?;
            let strange = matches!(create(&order, &NO)?, Done::Strange(_));
            // GitLab can look for the commit after it has answered.
            assert_eq!(strange, !value.is_null(), "{field}");
        }
        Ok(())
    }

    #[test]
    fn a_failure_says_why_and_looks_whether_the_request_is_there_after_all() -> Result<()> {
        let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
        let there = "GET github.com repos/mira/shop/pulls?state=all&per_page=50&head=mira%3Afix";
        let make = "POST github.com repos/mira/shop/pulls";
        let repo = (
            "GET github.com repos/mira/shop",
            0,
            github("mira/shop", None),
        );
        let from = json!({ "ref": "fix", "sha": "1", "repo": { "full_name": "Mira/shop" } });
        let no = json!({ "message": "Validation Failed", "status": "422",
            "errors": [{ "code": "custom", "message": "No commits between main and fix" }] });
        let tool = shop.tool(
            "gh",
            &["github.com"],
            vec![
                repo.clone(),
                (there, 0, json!([])),
                (there, 0, json!([])),
                (there, 0, json!([pull(8, "open", None, from)])),
                (make, 422, no),
                (make, 1, Value::Null),
            ],
        )?;
        let order = order(shop.plan()?, shop.look(gh(tool.clone()))?);
        let error = create(&order, &NO).unwrap_err().to_string();
        assert_eq!(error, "Validation Failed\nNo commits between main and fix");
        // The connection breaks after GitHub has it.
        assert!(matches!(create(&order, &NO)?, Done::Made(made) if made.number == 8));

        // GitLab gives a list of reasons, and `glab` then says nothing that can be used.
        let list = json!({ "message": ["Another open merge request already exists"] });
        let answers = vec![repo.clone(), (there, 0, json!([])), (make, 409, list)];
        shop.tool("gh", &["github.com"], answers)?;
        let error = create(&order, &NO).unwrap_err().to_string();
        assert_eq!(error, "Another open merge request already exists");

        // Not there yet is no proof, whether the connection broke, the server had a fault or the
        // answer was no answer.
        for (code, text) in [
            (1, Value::Null),
            (408, json!({ "message": "Slow" })),
            (502, json!({ "message": "Oops" })),
            (0, json!("?")),
        ] {
            let answers = vec![repo.clone(), (there, 0, json!([])), (make, code, text)];
            shop.tool("gh", &["github.com"], answers)?;
            fs::remove_file(tool.with_extension("log"))?;
            let lost = create(&order, &NO)?;
            assert!(matches!(lost, Done::Unsure(_)), "{code}: {lost:?}");
        }
        let answers = vec![repo, (there, 1, Value::Null), (make, 1, Value::Null)];
        shop.tool("gh", &["github.com"], answers)?;
        let lost = create(&order, &NO)?;
        assert!(matches!(&lost, Done::Unsure(why) if why == "error connecting to the host"));
        let page = shop.look(gh(tool))?;
        assert_eq!(
            page.trouble.as_deref(),
            Some("error connecting to the host")
        );
        Ok(())
    }

    /// The advice to sign in would send the person the wrong way.
    #[test]
    fn a_tool_that_hangs_is_not_taken_for_signed_out() -> Result<()> {
        let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
        let dir = shop.root.parent().unwrap().to_owned();
        let (here, go) = (dir.display(), dir.join("go"));
        let text = format!(
            "echo >> '{here}/began'\n\
             for i in $(seq 400); do [ -e '{here}/go' ] && break; sleep 0.05; done"
        );
        let mut api = script(&dir, Kind::GitHub, &text)?;
        api.host = "github.com".into();
        let tool = api.tool.clone();
        let began = || {
            fs::read_to_string(dir.join("began"))
                .unwrap_or_default()
                .len()
        };
        for n in 1..=process::MOST {
            let stop = AtomicBool::new(false);
            thread::scope(|scope| {
                scope.spawn(|| shop.look_until(gh(tool.clone()), &stop));
                let end = Instant::now() + Duration::from_secs(20);
                while began() < n {
                    assert!(Instant::now() < end, "it never came");
                    thread::sleep(Duration::from_millis(10));
                }
                stop.store(true, Ordering::Release);
            });
        }
        let page = shop.look(gh(tool.clone()))?;
        // Nothing was sent, so nobody has to wonder whether it is there.
        let mut order = order(shop.plan()?, page.clone());
        order.page.api = Some(api);
        let made = create(&order, &NO);
        fs::write(go, "")?;
        assert!(made.unwrap_err().is::<process::Busy>());
        process::quiet(&tool);
        assert_eq!(page.ready, Ready::Yes);
        assert_eq!(
            page.trouble.as_deref(),
            Some("tool still works on earlier questions. Try again later.")
        );
        // The browser still works.
        assert_eq!(page.repo.web, "https://github.com/mira/shop");
        Ok(())
    }

    /// Someone who no longer waits for it would create a second one.
    #[test]
    fn creating_is_waited_for_until_the_tool_ends() -> Result<()> {
        let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
        let there = "GET github.com repos/mira/shop/pulls?state=all&per_page=50&head=mira%3Afix";
        let make = "POST github.com repos/mira/shop/pulls";
        let head = shop.git(&["rev-parse", "HEAD"])?;
        let from = json!({ "ref": "fix", "sha": head, "repo": { "full_name": "mira/shop" } });
        let own = github("mira/shop", None);
        let answers = vec![
            ("GET github.com repos/mira/shop", 0, own),
            (there, 0, json!([])),
            (make, 0, pull(8, "open", None, from)),
        ];
        let tool = shop.tool("gh", &["github.com"], answers)?;
        let mut order = order(shop.plan()?, shop.look(gh(tool.clone()))?);
        let script = fs::read_to_string(&tool)?;
        let slow = "import json, os, sys, time\ntime.sleep(2)\n";
        fs::write(&tool, script.replace("import json, os, sys\n", slow))?;
        order.page.api.as_mut().unwrap().patience = 1;
        let api = order.page.api.as_ref().unwrap();
        let error = api.call("GET", "user", None, &NO).unwrap_err().to_string();
        assert_eq!(error, "gh did not answer in time.");
        // Otherwise it would stop there, because nobody knows who it is from.
        order.page.account.clear();
        let made = create(&order, &NO)?;
        assert!(matches!(&made, Done::Made(r) if r.number == 8), "{made:?}");
        assert_eq!(sent(&tool).len(), 1);
        Ok(())
    }

    #[test]
    fn a_tool_that_cannot_help_leaves_the_browser() -> Result<()> {
        let shop = Shop::new("git@github.com:mira/shop.git", "fix")?;
        let tool = shop.tool("gh", &[], vec![])?;
        let page = shop.look(gh(tool))?;
        assert_eq!(page.ready, Ready::Off("run auth login first".into()));
        assert_eq!(page.sign_in, "github.com");
        let order = order(shop.plan()?, page);
        assert!(create(&order, &NO).is_err());
        assert!(
            formed(&order)
                .0
                .starts_with("https://github.com/mira/shop/compare/main...fix?")
        );

        // Two tools that both know a host prove nothing.
        shop.git(&[
            "remote",
            "set-url",
            "origin",
            "git@git.example.com:mira/shop.git",
        ])?;
        let both = Tools {
            gh: Some(shop.tool("gh", &["git.example.com"], vec![])?),
            glab: Some(shop.tool("glab", &["git.example.com"], vec![])?),
        };
        assert_eq!(shop.look(both.clone())?.kind, None);

        // A link of the server is only a hint, and nothing is asked there because of it.
        let both = Tools {
            gh: Some(shop.tool("gh", &[], vec![])?),
            ..both
        };
        let mut ask = shop.ask(Tools { glab: None, ..both })?;
        ask.links = vec!["https://git.example.com/mira/shop/pull/new/fix".into()];
        let page = look(&ask, &NO)?;
        assert_eq!((page.kind, page.guess), (Some(Kind::GitHub), true));
        assert_eq!(page.ready, Ready::Off("run auth login first".into()));
        Ok(())
    }

    fn script(dir: &Path, kind: Kind, text: &str) -> Result<Api> {
        use std::os::unix::fs::PermissionsExt;
        let tool = dir.join("tool");
        fs::write(&tool, format!("#!/bin/sh\n{text}\n"))?;
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o700))?;
        Ok(Api {
            kind,
            tool,
            host: "git.example.com".into(),
            env: vec![],
            patience: 60,
        })
    }

    #[test]
    fn an_account_that_is_not_used_does_not_get_in_the_way() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let new = "case \"$*\" in *--active*) exit 0;; esac; echo expired >&2; exit 1";
        let old = "case \"$*\" in *--active*) echo 'unknown flag: --active' >&2; exit 1;; esac";
        for text in [new, old] {
            let api = script(dir.path(), Kind::GitHub, text)?;
            assert_eq!(api.signed_out(&NO)?, None);
        }
        // `glab` has no such option.
        let api = script(dir.path(), Kind::GitLab, old)?;
        assert_eq!(api.signed_out(&NO)?, None);
        let out = script(dir.path(), Kind::GitHub, "echo 'not signed in' >&2; exit 1")?;
        assert_eq!(out.signed_out(&NO)?.as_deref(), Some("not signed in"));
        Ok(())
    }

    /// `gh` can be renewing the sign-in, which is lost if it is killed then.
    #[test]
    fn a_tool_that_nobody_waits_for_ends_by_itself_and_few_can_hang() -> Result<()> {
        let wait = |done: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(20);
            while !done() {
                assert!(Instant::now() < end, "it never came");
                thread::sleep(Duration::from_millis(10));
            }
        };
        let dir = tempfile::tempdir()?;
        let at = |name: &str| dir.path().join(name);
        // It says what it was given only after it may go on.
        let here = dir.path().display();
        let text = format!(
            "echo $$ >> '{here}/began'\nfor i in $(seq 400); do [ -e '{here}/go' ] && break; sleep 0.05; done\n\
             for last; do :; done; cat \"$last\" >> '{here}/ended'; echo '{{}}'"
        );
        let api = script(dir.path(), Kind::GitHub, &text)?;
        let began = || {
            fs::read_to_string(at("began"))
                .unwrap_or_default()
                .lines()
                .count()
        };
        let body = serde_json::json!({ "title": "Kept" });
        for n in 1..=process::MOST {
            let stop = AtomicBool::new(false);
            thread::scope(|scope| {
                let job = scope.spawn(|| api.call("POST", "x", Some(&body), &stop));
                wait(&|| began() == n);
                stop.store(true, Ordering::Release);
                let error = job.join().unwrap().unwrap_err().to_string();
                assert_eq!(error, "Cancelled");
            });
        }
        let error = api.run(&[], None, 20, &NO).unwrap_err().to_string();
        assert!(error.contains("earlier questions"), "{error}");
        assert_eq!(began(), process::MOST);
        fs::write(at("go"), "")?;
        let all = r#"{"title":"Kept"}"#.repeat(process::MOST);
        wait(&|| fs::read_to_string(at("ended")).is_ok_and(|text| text == all));
        wait(&|| api.call("GET", "x", Some(&body), &NO).is_ok());
        process::quiet(&api.tool);
        Ok(())
    }

    #[test]
    fn a_slow_tool_is_not_killed_at_the_time_limit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ended = dir.path().join("ended");
        let text = format!("sleep 2; echo > '{}'", ended.display());
        let api = script(dir.path(), Kind::GitHub, &text)?;
        let error = api.run(&[], None, 1, &NO).unwrap_err().to_string();
        assert_eq!(error, "tool did not answer in time.");
        let end = Instant::now() + Duration::from_secs(20);
        while !ended.exists() {
            assert!(Instant::now() < end, "it was killed");
            thread::sleep(Duration::from_millis(20));
        }
        process::quiet(&api.tool);
        Ok(())
    }

    /// A tool can still run when initd quits, and then nobody removes what it was given.
    #[test]
    fn a_text_that_was_left_behind_is_removed_by_the_next_question() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = |name: &str, age: u64| {
            let made = tempfile::Builder::new().prefix(name).tempdir()?;
            fs::write(made.path().join("body.json"), "{}")?;
            let then = std::time::SystemTime::now() - Duration::from_secs(age);
            fs::File::open(made.path())?.set_modified(then)?;
            anyhow::Ok(made)
        };
        let (old, new) = (folder(FOLDER, 1300)?, folder(FOLDER, 1100)?);
        let other = folder("someone-", 1300)?;
        let body = json!({ "title": "Kept" });
        // Only the person may read it, and it is gone after the answer.
        let text = format!(
            "for last; do :; done; ls -ld \"${{last%/*}}\" > '{}/seen'; echo \"$last\"",
            dir.path().display()
        );
        let api = script(dir.path(), Kind::GitHub, &text)?;
        let (_, out, _) = api.run(&[], Some(&body), 20, &NO)?;
        let file = PathBuf::from(String::from_utf8(out)?.trim());
        assert!(file.ends_with("body.json") && !file.exists());
        assert!(fs::read_to_string(dir.path().join("seen"))?.starts_with("drwx------"));
        assert_eq!(
            [&old, &new, &other].map(|f| f.path().exists()),
            [false, true, true]
        );
        Ok(())
    }

    /// `glab` and `gh` take these from the terminal that initd was started in.
    #[test]
    fn no_token_or_server_of_the_terminal_reaches_a_tool() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let names = [
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
            "GH_HOST",
            "GITLAB_TOKEN",
            "GITLAB_ACCESS_TOKEN",
            "OAUTH_TOKEN",
            "GITLAB_API_HOST",
            "GITLAB_URI",
            "GITLAB_HOST",
            "GLAB_ENABLE_CI_AUTOLOGIN",
        ];
        let mut env: own_git::Env = names.map(|name| (name, "elsewhere".into())).into();
        env.push(("HTTPS_PROXY", "kept".into()));
        let api = Api {
            env,
            ..script(dir.path(), Kind::GitLab, "env")?
        };
        let (_, out, _) = api.run(&[], None, 20, &NO)?;
        let out = String::from_utf8(out)?;
        assert!(
            out.contains("HTTPS_PROXY=kept") && !out.contains("elsewhere"),
            "{out}"
        );
        Ok(())
    }
}
