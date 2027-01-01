//! Native, per-user provider installers. Download and run are separate so a
//! partial transfer can never be piped straight into an interpreter.
use crate::{model::Provider, provider::cli};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const MAX_SCRIPT: u64 = 1024 * 1024;

fn script(windows: bool) -> &'static str {
    if windows { "install.ps1" } else { "install.sh" }
}

pub(super) fn commands(p: Provider, dir: &Path) -> Result<[Command; 2]> {
    let system = if cfg!(windows) {
        let root = PathBuf::from(std::env::var_os("SystemRoot").context("Missing Windows folder")?);
        ensure!(root.is_absolute(), "Invalid Windows folder");
        Some(root.join("System32"))
    } else {
        None
    };
    Ok(plan(p, dir, system.as_deref()))
}

pub(crate) fn source(p: Provider, windows: bool) -> &'static str {
    match (p, windows) {
        (Provider::Claude, false) => "https://claude.ai/install.sh",
        (Provider::Claude, true) => "https://claude.ai/install.ps1",
        (Provider::Codex, false) => "https://chatgpt.com/codex/install.sh",
        (Provider::Codex, true) => "https://chatgpt.com/codex/install.ps1",
    }
}

// Bootstrap hashes are reviewed release inputs. Never learn them at runtime.
pub(super) fn digest(p: Provider) -> &'static str {
    match (p, cfg!(windows)) {
        (Provider::Claude, false) => {
            "2c5506d110560bf618bbe88f678f2c2a0047c86a9c6585fc84976120b1de0b44"
        }
        (Provider::Claude, true) => {
            "cd17c6b555f761d60373659824bf805e1510538226e4c7028e19d7494937a333"
        }
        (Provider::Codex, false) => {
            "a1b306ce2341477eb7d1394055936020e2e1e2889ef02381b2265b57b37b991d"
        }
        (Provider::Codex, true) => {
            "08b58ff69e6c8be45fc35830dc15253d87e3e881c85300f69e512e3adf38a011"
        }
    }
}

pub(super) fn hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn plan(p: Provider, dir: &Path, system: Option<&Path>) -> [Command; 2] {
    let url = source(p, system.is_some());
    let curl = system.map_or_else(|| PathBuf::from("/usr/bin/curl"), |d| d.join("curl.exe"));
    let mut download = cli(&curl);
    download
        .current_dir(dir)
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "60",
            "--max-filesize",
        ])
        .arg(MAX_SCRIPT.to_string())
        .arg("--output")
        .arg(script(system.is_some()))
        .arg(url);

    let mut run = if let Some(system) = system {
        let shell = system.join("WindowsPowerShell/v1.0/powershell.exe");
        let mut cmd = cli(&shell);
        // A clean Windows PowerShell 5.1 session avoids PSReadLine shadowing
        // RuntimeInformation.OSArchitecture. Use the inbox tar for Codex.
        cmd.env_remove("PSModulePath").env("PATH", system).args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "RemoteSigned",
        ]);
        if p == Provider::Claude {
            // Avoid Windows PowerShell's interactive web parsing prompt.
            cmd.args(["-Command", r"$PSDefaultParameterValues['Invoke-WebRequest:UseBasicParsing'] = $true; & .\install.ps1"]);
        } else {
            cmd.args(["-File", r".\install.ps1"]);
        }
        cmd
    } else {
        let mut cmd = cli(Path::new(if p == Provider::Claude {
            "/bin/bash"
        } else {
            "/bin/sh"
        }));
        cmd.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env_remove("BASH_ENV")
            .env_remove("ENV")
            .arg("install.sh");
        cmd
    };
    run.current_dir(dir);
    if p == Provider::Codex {
        // Keep CODEX_HOME consistent with login and model discovery. Ignore
        // overrides for a pinned, relocated or daemon-only installation.
        run.env("CODEX_NON_INTERACTIVE", "1")
            .env_remove("CODEX_RELEASE")
            .env_remove("CODEX_INSTALL_DIR")
            .env_remove("CODEX_INSTALLER_USE_RELEASES_OPENAI_COM")
            .env_remove("CODEX_INSTALL_DAEMON_ONLY")
            .env_remove("CODEX_INSTALL_DEFER_SELECTION")
            .env_remove("CODEX_INSTALL_IF_LATEST")
            .env_remove("CODEX_INSTALL_IF_CURRENT")
            .env_remove("CODEX_UPDATE_FROM_RELEASE");
    }
    [download, run]
}

// Reject e.g. a proxy's sign-in page returned with HTTP 200. The installer
// itself comes from the vendor over HTTPS and verifies the binary it fetches.
pub(super) fn verify_download(p: Provider, dir: &Path, expected: &str) -> Result<()> {
    let path = dir.join(script(cfg!(windows)));
    let meta = path
        .symlink_metadata()
        .context("Installer download missing")?;
    ensure!(
        meta.is_file() && (1..=MAX_SCRIPT).contains(&meta.len()),
        "Invalid installer download"
    );
    let script = fs::read_to_string(path).context("Invalid installer text")?;
    let actual = hash(script.as_bytes());
    let script = script.trim_start_matches('\u{feff}').trim_start();
    ensure!(
        (!script.starts_with('<') || script.starts_with("<#"))
            && !script.contains('\0')
            && script.to_ascii_lowercase().contains(p.cli()),
        "Unexpected {} installer response. Check your connection and retry.",
        p.name()
    );
    ensure!(
        actual == expected,
        "The {} installer differs from this release’s approved version. Nothing ran. Update initd or choose Set up manually.",
        p.name()
    );
    Ok(())
}

// Launchers stay stable across upgrades. The installer's PATH changes only
// reach new login shells, so check the same locations that process::locate scans.
pub(super) fn installed(p: Provider) -> Result<PathBuf> {
    let base = directories::BaseDirs::new().context("Missing user folder")?;
    launcher(
        p,
        base.home_dir(),
        cfg!(windows).then(|| base.data_local_dir()),
    )
}

fn launcher(p: Provider, home: &Path, local: Option<&Path>) -> Result<PathBuf> {
    let path = match (p, local) {
        (Provider::Claude, Some(_)) => home.join(".local/bin/claude.exe"),
        (Provider::Codex, Some(data)) => data.join("Programs/OpenAI/Codex/bin/codex.exe"),
        (_, None) => home.join(".local/bin").join(p.cli()),
    };
    ensure!(
        path.is_file(),
        "Installer finished but {} was not found",
        path.display()
    );
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BOTH;
    use std::ffi::OsStr;

    #[test]
    fn both_platforms_use_vendor_urls_and_system_tools() {
        let dir = Path::new("working directory & 'quotes'");
        let system = Path::new("Windows/System32");
        for (p, url, shell) in [
            (Provider::Claude, "https://claude.ai/install", "/bin/bash"),
            (
                Provider::Codex,
                "https://chatgpt.com/codex/install",
                "/bin/sh",
            ),
        ] {
            for win in [false, true] {
                let [download, run] = plan(p, dir, win.then_some(system));
                for cmd in [&download, &run] {
                    assert_eq!(cmd.get_current_dir(), Some(dir));
                    assert!(
                        !cmd.get_args()
                            .any(|arg| arg.to_string_lossy().contains("working directory"))
                    );
                }
                let args: Vec<_> = download
                    .get_args()
                    .map(|arg| arg.to_str().unwrap())
                    .collect();
                assert_eq!(args[0], "-q");
                assert!(args.contains(&"--fail"));
                for flag in ["--proto", "--proto-redir"] {
                    assert!(args.windows(2).any(|w| w == [flag, "=https"]));
                }
                let env = |name| run.get_envs().find(|(key, _)| *key == name).unwrap().1;
                let ext = if win { "ps1" } else { "sh" };
                assert_eq!(args[args.len() - 2], format!("install.{ext}"));
                assert_eq!(args[args.len() - 1], format!("{url}.{ext}"));
                if win {
                    assert_eq!(download.get_program(), system.join("curl.exe"));
                    assert_eq!(
                        run.get_program(),
                        system.join("WindowsPowerShell/v1.0/powershell.exe")
                    );
                    assert_eq!(env("PATH"), Some(system.as_os_str()));
                    for flag in ["-NoProfile", "-NonInteractive"] {
                        assert!(run.get_args().any(|arg| arg == flag));
                    }
                    let last = run.get_args().last().unwrap().to_str().unwrap();
                    assert!(last.ends_with(r".\install.ps1"));
                    if p == Provider::Claude {
                        assert!(last.contains("Invoke-WebRequest:UseBasicParsing"));
                    }
                } else {
                    assert_eq!(download.get_program(), "/usr/bin/curl");
                    assert_eq!(run.get_program(), shell);
                    assert_eq!(run.get_args().collect::<Vec<_>>(), ["install.sh"]);
                    let path = env("PATH").unwrap().to_str().unwrap();
                    assert!(
                        path.split(':').all(|dir| {
                            ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].contains(&dir)
                        })
                    );
                    // Bash runs this file before the approved script.
                    assert_eq!(env("BASH_ENV"), None);
                }
                if p == Provider::Codex {
                    assert_eq!(env("CODEX_NON_INTERACTIVE"), Some(OsStr::new("1")));
                    for variable in [
                        "CODEX_INSTALL_DIR",
                        "CODEX_INSTALL_DAEMON_ONLY",
                        "CODEX_RELEASE",
                    ] {
                        assert_eq!(env(variable), None);
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_invalid_downloads_and_executes_only_local_test_scripts() -> Result<()> {
        let dir = tempfile::Builder::new()
            .prefix("setup & spaces ")
            .tempdir()?;
        let file = dir.path().join(script(cfg!(windows)));
        let huge = format!("# codex{}", " ".repeat(MAX_SCRIPT as usize));
        for (body, reason) in [
            (b"".as_slice(), "Invalid installer download"),
            (huge.as_bytes(), "Invalid installer download"),
            (b"# codex\xff", "Invalid installer text"),
            (b"\xef\xbb\xbf  <html>Codex</html>", "Unexpected"),
            (b"codex\0", "Unexpected"),
            (b"# Claude", "Unexpected"),
        ] {
            fs::write(&file, body)?;
            // Approve the body's own hash, so that alone cannot refuse it.
            let error = verify_download(Provider::Codex, dir.path(), &hash(body)).unwrap_err();
            assert!(error.to_string().contains(reason), "{error}");
        }
        for p in BOTH {
            let [_, mut run] = commands(p, dir.path())?;
            fs::write(&file, format!("echo {}-fixture", p.cli()))?;
            let error = verify_download(p, dir.path(), digest(p)).unwrap_err();
            assert!(error.to_string().contains("approved version"));
            let expected = hash(format!("echo {}-fixture", p.cli()).as_bytes());
            verify_download(p, dir.path(), &expected)?;
            let timeout = if crate::process::hosted_windows_arm64() {
                60
            } else {
                15
            };
            let out = crate::process::output(&mut run, timeout, 1024)?;
            assert_eq!(
                String::from_utf8(out)?.trim(),
                format!("{}-fixture", p.cli())
            );
        }
        Ok(())
    }

    #[test]
    fn rediscover_native_launchers_without_restarting() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let home = dir.path().join("Home Folder");
        let data = dir.path().join("Local AppData");
        for (p, local, path) in [
            (Provider::Claude, None, home.join(".local/bin/claude")),
            (Provider::Codex, None, home.join(".local/bin/codex")),
            (
                Provider::Claude,
                Some(data.as_path()),
                home.join(".local/bin/claude.exe"),
            ),
            (
                Provider::Codex,
                Some(data.as_path()),
                data.join("Programs/OpenAI/Codex/bin/codex.exe"),
            ),
        ] {
            assert!(launcher(p, &home, local).is_err());
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, "fixture")?;
            assert_eq!(launcher(p, &home, local)?, path);
        }
        Ok(())
    }
}
