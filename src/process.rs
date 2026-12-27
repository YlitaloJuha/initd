//! CLI transport. Bounded lines and backpressure keep a chatty child from filling memory.
//! All work in this module runs off the UI thread.
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env,
    ffi::OsStr,
    fs,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};

pub fn locate(name: &str) -> Option<PathBuf> {
    locate_with(name, &env::var_os("PATH").unwrap_or_default())
}

/// Look in the folders of this PATH first.
pub(crate) fn locate_with(name: &str, path: &OsStr) -> Option<PathBuf> {
    let mut dirs: Vec<_> = env::split_paths(path).filter(|p| p.is_absolute()).collect();
    if let Some(base) = directories::BaseDirs::new() {
        dirs.push(base.home_dir().join(".local/bin"));
        #[cfg(windows)]
        {
            dirs.push(base.data_dir().join("npm"));
            dirs.push(base.data_local_dir().join("Microsoft/WinGet/Links"));
            // Start menu launches can inherit a PATH from before Codex was
            // installed. Use its stable launcher, never a pinned release path.
            if name == "codex" {
                dirs.push(base.data_local_dir().join("Programs/OpenAI/Codex/bin"));
            }
            // The same after an installation while initd runs.
            let programs = ["ProgramFiles", "ProgramFiles(x86)"];
            for programs in programs.iter().filter_map(env::var_os) {
                match name {
                    "gh" => dirs.push(PathBuf::from(programs).join("GitHub CLI")),
                    "glab" => dirs.push(PathBuf::from(programs).join("glab")),
                    _ => {}
                }
            }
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
        if executable(&file) {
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

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    meta.is_file()
}

#[cfg(any(windows, test))]
fn windows_package(dir: &Path, name: &str) -> Option<PathBuf> {
    let (scope, package) = match name {
        "codex" => ("@openai", "codex"),
        "claude" => ("@anthropic-ai", "claude-code"),
        _ => return None,
    };
    // WinGet can install just a .cmd shim in Links. Run the package's
    // native executable without going through a command interpreter.
    if name == "claude"
        && dir.file_name()?.eq_ignore_ascii_case("Links")
        && dir.join("claude.cmd").is_file()
    {
        let package = dir
            .parent()?
            .join("Packages/Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe/claude.exe");
        if package.is_file() {
            return Some(package);
        }
    }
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
    [root.join("bin").join(&binary), root.join(binary)]
        .into_iter()
        .find(|path| path.is_file())
}

pub fn command(exe: &Path) -> Command {
    build(exe, false)
}

/// A command that cannot reach the terminal initd was started from. A password
/// prompt fails there at once instead of waiting where nobody sees it.
pub(crate) fn detached(exe: &Path) -> Command {
    build(exe, true)
}

#[cfg_attr(windows, expect(unused_variables))]
fn build(exe: &Path, detached: bool) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if detached {
            // SAFETY: setsid is async-signal-safe and touches no memory. The new
            // session also starts the process group that Group stops.
            unsafe {
                cmd.pre_exec(|| match libc::setsid() {
                    -1 => Err(std::io::Error::last_os_error()),
                    _ => Ok(()),
                });
            }
        } else {
            cmd.process_group(0);
        }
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
        /// With `kill` the child ends when initd does.
        pub fn new(child: &Child, kill: bool) -> Result<Self> {
            // SAFETY: the job handle is owned until Drop and the child stays alive
            // through assignment. The only configured limit is kill-on-close.
            unsafe {
                let raw = CreateJobObjectW(null(), null());
                if raw.is_null() {
                    return Err(std::io::Error::last_os_error().into());
                }
                let job = Self(raw);
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                if kill {
                    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                }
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
/// How long a program may take. A test shares the machine with hundreds of others, so there only
/// what hangs reaches the limit. One that is about the limit itself has a short one.
pub(crate) fn at_most(seconds: u64) -> Duration {
    let seconds = match seconds {
        5.. if cfg!(test) => seconds.max(120),
        _ => seconds,
    };
    Duration::from_secs(seconds)
}
struct Group {
    child: Child,
    #[cfg(windows)]
    job: tree::Job,
}
impl Group {
    fn start(cmd: &mut Command) -> Result<Self> {
        Self::spawn(cmd.stdout(Stdio::piped()).stderr(Stdio::piped()))
    }
    fn spawn(cmd: &mut Command) -> Result<Self> {
        Self::begin(cmd, true)
    }
    #[cfg_attr(not(windows), expect(unused_variables))]
    fn begin(cmd: &mut Command, kill: bool) -> Result<Self> {
        let child = cmd
            .spawn()
            .with_context(|| format!("Starting {}", cmd.get_program().to_string_lossy()))?;
        #[cfg(windows)]
        let job = tree::Job::new(&child, kill).inspect_err(|_| unsafe {
            use std::os::windows::io::AsRawHandle;
            windows_sys::Win32::System::Threading::TerminateProcess(child.as_raw_handle(), 1);
        })?;
        Ok(Self {
            child,
            #[cfg(windows)]
            job,
        })
    }
    /// Ask everything in the group to end, as Ctrl+C does in a terminal.
    fn interrupt(&self) {
        #[cfg(unix)]
        // SAFETY: as in Drop.
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGINT);
        }
        #[cfg(windows)]
        self.job.stop();
    }
    fn alive(&self) -> bool {
        #[cfg(unix)]
        // SAFETY: signal 0 only checks that the group exists.
        return unsafe { libc::kill(-(self.child.id() as i32), 0) } == 0;
        #[cfg(windows)]
        false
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
// Setup needs the actual exit code (signed out versus a failed status
// check), and browser links before the login process exits. Never include
// this output in errors. It may contain a private sign-in link.
pub(crate) fn setup_output(
    cmd: &mut Command,
    seconds: u64,
    cancel: &std::sync::atomic::AtomicBool,
    code: Option<&Receiver<String>>,
    mut on_line: impl FnMut(&str),
) -> Result<std::process::Output> {
    let cancelled = || cancel.load(std::sync::atomic::Ordering::Acquire);
    ensure!(!cancelled(), "Cancelled");
    // Keep Claude's input open while it waits for the browser callback.
    let mut group = Group::start(cmd.stdin(if code.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    }))?;
    let (tx, rx) = mpsc::sync_channel(32);
    fn drain(
        mut stream: impl Read + Send + 'static,
        index: usize,
        tx: SyncSender<(usize, Vec<u8>)>,
    ) {
        thread::spawn(move || {
            let mut reader = BufReader::new(stream.by_ref().take(64 * 1024));
            loop {
                let mut line = Vec::new();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if tx.send((index, line)).is_err() => return,
                    _ => {}
                }
            }
            drop(tx);
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        });
    }
    drain(group.child.stdout.take().unwrap(), 0, tx.clone());
    drain(group.child.stderr.take().unwrap(), 1, tx);
    let deadline = Instant::now() + at_most(seconds);
    let mut streams = [Vec::new(), Vec::new()];
    let mut exited = None;
    let status = loop {
        ensure!(!cancelled(), "Cancelled");
        if let Some((status, until)) = exited {
            // A browser helper can inherit a pipe and keep writing long
            // after login succeeds. Allow a short final drain, then move on.
            if Instant::now() >= until {
                break status;
            }
        } else if let Some(status) = group.child.try_wait()? {
            exited = Some((status, Instant::now() + Duration::from_secs(1)));
        } else if Instant::now() >= deadline {
            bail!("Timed out. Try again.");
        } else if let Some(code) = code
            && let Ok(value) = code.try_recv()
            && let Some(mut stdin) = group.child.stdin.take()
        {
            // A stalled CLI must not block cancellation on a pipe write.
            thread::spawn(move || {
                let _ = writeln!(stdin, "{value}");
            });
        }
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok((index, bytes)) => {
                on_line(&String::from_utf8_lossy(&bytes));
                streams[index].extend(bytes);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if let Some((status, _)) = exited {
                    break status;
                }
                thread::sleep(Duration::from_millis(30));
            }
        }
    };
    let [stdout, stderr] = streams;
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

pub(crate) const TOO_LARGE: &str = "Response exceeds the size limit";

pub fn output(cmd: &mut Command, seconds: u64, limit: usize) -> Result<Vec<u8>> {
    read_output(
        cmd,
        seconds,
        limit,
        Stdio::null(),
        &std::sync::atomic::AtomicBool::new(false),
    )
}

pub(crate) fn read_output(
    cmd: &mut Command,
    seconds: u64,
    limit: usize,
    input: Stdio,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Vec<u8>> {
    let (status, out, err) = answer(cmd, seconds, limit, input, cancel)?;
    if !status.success() {
        bail!(
            "{} exited with {status} · {}",
            cmd.get_program().to_string_lossy(),
            String::from_utf8_lossy(&err).trim()
        )
    }
    Ok(out)
}

/// What a command printed and how it ended, also when it failed. Some tools explain an error in
/// the output that is for programs. It is complete or refused.
pub(crate) fn answer(
    cmd: &mut Command,
    seconds: u64,
    limit: usize,
    input: Stdio,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>)> {
    let group = Group::start(cmd.stdin(input))?;
    end(cmd, group, seconds, limit, cancel)
}

fn end(
    cmd: &Command,
    mut group: Group,
    seconds: u64,
    limit: usize,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>)> {
    let out = capture(group.child.stdout.take().unwrap(), limit);
    let err = capture(group.child.stderr.take().unwrap(), 4096);
    let start = Instant::now();
    loop {
        ensure!(
            !cancel.load(std::sync::atomic::Ordering::Acquire),
            "Cancelled"
        );
        if let Some(status) = group.child.try_wait()? {
            if !status.success() {
                let wait = Duration::from_millis(300);
                let err = err.recv_timeout(wait).unwrap_or_default();
                let out = out.recv_timeout(wait).unwrap_or_default();
                return Ok((status, out, err));
            }
            let bytes = out.recv_timeout(Duration::from_secs(2))?;
            ensure!(bytes.len() <= limit, TOO_LARGE);
            return Ok((status, bytes, vec![]));
        }
        ensure!(
            start.elapsed() < at_most(seconds),
            "Timed out running {}",
            cmd.get_program().to_string_lossy()
        );
        // Most Git commands take a few milliseconds and some run in a row.
        let wait = (start.elapsed() / 4).clamp(Duration::from_millis(1), Duration::from_millis(30));
        thread::sleep(wait);
    }
}

/// The programs that `let_finish` started, each with what it asks.
struct Running((PathBuf, String));
static RUNNING: Mutex<BTreeMap<(PathBuf, String), usize>> = Mutex::new(BTreeMap::new());
impl Running {
    fn start(program: &Path, about: &str) -> Result<Self> {
        let key = (program.to_owned(), about.to_owned());
        let mut all = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        let now = all.entry(key.clone()).or_default();
        if *now >= MOST {
            return Err(Busy(named(program)).into());
        }
        *now += 1;
        Ok(Self(key))
    }
    #[cfg(all(test, unix))]
    fn any(program: &Path) -> bool {
        let all = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        all.keys().any(|(running, _)| running == program)
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        let mut all = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(now) = all.get_mut(&self.0) {
            *now -= 1;
            if *now == 0 {
                all.remove(&self.0);
            }
        }
    }
}

/// Too many hang already, so this one was not started.
#[derive(Debug)]
pub(crate) struct Busy(String);
impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let name = &self.0;
        write!(
            f,
            "{name} still works on earlier questions. Try again later."
        )
    }
}
impl std::error::Error for Busy {}

fn named(program: &Path) -> String {
    let name = program.file_stem().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Wait until nothing of this program is left.
#[cfg(all(test, unix))]
pub(crate) fn quiet(program: &Path) {
    let end = Instant::now() + Duration::from_secs(20);
    while Running::any(program) {
        assert!(Instant::now() < end, "it still runs");
        thread::sleep(Duration::from_millis(10));
    }
}

/// How many `let_finish` starts at once with the same `about`, and how long each may take in seconds.
pub(crate) const MOST: usize = 5;
pub(crate) const HANGS: u64 = 600;

/// Like `answer`, for a program that can be renewing a sign-in. That is lost when the program is
/// killed. So nobody waits longer than `seconds`, but the program goes on, also after initd quits.
/// `keep` stays until it ends.
pub(crate) fn let_finish(
    mut cmd: Command,
    about: &str,
    seconds: u64,
    limit: usize,
    keep: impl Send + 'static,
    stop: &AtomicBool,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>)> {
    ensure!(!stop.load(Ordering::Acquire), "Cancelled");
    let program = Path::new(cmd.get_program());
    let (name, running) = (named(program), Running::start(program, about)?);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let answer = Group::begin(&mut cmd, false)
            .and_then(|group| end(&cmd, group, HANGS, limit, &AtomicBool::new(false)));
        drop((keep, running));
        let _ = tx.send(answer);
    });
    let until = Instant::now() + at_most(seconds);
    loop {
        match rx.recv_timeout(Duration::from_millis(10)) {
            Err(RecvTimeoutError::Timeout) => {
                ensure!(!stop.load(Ordering::Acquire), "Cancelled");
                ensure!(Instant::now() < until, "{name} did not answer in time.");
            }
            answer => return answer?,
        }
    }
}

/// Hands over what `read` makes of the output, piece by piece, until `take` has enough or the
/// command ends. Only then is there an exit code. Returning stops the command.
pub(crate) fn stream<T: Send + 'static>(
    cmd: &mut Command,
    input: Stdio,
    until: Instant,
    cancel: &std::sync::atomic::AtomicBool,
    read: impl FnMut(&mut dyn BufRead) -> Option<T> + Send + 'static,
    take: impl FnMut(T) -> bool,
) -> Result<Option<i32>> {
    follow(Group::start(cmd.stdin(input))?, until, cancel, read, take)
}

/// As `stream`, for a server that answers a few short questions on its input. It would leave
/// when its input closes, so that stays open until `take` has enough.
pub(crate) fn ask<T: Send + 'static>(
    cmd: &mut Command,
    questions: &[Value],
    until: Instant,
    cancel: &std::sync::atomic::AtomicBool,
    read: impl FnMut(&mut dyn BufRead) -> Option<T> + Send + 'static,
    take: impl FnMut(T) -> bool,
) -> Result<Option<i32>> {
    let mut group = Group::start(cmd.stdin(Stdio::piped()))?;
    let mut stdin = group.child.stdin.take().unwrap();
    let mut text = vec![];
    for question in questions {
        serde_json::to_writer(&mut text, question)?;
        text.push(b'\n');
    }
    // A pipe holds this much on every system, so a stalled CLI cannot block it.
    ensure!(text.len() < 4096, "Too much to ask");
    stdin.write_all(&text)?;
    let result = follow(group, until, cancel, read, take);
    drop(stdin);
    result
}

fn follow<T: Send + 'static>(
    mut group: Group,
    until: Instant,
    cancel: &std::sync::atomic::AtomicBool,
    mut read: impl FnMut(&mut dyn BufRead) -> Option<T> + Send + 'static,
    mut take: impl FnMut(T) -> bool,
) -> Result<Option<i32>> {
    let mut out = BufReader::new(group.child.stdout.take().unwrap());
    capture(group.child.stderr.take().unwrap(), 0);
    let (tx, rx) = mpsc::sync_channel(64);
    thread::spawn(move || while read(&mut out).is_some_and(|item| tx.send(item).is_ok()) {});
    loop {
        ensure!(
            !cancel.load(std::sync::atomic::Ordering::Acquire),
            "Cancelled"
        );
        ensure!(Instant::now() < until, "Timed out");
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(item) => {
                if !take(item) {
                    return Ok(None);
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(status) = group.child.try_wait()? {
                    // Nobody knows what one that was killed still had to say.
                    let code = status.code();
                    return code.context("It was killed before it was done.").map(Some);
                }
                thread::sleep(Duration::from_millis(2));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Run something that may take long, such as Git with its hooks, and return what it printed,
/// or the end of a very long report. Without an exit status it was stopped, by `cancel` or by the clock.
pub(crate) fn run(
    mut cmd: Command,
    seconds: u64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(Option<std::process::ExitStatus>, String)> {
    const KEEP: usize = 256 * 1024;
    let (mut output, input) = std::io::pipe()?;
    cmd.stdin(Stdio::null()).stdout(input.try_clone()?);
    let mut group = Group::spawn(cmd.stderr(input))?;
    // It holds the writing end of the pipe.
    drop(cmd);
    let (tx, rx) = mpsc::sync_channel(32);
    thread::spawn(move || {
        let mut part = [0; 16 * 1024];
        while let Ok(n @ 1..) = output.read(&mut part) {
            // A job left running can go on writing after nobody listens.
            let _ = tx.send(part[..n].to_vec());
        }
    });
    let mut text = Vec::new();
    let mut until = Instant::now() + Duration::from_secs(seconds);
    let (mut status, mut stopped, mut open) = (None, false, true);
    loop {
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(part) => text.extend(part),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                open = false;
                thread::sleep(Duration::from_millis(10));
            }
        }
        if text.len() > 2 * KEEP {
            text.drain(..text.len() - KEEP);
        }
        let now = Instant::now();
        if status.is_none()
            && let Some(exit) = group.child.try_wait()?
        {
            status = Some(exit);
            if !stopped {
                // A job left running can keep the pipe open.
                until = now + Duration::from_secs(1);
            }
        }
        let late = now >= until;
        if status.is_none()
            && !stopped
            && (late || cancel.load(std::sync::atomic::Ordering::Acquire))
        {
            stopped = true;
            group.interrupt();
            until = now + Duration::from_secs(10);
        } else if late || status.is_some() && if stopped { !group.alive() } else { !open } {
            break;
        }
    }
    if stopped {
        status = None;
    } else {
        // What a hook left running on purpose goes on, as after Git in a terminal.
        std::mem::forget(group);
    }
    Ok((status, String::from_utf8_lossy(&text).into_owned()))
}

/// Settings from the person's own shell, those that it has. An app opened from the desktop gets a
/// short PATH, where Git finds no hook tools or gpg from Homebrew and the like.
#[cfg(unix)]
pub(crate) fn shell_env(
    shell: &Path,
    names: &[&'static str],
) -> Vec<(&'static str, std::ffi::OsString)> {
    use std::os::unix::ffi::OsStringExt;
    // The person's shell only starts another one. With `set -u` in a startup file a name that is
    // not set would end it, and PATH would be lost. After `exec` nothing else there can fail
    // either. `env -0` would do, but macOS has it only since 12.3.
    let values = names.iter().map(|name| format!(" \"{name}=${{{name}-}}\""));
    let values: String = values.collect();
    let print = format!("exec /bin/sh -c 'printf \"%s\\0\" \"\" initd-env{values}'");
    let text = output(detached(shell).args(["-ilc", &print]), 10, 4 * 1024 * 1024);
    let text = text.unwrap_or_default();
    let all = text.split(|b| *b == 0).skip_while(|e| *e != b"initd-env");
    let all: Vec<_> = all.skip(1).collect();
    let value = |name: &str| {
        let mut values = all.iter().filter_map(|e| e.strip_prefix(name.as_bytes()));
        let value = values.find_map(|e| e.strip_prefix(b"="))?;
        (!value.is_empty()).then(|| std::ffi::OsString::from_vec(value.into()))
    };
    let found = names.iter().filter_map(|name| Some((*name, value(name)?)));
    found.collect()
}

pub(crate) const HIDDEN: &str = "Provider details hidden. Check sign-in and settings in Providers.";

// A provider failure can be saved with the conversation. Discard terminal
// controls, stack traces and payloads that might contain private headers.
pub(crate) fn failure_detail(raw: &str) -> String {
    let first = raw.trim().lines().next().unwrap_or_default();
    let lower = first.to_ascii_lowercase();
    if first.chars().any(|c| c.is_control() && c != '\t')
        || [
            "authorization",
            "bearer ",
            "api_key",
            "api-key",
            "apikey",
            "sk-",
            "cookie",
            "secret",
            "password",
            "token=",
            "token\"",
            "token'",
            "token:",
            "token ",
            "://",
            "-----begin",
            "[ede_diagnostic]",
        ]
        .iter()
        .any(|word| lower.contains(word))
    {
        return HIDDEN.into();
    }
    first.chars().take(500).collect()
}

#[derive(Debug)]
pub(crate) struct Closed(String);
impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Provider closed before finishing. {}", self.0)
    }
}
impl std::error::Error for Closed {}

pub struct Pipe {
    group: Group,
    input: Option<SyncSender<Value>>,
    lines: Receiver<Result<Option<Value>>>,
    errors: Receiver<Vec<u8>>,
}
// JavaScript can cut an emoji in half when it shortens text. The half that is
// left becomes a lone \uD83D, which JSON.stringify writes and serde rejects.
pub(crate) fn whole_escapes(mut text: &[u8]) -> Vec<u8> {
    let unit = |text: &[u8]| {
        let hex = text.strip_prefix(b"\\u")?.get(..4)?;
        u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
    };
    let mut out = Vec::with_capacity(text.len());
    while !text.is_empty() {
        let len = match (unit(text), text.get(6..).and_then(unit)) {
            (Some(0xd800..=0xdbff), Some(0xdc00..=0xdfff)) => 12,
            (Some(0xd800..=0xdfff), _) => {
                out.extend(b"\\ufffd");
                text = &text[6..];
                continue;
            }
            _ => text.len().min(1 + usize::from(text[0] == b'\\')),
        };
        out.extend(&text[..len]);
        text = &text[len..];
    }
    out
}

impl Pipe {
    pub fn spawn(cmd: &mut Command) -> Result<Self> {
        let mut group = Group::start(cmd.stdin(Stdio::piped()))?;
        let mut stdout = BufReader::new(group.child.stdout.take().unwrap());
        let errors = capture(group.child.stderr.take().unwrap(), 2048);
        let (tx, lines) = mpsc::sync_channel(32);
        // A CLI waiting on stdout can stop reading mid-image. Keep the
        // reader, cancellation and handshake clock independent of writes.
        let mut stdin = BufWriter::with_capacity(16 * 1024, group.child.stdin.take().unwrap());
        let (input, writes) = mpsc::sync_channel::<Value>(32);
        let failures = tx.clone();
        thread::spawn(move || {
            for value in writes {
                let result = (|| -> Result<()> {
                    serde_json::to_writer(&mut stdin, &value)?;
                    stdin.write_all(b"\n")?;
                    stdin.flush()?;
                    Ok(())
                })();
                if let Err(e) = result {
                    let _ = failures.send(Err(e.context("Writing to provider")));
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut line = vec![];
            const MAX: u64 = 16 * 1024 * 1024;
            loop {
                line.clear();
                match stdout.by_ref().take(MAX).read_until(b'\n', &mut line) {
                    Ok(0) => {
                        let _ = tx.send(Ok(None));
                        break;
                    }
                    Ok(len) if len as u64 == MAX => {
                        let _ = tx.send(Err(anyhow::anyhow!("Provider event exceeds 16 MiB")));
                        break;
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.into()));
                        break;
                    }
                    _ => {
                        // Some launchers print a banner. Once a JSON object
                        // begins, dropping it can lose a request or result.
                        let bytes = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&line);
                        if !bytes.trim_ascii_start().starts_with(b"{") {
                            continue;
                        }
                        match serde_json::from_slice(bytes).or_else(|e| {
                            serde_json::from_slice(&whole_escapes(bytes)).map_err(|_| e)
                        }) {
                            Ok(v) => {
                                if tx.send(Ok(Some(v))).is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(Err(anyhow::anyhow!(
                                    "Invalid JSON from the CLI at column {}",
                                    e.column()
                                )));
                                break;
                            }
                        }
                    }
                }
            }
        });
        Ok(Self {
            group,
            input: Some(input),
            lines,
            errors,
        })
    }
    pub fn send_owned(&mut self, value: Value) -> Result<()> {
        let input = self.input.as_ref().context("Closed provider")?;
        match input.try_send(value) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => bail!("Provider stopped reading requests"),
            Err(TrySendError::Disconnected(_)) => bail!("Provider closed its input"),
        }
    }
    pub fn poll(&self, wait: Duration) -> Result<Option<Value>> {
        match self.lines.recv_timeout(wait) {
            Ok(Ok(Some(v))) => Ok(Some(v)),
            Ok(Err(e)) => Err(e),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Ok(Ok(None)) | Err(RecvTimeoutError::Disconnected) => {
                let e = self
                    .errors
                    .recv_timeout(Duration::from_millis(100))
                    .unwrap_or_default();
                Err(Closed(failure_detail(&String::from_utf8_lossy(&e))).into())
            }
        }
    }
    pub fn next(&self, deadline: Option<Instant>, cancelled: impl Fn() -> bool) -> Result<Value> {
        loop {
            ensure!(!cancelled(), "Stopped");
            ensure!(
                deadline.is_none_or(|t| Instant::now() < t),
                "Timed out waiting for the CLI"
            );
            if let Some(v) = self.poll(Duration::from_millis(100))? {
                return Ok(v);
            }
        }
    }
    // Let the CLI record a native interruption before Group reaps all of
    // its children. A stalled CLI must never hold Stop indefinitely.
    pub fn interrupt(&mut self, request: Value, acknowledged: impl Fn(&Value) -> bool) {
        if self.send_owned(request).is_err() {
            return;
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            match self.poll(Duration::from_millis(30)) {
                Ok(Some(v)) if acknowledged(&v) => break,
                Err(_) => break,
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
#[derive(Clone, PartialEq, Eq)]
pub struct Fingerprint {
    pub target: PathBuf,
    pub len: u64,
    modified: std::time::SystemTime,
    package: Option<(u64, std::time::SystemTime)>,
}

pub fn fingerprint(exe: &Path) -> Option<Fingerprint> {
    let target = fs::canonicalize(exe).ok()?;
    let meta = fs::metadata(&target).ok()?;
    // Some releases leave the npm launcher untouched. Observe its package
    // as well, without parsing a manifest on every watcher tick.
    let package = target
        .ancestors()
        .take(5)
        .find(|p| p.ends_with("@openai/codex") || p.ends_with("@anthropic-ai/claude-code"))
        .and_then(|p| fs::metadata(p.join("package.json")).ok())
        .and_then(|m| Some((m.len(), m.modified().ok()?)));
    Some(Fingerprint {
        target,
        len: meta.len(),
        modified: meta.modified().ok()?,
        package,
    })
}

// Even a one-line local PS1 took 18–32 s on GitHub's Windows ARM64 image.
#[cfg(test)]
pub(crate) fn hosted_windows_arm64() -> bool {
    cfg!(all(windows, target_arch = "aarch64"))
        && env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        && env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_in_chat_are_short_and_leave_out_private_details() {
        assert_eq!(
            failure_detail(" Check your account\n    at cli.read()\n"),
            "Check your account"
        );
        assert_eq!(failure_detail(&"é".repeat(900)).chars().count(), 500);
        for line in [
            "request failed {\"token\":\"private\"}",
            "Authorization: Bearer private",
            "failed at https://private.test",
            "\u{1b}[3mprivate",
            "[ede_diagnostic] private",
        ] {
            assert!(!failure_detail(line).contains("private"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn setup_does_not_wait_for_a_browser_helper_to_close_its_pipes() -> Result<()> {
        let start = Instant::now();
        let out = setup_output(
            command(Path::new("/bin/sh")).args(["-c", "echo done; /bin/sleep 30 & exit 0"]),
            5,
            &std::sync::atomic::AtomicBool::new(false),
            None,
            |_| {},
        )?;
        assert!(out.status.success());
        assert_eq!(out.stdout, b"done\n");
        assert!(start.elapsed() < Duration::from_secs(25));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn detached_commands_have_no_terminal_and_can_use_the_path_of_the_shell() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let mut child = detached(Path::new("/bin/sleep")).arg("30").spawn()?;
        // SAFETY: only asks for the session of a child that is still running.
        let session = unsafe { libc::getsid(child.id() as i32) };
        child.kill()?;
        assert_eq!(session, child.id() as i32);
        child.wait()?;

        let temp = tempfile::tempdir()?;
        let shell = temp.path().join("shell");
        // A strict startup file, and one that fails at the end.
        let script = "#!/bin/sh\nset -eu\ntrap 'exit 3' EXIT\necho Welcome back\n\
            PATH=/tools:$PATH\nexport INITD_AGENT='/tmp/two words'\neval \"$2\"\n";
        fs::write(&shell, script)?;
        fs::set_permissions(&shell, fs::Permissions::from_mode(0o755))?;
        let found = shell_env(&shell, &["PATH", "INITD_NOT_SET", "INITD_AGENT"]);
        let [("PATH", path), ("INITD_AGENT", agent)] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!(agent, "/tmp/two words");
        assert_eq!(env::split_paths(path).next(), Some("/tools".into()));
        assert_eq!(
            env::split_paths(path).count(),
            1 + env::split_paths(&env::var_os("PATH").unwrap()).count()
        );
        assert!(shell_env(Path::new("/usr/bin/false"), &["PATH"]).is_empty());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_long_run_ends_without_the_jobs_it_leaves_behind() -> Result<()> {
        let start = Instant::now();
        let temp = tempfile::tempdir()?;
        let mut cmd = detached(Path::new("/bin/sh"));
        let script = "(sleep 2; echo > left) & echo out; echo error >&2; exit 3";
        cmd.current_dir(temp.path()).args(["-c", script]);
        let never = std::sync::atomic::AtomicBool::new(false);
        let (status, text) = run(cmd, 20, &never)?;
        assert_eq!((status.unwrap().code(), &*text), (Some(3), "out\nerror\n"));
        assert!(!temp.path().join("left").exists());
        while !temp.path().join("left").exists() {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "it was ended too"
            );
            thread::sleep(Duration::from_millis(20));
        }
        let mut cmd = detached(Path::new("/bin/sleep"));
        cmd.arg("30");
        assert!(run(cmd, 0, &never)?.0.is_none());
        assert!(start.elapsed() < Duration::from_secs(20));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn blocked_writer_does_not_block_the_deadline_or_shutdown() -> Result<()> {
        let mut pipe = Pipe::spawn(command(Path::new("/bin/sleep")).arg("30"))?;
        let start = Instant::now();
        pipe.send_owned(Value::String("x".repeat(4 * 1024 * 1024)))?;
        let e = pipe
            .next(Some(start + Duration::from_millis(75)), || false)
            .unwrap_err();
        assert!(e.to_string().contains("Timed out"));
        drop(pipe);
        assert!(start.elapsed() < Duration::from_secs(3));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_provider_that_stops_reading_fails_the_turn() -> Result<()> {
        let error = || -> Result<String> {
            let mut pipe = Pipe::spawn(
                command(Path::new("/bin/sh"))
                    .args(["-c", "exec <&-; echo '{}'; exec /bin/sleep 30"]),
            )?;
            let until = Some(Instant::now() + Duration::from_secs(10));
            pipe.next(until, || false)?; // its input is closed by now
            pipe.send_owned(Value::Null)?;
            Ok(pipe.next(until, || false).unwrap_err().to_string())
        };
        // A program that another test starts at the same moment can hold the
        // input open, and then nothing fails until that one ends.
        let mut e = error()?;
        for _ in 0..2 {
            if e.contains("Timed out") {
                e = error()?;
            }
        }
        assert!(e.contains("Writing to provider"), "{e}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn commands_left_running_end_with_the_cli_that_started_them() -> Result<()> {
        let (mut held, input) = std::io::pipe()?;
        let start = Instant::now();
        let script = "exec 3<&0; /bin/sleep 30 >/dev/null 2>&1 & echo started";
        let out = read_output(
            command(Path::new("/bin/sh")).args(["-c", script]),
            10,
            64,
            input.into(),
            &std::sync::atomic::AtomicBool::new(false),
        )?;
        assert_eq!(out, b"started\n");
        // The leftover command keeps the other end open for as long as it runs.
        held.read_to_end(&mut vec![])?;
        assert!(start.elapsed() < Duration::from_secs(20));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_command_read_as_it_goes_stops_when_there_is_enough_or_no_time() -> Result<()> {
        let stop = std::sync::atomic::AtomicBool::new(false);
        let run = |seconds, more: &dyn Fn() -> bool| {
            let mut pid = 0;
            let mut cmd = command(Path::new("/bin/sh"));
            cmd.args(["-c", "echo $$; exec /bin/sleep 30"]);
            let line = |out: &mut dyn BufRead| out.lines().next()?.ok()?.parse().ok();
            let until = Instant::now() + Duration::from_secs(seconds);
            let result = stream(&mut cmd, Stdio::null(), until, &stop, line, |n| {
                pid = n;
                more()
            });
            // SAFETY: signal 0 only asks whether the process exists.
            assert!(pid > 0 && unsafe { libc::kill(pid, 0) } != 0);
            result.map_err(|e| e.to_string())
        };
        let start = Instant::now();
        assert_eq!(run(20, &|| false), Ok(None));
        assert_eq!(run(3, &|| true), Err("Timed out".into()));
        let cancel = || {
            stop.store(true, std::sync::atomic::Ordering::Release);
            true
        };
        assert_eq!(run(20, &cancel), Err("Cancelled".into()));
        assert!(start.elapsed() < Duration::from_secs(20));
        // The system can kill it, and that is not its end.
        let ended = |script| {
            let mut cmd = command(Path::new("/bin/sh"));
            let until = Instant::now() + Duration::from_secs(20);
            let all = |out: &mut dyn BufRead| out.lines().next()?.ok();
            let never = std::sync::atomic::AtomicBool::new(false);
            let cmd = cmd.args(["-c", script]);
            stream(cmd, Stdio::null(), until, &never, all, |_| true).map_err(|e| e.to_string())
        };
        assert_eq!(ended("echo one; exit 3"), Ok(Some(3)));
        let killed = Err("It was killed before it was done.".into());
        assert_eq!(ended("echo one; kill -9 $$"), killed);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn output_is_complete_or_refused() -> Result<()> {
        let echo = |limit| output(command(Path::new("/bin/echo")).arg("12345"), 10, limit);
        assert_eq!(echo(6)?, b"12345\n");
        assert!(echo(5).unwrap_err().to_string().contains("size limit"));
        let e = output(command(Path::new("/bin/sleep")).arg("30"), 0, 6).unwrap_err();
        assert!(e.to_string().contains("Timed out"));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn provider_banners_are_skipped_and_broken_frames_stop_immediately() -> Result<()> {
        let pipe = Pipe::spawn(
            command(Path::new("/usr/bin/printf"))
                .arg("%s")
                .arg("CLI banner\r\n\u{feff}{\"id\": 9}\r\n  {private\n"),
        )?;
        assert_eq!(pipe.next(None, || false)?["id"], 9);
        let e = pipe.next(None, || false).unwrap_err().to_string();
        assert!(e.contains("Invalid JSON") && !e.contains("private"));
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    fn a_program_that_may_finish_outlives_its_job() -> Result<()> {
        let start = |kill| {
            let ping = locate("ping").unwrap();
            let mut cmd = command(&ping);
            cmd.args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null());
            let mut child = cmd.spawn()?;
            drop(tree::Job::new(&child, kill)?);
            thread::sleep(Duration::from_secs(1));
            let ended = child.try_wait()?.is_some();
            let _ = child.kill();
            anyhow::Ok(ended)
        };
        assert!(start(true)?);
        assert!(!start(false)?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn an_emoji_cut_in_half_does_not_stop_the_provider() -> Result<()> {
        // What JSON.stringify writes when Claude Code shortens text inside an emoji.
        let frame = r#"{"text":"cut \ud83d","whole":"\ud83d\ude00","path":"C:\\ud83d"}"#;
        let pipe = Pipe::spawn(command(Path::new("/usr/bin/printf")).args(["%s\n", frame]))?;
        assert_eq!(
            pipe.next(None, || false)?,
            serde_json::json!({"text":"cut \u{fffd}","whole":"\u{1f600}","path":"C:\\ud83d"})
        );
        Ok(())
    }
    #[test]
    fn windows_claude_package_launchers_need_no_shell() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let npm = temp.path().join("npm");
        let exe = npm.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe");
        fs::create_dir_all(exe.parent().unwrap())?;
        fs::write(&exe, "")?;
        assert_eq!(windows_package(&npm, "claude"), Some(exe));
        let links = temp.path().join("Links");
        let exe = temp
            .path()
            .join("Packages/Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe/claude.exe");
        fs::create_dir_all(exe.parent().unwrap())?;
        fs::create_dir(&links)?;
        fs::write(&exe, "")?;
        fs::write(links.join("claude.cmd"), "unused")?;
        assert_eq!(windows_package(&links, "claude"), Some(exe));
        Ok(())
    }
    #[test]
    fn unchanged_launcher_with_replaced_package_triggers_recheck() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("node_modules/@openai/codex");
        fs::create_dir_all(root.join("bin"))?;
        let launcher = root.join("bin/codex.js");
        fs::write(&launcher, "launcher")?;
        fs::write(root.join("package.json"), "v1")?;
        let first = fingerprint(&launcher).unwrap();
        fs::write(root.join("package.json"), "v2.1")?;
        let second = fingerprint(&launcher).unwrap();
        assert!(first != second);
        // A new release can be exactly as long as the old one.
        let file = fs::OpenOptions::new().write(true).open(&launcher)?;
        file.set_modified(std::time::UNIX_EPOCH)?;
        assert!(second != fingerprint(&launcher).unwrap());
        Ok(())
    }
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
