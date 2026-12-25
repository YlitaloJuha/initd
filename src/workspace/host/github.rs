//! What GitHub says through `gh`, and what it needs to create a pull request.
use super::{Api, Order, Repo, Request, State, day, encoded, link, list, text};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

fn read(value: &Value) -> Result<Repo> {
    Ok(Repo {
        name: text(&value["full_name"]),
        id: value["id"].as_u64().unwrap_or_default(),
        web: link(&value["html_url"])?,
        default: text(&value["default_branch"]),
        twin: false,
    })
}

/// The repository and the one it is a fork of.
pub(super) fn repo(api: &Api, path: &str, stop: &AtomicBool) -> Result<(Repo, Option<Repo>)> {
    ensure!(
        path.split('/').count() == 2,
        "{path} is no repository on GitHub"
    );
    let value = api.call("GET", &format!("repos/{path}"), None, stop)?;
    let original = &value["parent"];
    let original = original.is_object().then(|| read(original)).transpose()?;
    let mut own = read(&value)?;
    own.twin = original.as_ref().is_some_and(|o| owner(o) == owner(&own));
    Ok((own, original))
}

fn request(value: &Value) -> Result<Request> {
    let open = value["state"] == "open";
    let merged = value["merged_at"].is_string();
    Ok(Request {
        number: value["number"].as_u64().unwrap_or_default(),
        title: text(&value["title"]),
        link: link(&value["html_url"])?,
        state: match () {
            () if merged => State::Merged,
            () if !open => State::Closed,
            () if value["draft"] == true => State::Draft,
            () => State::Open,
        },
        base: text(&value["base"]["ref"]),
        into: text(&value["base"]["repo"]["full_name"]),
        day: day(&value["closed_at"]),
        head: text(&value["head"]["sha"]),
    })
}

/// Two forks of one owner can have the same branch name.
fn ours(value: &Value, from: &Repo, branch: &str) -> bool {
    let name = value["head"]["repo"]["full_name"].as_str();
    name.is_some_and(|name| name.eq_ignore_ascii_case(&from.name)) && value["head"]["ref"] == branch
}

fn owner(repo: &Repo) -> &str {
    repo.name.split('/').next().unwrap_or_default()
}

pub(super) fn requests(
    api: &Api,
    into: &Repo,
    from: &Repo,
    branch: &str,
    stop: &AtomicBool,
) -> Result<Vec<Request>> {
    let ours = |value: &&Value| ours(value, from, branch);
    let path = format!("repos/{}/pulls?state=all", into.name);
    if !from.twin {
        // `gh` would put something else in place of a plain `:branch` or `{owner}`.
        let head = encoded(&format!("{}:{branch}", owner(from)), "/");
        let found = api.call(
            "GET",
            &format!("{path}&per_page=50&head={head}"),
            None,
            stop,
        )?;
        return list(&found)?.iter().filter(ours).map(request).collect();
    }
    // GitHub would look in the original, so go through the newest ones.
    const PAGES: usize = 3;
    for page in 1..=PAGES {
        let path = format!("{path}&per_page=100&page={page}");
        let found = api.call("GET", &path, None, stop)?;
        let found = list(&found)?;
        let ours: Vec<_> = found.iter().filter(ours).collect();
        if !ours.is_empty() || found.len() < 100 {
            return ours.into_iter().map(request).collect();
        }
    }
    Ok(vec![])
}

/// The new pull request, and whether it is from the branch and commit of the plan.
pub(super) fn create(api: &Api, order: &Order, stop: &AtomicBool) -> Result<(Request, bool)> {
    let from = &order.page.repo;
    let fork = order.into.name != from.name;
    let mut body = json!({
        "title": order.title.trim(),
        "body": order.text,
        "head": order.plan.name,
        "base": order.base.trim(),
        "draft": order.draft,
    });
    if fork {
        if from.twin {
            body["head_repo"] = from.name.as_str().into();
        } else {
            body["head"] = format!("{}:{}", owner(from), order.plan.name).into();
        }
        body["maintainer_can_modify"] = order.edits.into();
    }
    let path = format!("repos/{}/pulls", order.into.name);
    let made = api.call("POST", &path, Some(&body), stop)?;
    let plan = &order.plan;
    let right = ours(&made, from, &plan.name) && made["head"]["sha"] == plan.head.as_str();
    Ok((request(&made)?, right))
}
