//! What GitLab says through `glab`, and what it needs to create a merge request.
use super::{Api, Order, Repo, Request, State, day, encoded, link, text};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

fn read(value: &Value) -> Result<Repo> {
    Ok(Repo {
        name: text(&value["path_with_namespace"]),
        id: value["id"].as_u64().context("The host gave no project")?,
        web: link(&value["web_url"])?,
        default: text(&value["default_branch"]),
    })
}

/// The project and the one it is a fork of.
pub(super) fn repo(api: &Api, path: &str, stop: &AtomicBool) -> Result<(Repo, Option<Repo>)> {
    // Groups can be inside groups. The whole path is one word in the address.
    let path = path.replace('/', "%2F");
    let value = api.call("GET", &format!("projects/{path}"), None, stop)?;
    let original = &value["forked_from_project"];
    let original = original.is_object().then(|| read(original)).transpose()?;
    Ok((read(&value)?, original))
}

fn request(value: &Value, into: &Repo) -> Result<Request> {
    Ok(Request {
        number: value["iid"].as_u64().unwrap_or_default(),
        title: text(&value["title"]),
        link: link(&value["web_url"])?,
        state: match value["state"].as_str() {
            Some("merged") => State::Merged,
            Some("closed") => State::Closed,
            _ if value["draft"] == true => State::Draft,
            _ => State::Open,
        },
        base: text(&value["target_branch"]),
        into: into.name.clone(),
        day: [&value["merged_at"], &value["closed_at"]]
            .into_iter()
            .map(day)
            .find(|day| !day.is_empty())
            .unwrap_or_default(),
        head: text(&value["sha"]),
    })
}

pub(super) fn requests(
    api: &Api,
    into: &Repo,
    from: &Repo,
    branch: &str,
    stop: &AtomicBool,
) -> Result<Vec<Request>> {
    let branch = encoded(branch, "");
    let path = format!(
        "projects/{}/merge_requests?scope=all&state=all&per_page=50&source_branch={branch}",
        into.id
    );
    let found = api.call("GET", &path, None, stop)?;
    let found = found.as_array().map(Vec::as_slice).unwrap_or_default();
    let ours = found.iter().filter(|v| v["source_project_id"] == from.id);
    ours.map(|value| request(value, into)).collect()
}

pub(super) fn create(api: &Api, order: &Order, stop: &AtomicBool) -> Result<Request> {
    let title = order.title.trim();
    // GitLab knows a draft by its title.
    let title = if order.draft && !title.starts_with("Draft:") {
        format!("Draft: {title}")
    } else {
        title.into()
    };
    let body = json!({
        "title": title,
        "description": order.text,
        "source_branch": order.plan.name,
        "target_branch": order.base.trim(),
        "target_project_id": order.into.id,
    });
    let path = format!("projects/{}/merge_requests", order.page.repo.id);
    request(&api.call("POST", &path, Some(&body), stop)?, &order.into)
}
