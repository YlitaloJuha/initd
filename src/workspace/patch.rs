//! Historical file changes are read from objects, independent of the working tree.
use super::history;
use crate::process;
use anyhow::{Result, ensure};
use std::{ffi::OsString, path::Path};

const LIMIT: usize = 2 * 1024 * 1024;
const FORMAT: [&str; 9] = [
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--submodule=short",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--unified=3",
    "-p",
];

fn git(root: &Path, args: &[&str], files: &[OsString]) -> Result<Vec<u8>> {
    process::output(
        history::git(root)?
            .env_remove("GIT_LITERAL_PATHSPECS")
            .env_remove("GIT_ICASE_PATHSPECS")
            .args(args)
            .arg("--")
            .args(files),
        8,
        LIMIT,
    )
}

pub fn patch(root: &Path, id: &str, path: &str) -> Result<String> {
    ensure!(history::object_id(id), "Invalid commit ID");
    ensure!(
        !path.contains(['\0', '\\'])
            && !matches!(path.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])
            && path.split('/').all(|s| !matches!(s, "" | "." | "..")),
        "Expected a repository-relative file path"
    );
    let commit = format!("{id}^{{commit}}");
    let args = [
        &["diff-tree", "--root", "--diff-merges=first-parent"][..],
        &["--no-commit-id", "-r"],
        &FORMAT,
        &[&commit],
    ]
    .concat();
    let bytes = git(root, &args, &super::file_pathspecs(Path::new(path)))?;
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
