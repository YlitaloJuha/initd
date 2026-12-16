//! CLI transport. Bounded lines and backpressure keep a chatty child from filling memory.
//! All work in this module runs off the UI thread.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    env, fs,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

pub fn locate(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect();
    if let Some(base) = directories::BaseDirs::new() {
        dirs.push(base.home_dir().join(".local/bin"));
        #[cfg(windows)]
        {
            dirs.push(base.data_dir().join("npm"));
            dirs.push(base.data_local_dir().join("Microsoft/WinGet/Links"));
        }
    }
    #[cfg(unix)]
    dirs.extend(
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/bin",
            "/Applications/Codex.app/Contents/Resources",
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS",
        ]
        .map(PathBuf::from),
    );
    for d in dirs {
        #[cfg(windows)]
        let file = d.join(format!("{name}.exe"));
        #[cfg(not(windows))]
        let file = d.join(name);
        if file.is_file() {
            return Some(file);
        }
        // Prefer the native binaries installed by npm. Never interpolate workspace
        // paths or model IDs into a batch script.
        #[cfg(windows)]
        if let Some(file) = windows_package(&d, name) {
            return Some(file);
        }
    }
    None
}

#[cfg(any(windows, test))]
fn windows_package(dir: &Path, name: &str) -> Option<PathBuf> {
    let (scope, package) = match name {
        "codex" => ("@openai", "codex"),
        "claude" => ("@anthropic-ai", "claude-code"),
        _ => return None,
    };
    let modules = dir.join("node_modules").join(scope);
    let root = modules.join(package);
    if !modules.is_dir() {
        return None;
    }
    let binary = format!("{name}.exe");
    for (arch, triple) in [("arm64", "aarch64"), ("x64", "x86_64")] {
        let platform = format!("{package}-win32-{arch}");
        for base in [
            root.join("node_modules").join(scope).join(&platform),
            modules.join(&platform),
            root.join("vendor")
                .join(format!("{triple}-pc-windows-msvc")),
        ] {
            if let Some(e) = walkdir::WalkDir::new(base)
                .max_depth(5)
                .into_iter()
                .flatten()
                .find(|e| {
                    e.file_type().is_file()
                        && e.file_name()
                            .eq_ignore_ascii_case(std::ffi::OsStr::new(&binary))
                })
            {
                return Some(e.path().into());
            }
        }
    }
    let direct = root.join(binary);
    direct.is_file().then_some(direct)
}

pub fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(windows)]
mod tree {
    use super::*;
    use std::{
        mem::{size_of, zeroed},
        os::windows::io::AsRawHandle,
        ptr::null,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::*,
    };
    pub struct Job(HANDLE);
    impl Job {
        pub fn new(child: &Child) -> Result<Self> {
            // SAFETY: the job handle is owned until Drop and the child stays alive
            // through assignment. The only configured limit is kill-on-close.
            unsafe {
                let raw = CreateJobObjectW(null(), null());
                if raw.is_null() {
                    return Err(std::io::Error::last_os_error().into());
                }
                let job = Self(raw);
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    raw,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) == 0
                    || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
                {
                    return Err(std::io::Error::last_os_error().into());
                }
                Ok(job)
            }
        }
        pub fn stop(&self) {
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }
    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
struct Group {
    child: Child,
    #[cfg(windows)]
    job: tree::Job,
}
impl Group {
    fn start(cmd: &mut Command) -> Result<Self> {
        let child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("Starting {}", cmd.get_program().to_string_lossy()))?;
        #[cfg(windows)]
        let job = tree::Job::new(&child).inspect_err(|_| unsafe {
            use std::os::windows::io::AsRawHandle;
            windows_sys::Win32::System::Threading::TerminateProcess(child.as_raw_handle(), 1);
        })?;
        Ok(Self {
            child,
            #[cfg(windows)]
            job,
        })
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: spawned with its own process group. This cannot signal initd's group.
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        #[cfg(windows)]
        self.job.stop();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn capture(mut input: impl Read + Send + 'static, limit: usize) -> Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = vec![];
        let _ = input
            .by_ref()
            .take((limit + 1) as u64)
            .read_to_end(&mut bytes);
        let _ = tx.send(bytes);
        let _ = std::io::copy(&mut input, &mut std::io::sink());
    });
    rx
}
pub fn output(cmd: &mut Command, seconds: u64, limit: usize) -> Result<Vec<u8>> {
    let mut group = Group::start(cmd.stdin(Stdio::null()))?;
    let out = capture(group.child.stdout.take().unwrap(), limit);
    let err = capture(group.child.stderr.take().unwrap(), 4096);
    let start = Instant::now();
    loop {
        if let Some(status) = group.child.try_wait()? {
            if !status.success() {
                let msg = err
                    .recv_timeout(Duration::from_millis(300))
                    .unwrap_or_default();
                bail!(
                    "{} exited with {status} · {}",
                    cmd.get_program().to_string_lossy(),
                    String::from_utf8_lossy(&msg).trim()
                )
            }
            let bytes = out.recv_timeout(Duration::from_secs(2))?;
            ensure!(bytes.len() <= limit, "Response exceeds the size limit");
            return Ok(bytes);
        }
        ensure!(
            start.elapsed() < Duration::from_secs(seconds),
            "Timed out running {}",
            cmd.get_program().to_string_lossy()
        );
        thread::sleep(Duration::from_millis(30));
    }
}

pub struct Pipe {
    group: Group,
    input: Option<BufWriter<ChildStdin>>,
    lines: Receiver<Result<Value>>,
    errors: Receiver<Vec<u8>>,
}
impl Pipe {
    pub fn spawn(cmd: &mut Command) -> Result<Self> {
        let mut group = Group::start(cmd.stdin(Stdio::piped()))?;
        let mut stdout = BufReader::new(group.child.stdout.take().unwrap());
        let errors = capture(group.child.stderr.take().unwrap(), 2048);
        // JSON serialisation produces many small writes. Flush once per
        // message while still streaming larger image payloads.
        let input = group
            .child
            .stdin
            .take()
            .map(|stdin| BufWriter::with_capacity(16 * 1024, stdin));
        let (tx, lines) = mpsc::sync_channel(32);
        thread::spawn(move || {
            let mut line = vec![];
            const MAX: u64 = 16 * 1024 * 1024;
            loop {
                line.clear();
                match stdout.by_ref().take(MAX).read_until(b'\n', &mut line) {
                    Ok(0) => break,
                    Ok(len) if len as u64 == MAX => {
                        let _ = tx.send(Err(anyhow::anyhow!("Provider event exceeds 16 MiB")));
                        break;
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.into()));
                        break;
                    }
                    _ => {
                        if let Ok(v) = serde_json::from_slice(&line)
                            && tx.send(Ok(v)).is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
        Ok(Self {
            group,
            input,
            lines,
            errors,
        })
    }
    pub fn send(&mut self, value: &Value) -> Result<()> {
        let input = self.input.as_mut().context("Closed provider")?;
        serde_json::to_writer(&mut *input, value)?;
        input.write_all(b"\n")?;
        input.flush()?;
        Ok(())
    }
    pub fn next(&self, deadline: Option<Instant>, cancelled: impl Fn() -> bool) -> Result<Value> {
        loop {
            ensure!(!cancelled(), "Stopped");
            ensure!(
                deadline.is_none_or(|t| Instant::now() < t),
                "Timed out waiting for the CLI"
            );
            match self.lines.recv_timeout(Duration::from_millis(100)) {
                Ok(v) => return v,
                Err(RecvTimeoutError::Disconnected) => {
                    let e = self
                        .errors
                        .recv_timeout(Duration::from_millis(100))
                        .unwrap_or_default();
                    bail!(
                        "Provider closed before finishing. {}",
                        String::from_utf8_lossy(&e).trim()
                    )
                }
                _ => {}
            }
        }
    }
    pub fn close(&mut self) {
        self.input.take();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(500)
            && matches!(self.group.child.try_wait(), Ok(None))
        {
            thread::sleep(Duration::from_millis(15));
        }
    }
}
pub fn fingerprint(exe: &Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = fs::metadata(exe).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_npm_prefers_arm64_and_ignores_shell_wrappers() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        fs::write(dir.join("codex.cmd"), "")?;
        assert!(windows_package(dir, "codex").is_none());
        for (name, rel) in [
            (
                "codex",
                "@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/codex/codex.exe",
            ),
            (
                "codex",
                "@openai/codex/vendor/aarch64-pc-windows-msvc/codex/codex.exe",
            ),
            (
                "codex",
                "@openai/codex-win32-arm64/vendor/aarch64-pc-windows-msvc/codex/codex.exe",
            ),
            (
                "claude",
                "@anthropic-ai/claude-code/node_modules/@anthropic-ai/claude-code-win32-arm64/claude.exe",
            ),
        ] {
            let file = dir.join("node_modules").join(rel);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(&file, "")?;
            assert_eq!(windows_package(dir, name), Some(file));
        }
        Ok(())
    }
}
