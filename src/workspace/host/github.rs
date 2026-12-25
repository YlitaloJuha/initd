//! What GitHub says through `gh`, and what it needs to create a pull request.
use super::{Api, Order, Repo, Request, State, day, encoded, link, text};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

fn read(value: &Value) -> Result<Repo> {
    Ok(Repo {
        name: text(&value["full_name"]),
        id: value["id"].as_u64().unwrap_or_default(),
        web: link(&value["html_url"])?,
        default: text(&value["default_branch"]),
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
    Ok((read(&value)?, original))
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
    // `gh` would put something else in place of a plain `:branch` or `{owner}`.
    let head = encoded(&format!("{}:{branch}", owner(from)), "/");
    let path = format!(
        "repos/{}/pulls?state=all&per_page=50&head={head}",
        into.name
    );
    let found = api.call("GET", &path, None, stop)?;
    // Two forks of one owner can have the same branch name.
    let ours = |value: &&Value| {
        let name = value["head"]["repo"]["full_name"].as_str();
        name.is_some_and(|name| name.eq_ignore_ascii_case(&from.name))
            && value["head"]["ref"] == branch
    };
    let found = found.as_array().map(Vec::as_slice).unwrap_or_default();
    found.iter().filter(ours).map(request).collect()
}

pub(super) fn create(api: &Api, order: &Order, stop: &AtomicBool) -> Result<Request> {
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
        body["head"] = format!("{}:{}", owner(from), order.plan.name).into();
        // Without it GitHub does not find a fork that belongs to the same organization.
        body["head_repo"] = from.name.split('/').next_back().into();
        body["maintainer_can_modify"] = order.edits.into();
    }
    let path = format!("repos/{}/pulls", order.into.name);
    request(&api.call("POST", &path, Some(&body), stop)?)
}
