use super::*;
use crate::model::BOTH;
use std::{
    env::consts::EXE_SUFFIX,
    fs,
    process::Command,
    sync::{OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

pub(crate) fn fixture() -> Result<TempDir> {
    // Keep only the bytes between tests so even the compiler's scratch
    // directory is cleaned up. Each installation gets a fresh login store.
    static BINARY: OnceLock<Vec<u8>> = OnceLock::new();
    let name = format!("fixture{EXE_SUFFIX}");
    let bytes = BINARY.get_or_init(|| {
        let build = tempfile::tempdir().unwrap();
        let path = build.path().join(&name);
        let status = Command::new("rustc")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["--edition=2024", "scripts/fixtures/provider-setup.rs", "-o"])
            .arg(&path)
            .status()
            .expect("compile the setup fixture");
        assert!(status.success());
        fs::read(path).unwrap()
    });
    let dir = tempfile::Builder::new()
        .prefix("setup & user's test ")
        .tempdir()?;
    let path = dir.path().join(name);
    fs::write(&path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir)
}

fn installed(root: &Path, p: Provider) -> Result<PathBuf> {
    let exe = root.join(format!("{}{EXE_SUFFIX}", p.cli()));
    fs::copy(root.join(format!("fixture{EXE_SUFFIX}")), &exe)?;
    Ok(exe)
}

fn connect(root: &Path, p: Provider, install: bool, cancel: &AtomicBool) -> Result<Installation> {
    let env = Environment {
        fixture: Some(root.into()),
    };
    env.connect(p, install, cancel, mpsc::channel().1, |_| {})
}

pub(crate) fn calls(root: &Path, p: Provider) -> Result<String> {
    let log = fs::read_to_string(root.join("calls"))?;
    let prefix = format!("{} ", p.cli());
    Ok(log
        .lines()
        .map(|line| line.strip_prefix(&prefix).unwrap())
        .collect::<Vec<_>>()
        .join(" "))
}

#[test]
fn sign_in_alone_never_installs_or_replaces_a_working_login() -> Result<()> {
    for p in BOTH {
        let dir = fixture()?;
        let root = dir.path();
        let cancel = AtomicBool::new(false);
        let error = connect(root, p, false, &cancel).err().expect("missing CLI");
        assert!(error.to_string().contains("missing"));
        assert!(!root.join("calls").exists());
        installed(root, p)?;
        fs::write(root.join("signed-in"), "")?;
        let info = connect(root, p, false, &cancel)?;
        assert!(info.signed_in);
        assert_eq!(info.models[0].id, format!("fixture-{}", p.cli()));
        assert_eq!(calls(root, p)?, "version status models");
    }
    Ok(())
}

#[test]
fn retries_resume_at_the_installed_cli_and_never_treat_an_error_as_sign_out() -> Result<()> {
    for p in BOTH {
        let dir = fixture()?;
        let root = dir.path();
        let cancel = AtomicBool::new(false);
        fs::write(root.join("approve"), "")?;
        // Keep the installed executable and any completed login across retries.
        for (marker, expected, message) in [
            ("fail-download", "download", "Could not download"),
            ("unapproved", "download", "approved version. Nothing ran"),
            ("fail-install", "download install", "installer failed"),
            ("fail-version", "download install version", "version"),
            ("bad-status", "version status", "verify"),
            ("fail-status", "version status", "verify"),
            ("fail-login", "version status login", "Sign-in"),
            ("refuse-login", "version status login status", "signed out"),
            (
                "fail-models",
                "version status login status models",
                "model list",
            ),
        ] {
            fs::write(root.join("calls"), "")?;
            fs::write(root.join(marker), "")?;
            let error = connect(root, p, true, &cancel).err().expect(marker);
            assert_eq!(calls(root, p)?, expected, "{p:?} {marker}");
            assert!(error.to_string().contains(message), "{marker}: {error}");
            assert!(!format!("{error:#}").contains("fixture-private"));
            fs::remove_file(root.join(marker))?;
        }
        fs::write(root.join("calls"), "")?;
        let info = connect(root, p, false, &cancel)?;
        assert_eq!(calls(root, p)?, "version status models");
        assert!(info.signed_in && !info.models.is_empty());
    }
    Ok(())
}

#[test]
fn a_cli_replaced_during_setup_is_not_used_until_checked_again() -> Result<()> {
    let p = Provider::Codex;
    for (signed_in, action, expected) in [
        (false, "version", "version"),
        (false, "status", "version status"),
        (false, "login", "version status login"),
        (true, "status", "version status"),
        (true, "models", "version status models"),
    ] {
        let dir = fixture()?;
        let root = dir.path();
        installed(root, p)?;
        fs::write(root.join("approve"), "")?;
        if signed_in {
            fs::write(root.join("signed-in"), "")?;
        }
        fs::write(root.join(format!("update-{action}")), "")?;
        let error = connect(root, p, false, &AtomicBool::new(false))
            .err()
            .expect("replaced CLI");
        assert!(error.to_string().contains("changed during setup"));
        assert_eq!(calls(root, p)?, expected);
    }
    Ok(())
}

#[test]
fn inspection_stops_at_the_command_that_replaces_the_cli() -> Result<()> {
    let p = Provider::Codex;
    for (action, expected) in [
        ("status", "version status"),
        ("version", "version"),
        ("models", "version status models"),
    ] {
        // A fresh installation for each check. In particular, never rename
        // over another copy of a recently running Windows executable.
        let dir = fixture()?;
        let root = dir.path();
        let exe = installed(root, p)?;
        fs::write(root.join("signed-in"), "")?;
        fs::write(root.join(format!("update-{action}")), "")?;
        let result = super::super::inspect(p, exe.clone());
        assert_eq!(calls(root, p)?, expected, "updated during {action}");
        assert_eq!(
            exe.metadata()?.len(),
            root.join("previous").metadata()?.len() + 1
        );
        let error = result.err().expect("replaced CLI");
        assert!(error.to_string().contains("changed during the check"));
    }
    Ok(())
}

#[test]
fn a_failed_check_says_what_went_wrong_without_private_output() -> Result<()> {
    for p in BOTH {
        let dir = fixture()?;
        let root = dir.path();
        let exe = installed(root, p)?;
        fs::write(root.join("signed-in"), "")?;
        fs::write(root.join("bad-status"), "")?;
        let info = super::super::inspect(p, exe.clone())?;
        assert!(!info.signed_in && info.version == "1.2.3");
        assert!(info.notice.contains("Could not verify"));
        fs::remove_file(root.join("bad-status"))?;
        fs::write(root.join("fail-models"), "")?;
        let info = super::super::inspect(p, exe)?;
        assert!(info.signed_in && info.models.is_empty());
        assert!(info.notice.contains("Model list unavailable"));
        assert!(!info.notice.contains("fixture-private"));
    }
    Ok(())
}

#[test]
fn cancellation_interrupts_running_installers_and_model_discovery() -> Result<()> {
    for (p, action) in [(Provider::Claude, "install"), (Provider::Codex, "models")] {
        let dir = fixture()?;
        let root = dir.path();
        let cancel = AtomicBool::new(false);
        fs::write(root.join("signed-in"), "")?;
        fs::write(root.join(format!("hang-{action}")), "")?;
        thread::scope(|scope| {
            let run = scope.spawn(|| connect(root, p, true, &cancel));
            let until = Instant::now() + Duration::from_secs(120);
            // Wait for the process itself, not just the preceding progress event.
            let started = format!("{} {action}\n", p.cli());
            while !fs::read_to_string(root.join("calls")).is_ok_and(|s| s.ends_with(&started)) {
                assert!(
                    Instant::now() < until && !run.is_finished(),
                    "{action} did not start"
                );
                thread::sleep(Duration::from_millis(10));
            }
            let stop = Instant::now();
            cancel.store(true, Ordering::Release);
            let error = run.join().unwrap().err().expect("cancelled");
            assert!(matches!(
                error.root_cause().to_string().as_str(),
                "Cancelled" | "Stopped"
            ));
            assert!(
                stop.elapsed() < Duration::from_secs(25),
                "stuck in {action}"
            );
        });
        assert_eq!(
            calls(root, p)?,
            if action == "install" {
                "download install"
            } else {
                "download install version status models"
            }
        );
    }
    Ok(())
}
