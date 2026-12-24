//! Keep the computer from going to sleep by itself while agents work.
use super::*;

// An agent can fall silent for a moment, as before it reports on background work. A computer
// that nobody has touched for a while would go to sleep right then.
const GRACE: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(super) struct Awake {
    pub worked: Option<Instant>,
    on: bool,
    #[cfg(target_os = "macos")]
    child: Option<std::process::Child>,
}

impl Awake {
    pub fn set(&mut self, on: bool) {
        if self.on == on {
            return;
        }
        self.on = on;
        #[cfg(target_os = "macos")]
        if on {
            use std::process::Stdio;
            let mut cmd = crate::process::command(Path::new("/usr/bin/caffeinate"));
            // It watches this process, so a crash does not leave it behind.
            cmd.args(["-i", "-w", &std::process::id().to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            self.child = cmd.spawn().ok();
        } else if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Power::{
                ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            };
            let system = if on { ES_SYSTEM_REQUIRED } else { 0 };
            // SAFETY: takes flags only. They last until this thread sets others or ends.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | system) };
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.set(false);
    }
}

impl App {
    /// Whether any chat makes progress without the person.
    pub(super) fn agents_work(&self) -> bool {
        let queued = |i: usize| {
            self.dialog != Dialog::Closing
                && self.desk.sessions[i].continues()
                && !self.waiting_for_background(i)
        };
        self.all_jobs().any(Job::working) || (0..self.desk.sessions.len()).any(queued)
    }

    pub(super) fn stay_awake(&mut self) -> bool {
        if self.agents_work() {
            self.awake.worked = Some(Instant::now());
        }
        let recent = self.awake.worked.is_some_and(|t| t.elapsed() < GRACE);
        self.desk.appearance.keep_awake && recent
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn one_child_keeps_the_mac_awake_and_is_gone_afterwards() -> Result<()> {
        let command = format!("^/usr/bin/caffeinate -i -w {}$", std::process::id());
        let running = || -> Result<String> {
            let mut find = std::process::Command::new("/usr/bin/pgrep");
            let out = find.args(["-f", &command]).output()?;
            Ok(String::from_utf8(out.stdout)?.trim().to_owned())
        };
        let mut awake = Awake::default();
        awake.set(false);
        assert_eq!(running()?, "");
        awake.set(true);
        awake.set(true);
        let child = awake
            .child
            .as_ref()
            .context("not started")?
            .id()
            .to_string();
        let end = Instant::now() + Duration::from_secs(5);
        while running()? != child {
            ensure!(Instant::now() < end, "{:?}", running()?);
            thread::sleep(Duration::from_millis(5));
        }
        drop(awake);
        assert_eq!(running()?, "");
        Ok(())
    }
}
