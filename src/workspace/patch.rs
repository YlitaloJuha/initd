//! Historical file changes are read from objects, independent of the working tree.
use crate::process;
use anyhow::{Context, Result, ensure};
use std::path::Path;

pub fn patch(root: &Path, id: &str, path: &str) -> Result<String> {
    ensure!(
        matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid commit ID"
    );
    ensure!(
        !path.contains(['\0', '\\'])
            && !matches!(path.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])
            && path.split('/').all(|s| !matches!(s, "" | "." | "..")),
        "Expected a repository-relative file path"
    );
    let git = process::locate("git").context("Git is missing")?;
    let bytes = process::output(
        process::command(&git)
            .current_dir(root)
            .env("LC_ALL", "C")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env_remove("GIT_LITERAL_PATHSPECS")
            .env_remove("GIT_ICASE_PATHSPECS")
            .args([
                "--no-optional-locks",
                "--no-replace-objects",
                "-c",
                "core.fsmonitor=false",
                "diff-tree",
                "--root",
                "--diff-merges=first-parent",
                "--no-commit-id",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--submodule=short",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--unified=3",
                "-r",
                "-p",
            ])
            .arg(format!("{id}^{{commit}}"))
            .arg("--")
            .args(super::file_pathspecs(Path::new(path))),
        8,
        2 * 1024 * 1024,
    )?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::fixture_git;
    use std::fs;

    #[test]
    fn rejects_revisions_and_non_file_paths() {
        let root = Path::new(".");
        for id in ["HEAD", "--all", &"1".repeat(39), &"z".repeat(64)] {
            assert_eq!(
                patch(root, id, "file").unwrap_err().to_string(),
                "Invalid commit ID",
                "{id:?}"
            );
        }
        for path in [
            "", ".", "/abs", "C:/abs", "../a", "a/../b", "a\\..\\b", "a\0b", "a/",
        ] {
            assert_eq!(
                patch(root, &"1".repeat(40), path).unwrap_err().to_string(),
                "Expected a repository-relative file path",
                "{path:?}"
            );
        }
    }

    #[test]
    fn root_binary_and_first_parent_file_diffs() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| fixture_git(root, args);
        run(&["init", "-q", "-b", "main"])?;
        fs::write(root.join("[x].txt"), "one\n")?;
        fs::write(root.join("x.txt"), "unrelated\n")?;
        fs::write(root.join("blob"), [0, 1, 2])?;
        run(&["add", "."])?;
        run(&["commit", "-qm", "root"])?;
        let first = run(&["rev-parse", "HEAD"])?;
        let added = patch(root, &first, "[x].txt")?;
        assert!(added.starts_with("diff --git a/[x].txt b/[x].txt"));
        assert!(added.contains("--- /dev/null") && added.contains("+one"));
        assert!(!added.contains("unrelated"));
        assert!(patch(root, &first, "blob")?.contains("Binary files"));

        run(&["switch", "-qc", "feature"])?;
        fs::write(root.join("[x].txt"), "two\n")?;
        run(&["mv", "x.txt", "renamed"])?;
        run(&["commit", "-qam", "edit"])?;
        run(&["switch", "-q", "main"])?;
        run(&["merge", "-q", "--no-ff", "-m", "merge", "feature"])?;
        let merge = run(&["rev-parse", "HEAD"])?;
        fs::write(root.join("[x].txt"), "dirty\n")?;
        let changed = patch(root, &merge, "[x].txt")?;
        assert!(changed.contains("@@") && changed.contains("-one\n+two"));
        assert!(!changed.contains("dirty"));
        assert!(patch(root, &merge, "x.txt")?.contains("+++ /dev/null"));
        assert!(patch(root, &merge, "renamed")?.contains("new file mode"));
        assert!(patch(root, &merge, "blob")?.is_empty());
        Ok(())
    }

    #[test]
    fn submodule_updates_show_both_commits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| fixture_git(root, args);
        run(&["init", "-q"])?;
        for c in ["1", "2"] {
            let link = format!("160000,{},lib", c.repeat(40));
            run(&["update-index", "--add", "--cacheinfo", &link])?;
            run(&["commit", "-qm", "bump"])?;
        }
        let changed = patch(root, &run(&["rev-parse", "HEAD"])?, "lib")?;
        for line in ["-Subproject commit 1111", "+Subproject commit 2222"] {
            assert!(changed.contains(line), "{changed:?}");
        }
        Ok(())
    }
}
