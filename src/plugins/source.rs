//! Fetch the files of a plugin to list its parts before anyone installs it. Nothing from it runs.
use super::*;

/// The folder of the plugin inside `dir`, at the exact commit of the marketplace.
pub(super) fn fetch(
    name: &str,
    (url, path, commit): (&str, &str, &str),
    dir: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    ensure!(
        page(url).is_some() && !url.contains(['?', '#']),
        "Its source is not a public web address"
    );
    ensure!(
        [40, 64].contains(&commit.len()) && commit.chars().all(|c| c.is_ascii_hexdigit()),
        "The marketplace names no exact version"
    );
    let inside = within(path)?;
    // A plugin without a manifest is called after its folder.
    let root = dir.join(name);
    std::fs::create_dir(&root)?;
    let exe = process::locate("git").context("Git is missing")?;
    // Outside the files of the plugin, which could bring hooks of their own.
    let hooks = format!("core.hooksPath={}", dir.join("no-hooks").display());
    let settings = dir.join("no-settings");
    std::fs::write(&settings, "")?;
    let run = |args: &[&str]| -> Result<()> {
        let mut git = process::detached(&exe);
        git.current_dir(&root)
            .env("LC_ALL", "C")
            // The user's settings can add logins, other addresses and programs.
            .env("GIT_CONFIG_GLOBAL", &settings)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_LFS_SKIP_SMUDGE", "1")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env_remove("GIT_CONFIG_COUNT")
            .env_remove("GIT_CONFIG_PARAMETERS")
            .env_remove("GIT_NO_LAZY_FETCH");
        for setting in [
            hooks.as_str(),
            "core.fsmonitor=false",
            // A link could name a file outside this folder.
            "core.symlinks=false",
            "core.longPaths=true",
            "credential.helper=",
            "protocol.allow=never",
            "protocol.https.allow=always",
            "init.defaultBranch=main",
            "advice.detachedHead=false",
        ] {
            git.args(["-c", setting]);
        }
        process::read_output(
            git.args(args),
            60,
            64 * 1024,
            std::process::Stdio::null(),
            cancel,
        )
        .context("Could not read the files from its source")?;
        Ok(())
    };
    run(&["init", "-q", "--template="])?;
    if !path.is_empty() {
        let only = format!("/{}/", path.trim_matches('/').trim_start_matches("./"));
        run(&["sparse-checkout", "set", "--no-cone", &only])?;
    }
    run(&[
        "fetch",
        "-q",
        "--depth=1",
        "--filter=blob:none",
        "--no-tags",
        "--no-recurse-submodules",
        "--",
        url,
        commit,
    ])?;
    run(&["checkout", "-q", "--detach", "FETCH_HEAD"])?;
    let folder = root.join(inside);
    ensure!(folder.is_dir(), "The plugin is not in its source");
    Ok(folder)
}

/// A relative path that stays inside its folder.
pub(super) fn within(path: &str) -> Result<PathBuf> {
    use std::path::Component;
    let path = Path::new(path);
    ensure!(
        path.components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
            && !path.to_string_lossy().contains(['*', '?', '[', '\\', '\n']),
        "Invalid folder in the marketplace"
    );
    Ok(path
        .components()
        .filter(|part| matches!(part, Component::Normal(_)))
        .collect())
}
