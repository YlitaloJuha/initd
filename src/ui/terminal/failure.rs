//! Collect terminal output between per-shell command markers. Never infer a
//! failure from error-looking text, or collect keystrokes or shell history.
use super::*;
use std::collections::VecDeque;

const LIMIT: usize = 64 * 1024;
const MAX_CHARS: usize = 12_000;

#[derive(Default)]
pub(super) struct Tracker {
    pub tag: String,
    current: Option<Output>,
    pub failure: Option<Failure>,
    /// Where this shell has shown a prompt. The current folder is last.
    pub folders: Vec<PathBuf>,
}
struct Output {
    command: String,
    bytes: VecDeque<u8>,
    truncated: bool,
}

pub(super) struct Failure {
    pub code: i32,
    pub command: String,
    pub report: String,
}

impl Tracker {
    pub fn new() -> Self {
        Self {
            tag: uuid::Uuid::new_v4().simple().to_string(),
            ..Default::default()
        }
    }

    pub fn marker(&mut self, params: &[&[u8]]) {
        let [b"1337", b"initd", tag, kind, value] = params else {
            return;
        };
        if *tag != self.tag.as_bytes() {
            return;
        }
        let Ok(value) = std::str::from_utf8(value) else {
            return;
        };
        let text = || value.replace("%3B", ";").replace("%25", "%");
        match *kind {
            b"folder" => {
                let folder = PathBuf::from(text());
                self.folders.retain(|f| *f != folder);
                if self.folders.len() == 20 {
                    self.folders.remove(0);
                }
                self.folders.push(folder);
            }
            b"begin" => {
                self.failure = None;
                self.current = None;
                let command = text();
                if !command.trim().is_empty()
                    && command.chars().count() <= 2048
                    && !command.contains(char::is_control)
                {
                    self.current = Some(Output {
                        command,
                        bytes: VecDeque::new(),
                        truncated: false,
                    });
                }
            }
            b"end" => {
                let Some(mut out) = self.current.take() else {
                    return;
                };
                let Ok(code) = value.parse::<i32>() else {
                    return;
                };
                if code == 0 {
                    return;
                }
                // Replay only this command's output into a separate screen.
                // The terminal's scroll position and earlier prompts are irrelevant.
                let mut parser = vt100::Parser::new(160, 160, 0);
                parser.process(out.bytes.make_contiguous());
                let content = parser.screen().contents();
                let mut text = content.trim_end();
                let truncated = out.truncated
                    || parser.screen().cursor_position().0 == 159
                    || text.chars().count() > MAX_CHARS;
                if let Some((i, _)) = text.char_indices().rev().nth(MAX_CHARS - 1) {
                    text = &text[i..];
                }
                let command = out.command;
                let status = if truncated {
                    " · last part of output"
                } else {
                    ""
                };
                let log = if text.is_empty() { "(no output)" } else { text };
                let report = format!(
                    "Terminal · Exit {code}{status}\n    $ {command}\n    {}",
                    log.replace('\n', "\n    ")
                );
                self.failure = Some(Failure {
                    code,
                    command,
                    report,
                });
            }
            _ => {}
        }
    }

    fn extend(&mut self, chunk: &[u8]) {
        if let Some(out) = &mut self.current {
            out.bytes.extend(chunk);
            if out.bytes.len() > LIMIT {
                out.bytes.drain(..out.bytes.len() - LIMIT);
                out.truncated = true;
            }
        }
    }
}

// Both hooks use BEL as the OSC terminator. Process each boundary separately
// even if a single PTY read contains several complete commands.
pub(super) fn feed(parser: &mut vt100::Parser<Replies>, bytes: &[u8]) {
    parser.callbacks_mut().generation += 1;
    for chunk in bytes.split_inclusive(|&b| b == 7) {
        parser.callbacks_mut().tracker.extend(chunk);
        parser.process(chunk);
    }
}

#[cfg(unix)]
pub(super) fn configure(cmd: &mut CommandBuilder, tag: &str) -> Result<Option<tempfile::TempDir>> {
    if !cmd.get_shell().ends_with("/zsh") {
        return Ok(None);
    }
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()?;
    std::fs::write(
        dir.path().join(".zshenv"),
        include_str!("hooks.zsh").replace("__TAG__", tag),
    )?;
    cmd.env_remove("INITD_ORIGINAL_ZDOTDIR");
    if let Some(original) = cmd.get_env("ZDOTDIR").map(ToOwned::to_owned) {
        cmd.env("INITD_ORIGINAL_ZDOTDIR", original);
    }
    cmd.env("ZDOTDIR", dir.path());
    Ok(Some(dir))
}
#[cfg(windows)]
pub(super) fn configure(cmd: &mut CommandBuilder, tag: &str) {
    cmd.args(["-NoExit", "-Command"]);
    cmd.arg(include_str!("hooks.ps1").replace("__TAG__", tag));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parser() -> vt100::Parser<Replies> {
        let (tx, _) = mpsc::sync_channel(4);
        vt100::Parser::new_with_callbacks(24, 80, 0, Replies::new(tx))
    }

    #[test]
    fn only_a_failed_command_from_this_shell_is_offered() {
        let mut p = parser();
        let marker = format!("\x1b]1337;initd;{}", p.callbacks().tracker.tag);
        let bytes = format!(
            "previous\r\n{marker};begin;echo %25%3B false\x07\x1b[31mvirhe ä\x1b[0m\r\n{marker};end;2\x07next prompt"
        );
        for byte in bytes.as_bytes() {
            feed(&mut p, &[*byte]);
        }
        let failure = p.callbacks().tracker.failure.as_ref().unwrap();
        assert_eq!(
            failure.report,
            "Terminal · Exit 2\n    $ echo %; false\n    virhe ä"
        );
        assert!(!p.screen().contents().contains("initd"));
        for event in [
            format!("{marker};begin;true\x07warning: error\r\n{marker};end;0\x07"),
            format!("\x1b]1337;initd;foreign;begin;echo\x07{marker};end;1\x07"),
            format!("{marker};begin;\x07secret\r\n{marker};end;1\x07"),
        ] {
            feed(&mut p, event.as_bytes());
            assert!(p.callbacks().tracker.failure.is_none());
        }
    }

    #[test]
    fn long_output_is_bounded_and_marked() {
        let mut p = parser();
        let marker = format!("\x1b]1337;initd;{}", p.callbacks().tracker.tag);
        feed(&mut p, format!("{marker};begin;build\x07").as_bytes());
        for _ in 0..10 {
            feed(&mut p, &[b'x'; 8192]);
        }
        assert!(p.callbacks().tracker.current.as_ref().unwrap().bytes.len() <= LIMIT);
        feed(
            &mut p,
            format!("last line\r\n{marker};end;10\x07").as_bytes(),
        );
        let report = &p.callbacks().tracker.failure.as_ref().unwrap().report;
        assert!(report.contains("last part") && report.ends_with("last line"));
        let (_, log) = report.split_once("    $ build").unwrap();
        assert_eq!(log.replace("\n    ", "\n").len(), 1 + MAX_CHARS);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn interactive_zsh_preserves_startup_files_and_captures_exit_status() -> Result<()> {
        let mut p = parser();
        let home = tempfile::tempdir()?;
        let config = tempfile::tempdir()?;
        std::fs::write(
            config.path().join(".zshenv"),
            "export INITD_TEST=profile-loaded\n",
        )?;
        std::fs::write(config.path().join(".zshrc"), "PS1='test-shell> '\n")?;
        let mut cmd = CommandBuilder::new_default_prog();
        cmd.env_clear();
        cmd.env("SHELL", "/bin/zsh");
        cmd.env("PATH", "/usr/bin:/bin");
        cmd.env("TERM", "xterm-256color");
        cmd.env("HOME", home.path());
        cmd.env("ZDOTDIR", config.path());
        let folder = home.path().join("a; 100%3B");
        std::fs::create_dir(&folder)?;
        cmd.cwd(&folder);
        let _dir = configure(&mut cmd, &p.callbacks().tracker.tag)?.unwrap();
        let pair = portable_pty::native_pty_system().openpty(PtySize {
            rows: 24,
            cols: 80,
            ..Default::default()
        })?;
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let mut child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut chunk = [0; 1024];
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 || tx.send(chunk[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let result = (|| -> Result<()> {
            let mut sent = false;
            let deadline = std::time::Instant::now() + Duration::from_secs(8);
            while p.callbacks().tracker.failure.is_none() {
                let chunk = rx
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .with_context(|| format!("No result from zsh: {}", p.screen().contents()))?;
                feed(&mut p, &chunk);
                if !sent && p.screen().contents().contains("test-shell>") {
                    writer.write_all(b"echo $INITD_TEST; (exit 17)\r")?;
                    sent = true;
                }
            }
            Ok(())
        })();
        let _ = child.kill();
        let _ = child.wait();
        result?;
        assert_eq!(
            p.callbacks().tracker.failure.as_ref().unwrap().report,
            "Terminal · Exit 17\n    $ echo $INITD_TEST; (exit 17)\n    profile-loaded"
        );
        assert_eq!(
            p.callbacks().tracker.folders,
            [crate::model::normalise(&folder)?]
        );
        Ok(())
    }
}
