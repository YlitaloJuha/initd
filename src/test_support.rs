//! Tests that need a process of their own for its environment or lifetime.
use std::{io, process::Command};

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
