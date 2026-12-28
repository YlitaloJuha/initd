//! Isolate tests that share a process environment or a disposable disk.
use std::{io, process::Command};

/// A full-disk test changes the free space for every other test using this volume.
/// Hold the directory lock until the temporary directories have been removed.
#[cfg(target_os = "macos")]
pub(crate) fn lock_test_volume() -> anyhow::Result<(std::path::PathBuf, std::fs::File)> {
    let path = std::env::var_os("INITD_TEST_VOLUME")
        .ok_or_else(|| anyhow::anyhow!("Missing INITD_TEST_VOLUME"))?;
    let volume = std::fs::canonicalize(path)?;
    let lock = std::fs::File::open(&volume)?;
    fs2::FileExt::lock_exclusive(&lock)?;
    Ok((volume, lock))
}

/// Run the calling test by its harness name, even after it moves or is renamed.
pub(crate) fn this_test() -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--exact").arg(
        std::thread::current()
            .name()
            .expect("call from the test thread"),
    );
    Ok(command)
}

/// A successful exit alone includes a run with no matching test.
pub(crate) fn check(command: &mut Command) -> anyhow::Result<()> {
    let child = command
        .args(["--color", "never", "--format", "pretty"])
        .output()?;
    let report = String::from_utf8_lossy(&child.stdout);
    anyhow::ensure!(
        child.status.success()
            && report
                .lines()
                .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed;")),
        "Child test ended with {}\n{report}\n{}",
        child.status,
        String::from_utf8_lossy(&child.stderr)
    );
    Ok(())
}
