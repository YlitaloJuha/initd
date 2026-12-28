//! Append-only session and usage journals and the larger tool results they name.
use super::{Cursor, Store};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub(super) fn log_path(dir: &Path, id: &str) -> Result<PathBuf> {
    let uuid = uuid::Uuid::parse_str(id).context("Invalid session ID")?;
    ensure!(uuid.to_string() == id, "Invalid session ID");
    Ok(dir.join("history").join(format!("{id}.jsonl")))
}

/// Open the final path component itself, including on a retry after the
/// index was not published. Never truncate a linked copy of another file.
fn journal_file(path: &Path, options: &mut fs::OpenOptions) -> Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    ensure!(file.metadata()?.is_file(), "Invalid session log");
    Ok(file)
}

pub(super) fn read_log<T: serde::de::DeserializeOwned>(
    path: &Path,
    rows: &mut Vec<T>,
    cursor: Cursor,
) -> Result<()> {
    ensure!(rows.is_empty(), "Multiple history sources for one session");
    let f = journal_file(path, File::options().read(true))?;
    ensure!(
        f.metadata()?.len() >= cursor.bytes,
        "Truncated session history"
    );
    let mut reader = BufReader::new(f.take(cursor.bytes));
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        ensure!(buf.last() == Some(&b'\n'), "Incomplete history entry");
        rows.push(serde_json::from_slice(&buf)?);
    }
    ensure!(rows.len() == cursor.rows, "Unexpected history length");
    Ok(())
}

/// Add one row to a log, on a line of its own.
pub(super) fn push_row<T: Serialize>(log: &mut Vec<u8>, row: &T) -> Result<()> {
    serde_json::to_writer(&mut *log, row)?;
    log.push(b'\n');
    Ok(())
}

pub(super) fn append_log(path: &Path, rows: &[u8], committed: u64) -> Result<()> {
    let mut f = journal_file(
        path,
        File::options()
            .create(committed == 0)
            .truncate(false)
            .write(true),
    )?;
    ensure!(
        crate::workspace::replace::links(&f)? == 1,
        "Cannot append to a session log with multiple links: {}",
        path.display()
    );
    let len = f.metadata()?.len();
    ensure!(len >= committed, "Session history was truncated");
    // An interrupted save may leave an uncommitted tail. Never overwrite
    // bytes referenced by the last atomically published sessions.json.
    if len != committed {
        f.set_len(committed)?;
    }
    f.seek(SeekFrom::Start(committed))?;
    f.write_all(rows)?;
    f.sync_data()?;
    Ok(())
}

impl Store {
    pub fn tool_output(dir: &Path, key: &str) -> Result<String> {
        // Never interpret a transcript field as a user-supplied path.
        let path = log_path(dir, key)?.with_extension("tool.txt");
        ensure!(
            path.symlink_metadata()?.is_file(),
            "Invalid tool output file"
        );
        Ok(fs::read_to_string(path)?)
    }
}

pub(super) fn write_result(dir: &Path, path: &Path, text: &str) -> Result<()> {
    // A save that failed later on may have written this one already.
    if path.try_exists()? {
        ensure!(
            crate::workspace::replace::matches(path, text.as_bytes())?,
            "A pending tool result changed. Move {} aside and retry the save.",
            path.display()
        );
        return Ok(());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir.join("history"))?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)?;
    Ok(())
}
