//! An interruption must leave a durable receipt, even if the worker's temporary
//! directory is gone. Recovery reports state and never replays project writes.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Record {
    folder: usize,
    relative: PathBuf,
    before: Option<Stamp>,
    after: Option<Stamp>,
}

pub(super) fn prepare(review: &Review, pending: &Path) -> Result<()> {
    let parent = pending.parent().context("Missing journal directory")?;
    let staging = tempfile::tempdir_in(parent)?;
    let mut records = Vec::new();
    for (n, item) in review.changes.iter().enumerate() {
        let (folder, relative) = &item.key;
        let before = review.copies.manifest.get(&item.key).cloned();
        if let Some(expected) = &before {
            let backup = staging.path().join(format!("{n}.before"));
            let mut out = fs::File::create_new(&backup)?;
            io::copy(
                &mut fs::File::open(review.copies.base[*folder].join(relative))?,
                &mut out,
            )?;
            out.sync_all()?;
            ensure!(
                stamp(&backup)?.digest == expected.digest,
                "Baseline changed"
            );
        }
        records.push(Record {
            folder: *folder,
            relative: relative.clone(),
            before,
            after: item.after.clone(),
        });
    }
    let file = fs::File::create_new(staging.path().join("changes.json"))?;
    serde_json::to_writer_pretty(&file, &records)?;
    file.sync_all()?;
    // Windows refuses to rename a directory with an open child file.
    drop(file);
    #[cfg(unix)]
    fs::File::open(staging.path())?.sync_all()?;
    ensure!(
        !pending.try_exists()?,
        "Resolve the previous acceptance first"
    );
    fs::rename(staging.path(), pending)?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

pub(crate) fn check(journal: &Path, roots: &[PathBuf]) -> Result<()> {
    let pending = journal.with_extension("pending");
    if !pending.try_exists()? {
        return Ok(());
    }
    let records: Vec<Record> = serde_json::from_slice(&fs::read(pending.join("changes.json"))?)?;
    let mut counts = [0usize; 3];
    for record in &records {
        let root = roots
            .get(record.folder)
            .context("Review original workflow folder list")?;
        let status = if verify(root, &record.relative, record.before.as_ref()).is_ok() {
            0
        } else if verify(root, &record.relative, record.after.as_ref()).is_ok() {
            1
        } else {
            2
        };
        counts[status] += 1;
    }
    bail!(
        "Interrupted copy acceptance. {} original, {} applied, {} changed or unavailable. Inspect changes.json and numbered baselines in {} before moving that directory aside and restarting. No writes replayed.",
        counts[0],
        counts[1],
        counts[2],
        pending.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_acceptance_keeps_baselines_and_detects_later_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let journal = root.join("flow.json");
        let roots = [root.clone()];
        let originals = [root.join("a"), root.join("b")];
        for p in &originals {
            fs::write(p, "old")?;
        }
        let copy = WorkspaceCopy::scoped(&roots, &originals, || false)?;
        for p in ["a", "b"] {
            fs::write(copy.folders[0].join(p), "new")?;
        }
        let review = copy.review()?;
        let pending = journal.with_extension("pending");
        prepare(&review, &pending)?;
        drop(review);
        fs::write(&originals[0], "new")?;
        let state = || check(&journal, &roots).unwrap_err().to_string();
        assert!(state().contains("1 original, 1 applied"));
        fs::write(&originals[1], "new")?;
        assert!(state().contains("2 applied"));
        fs::write(&originals[0], "unrelated")?;
        assert!(state().contains("1 changed"));
        assert_eq!(fs::read_to_string(&originals[0])?, "unrelated");
        assert_eq!(fs::read_to_string(pending.join("0.before"))?, "old");
        Ok(())
    }
}
