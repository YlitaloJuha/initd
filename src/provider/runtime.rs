//! A foreground result releases the session queue. Keep the same process
//! and its request IDs while native work still belongs to this conversation.
use super::*;
use std::sync::mpsc::Receiver;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub id: String,
    // Task IDs can be reused. A stale Stop must not cancel a later run.
    pub run: String,
    // A shell command rather than an agent. It may be a server that never ends.
    pub command: bool,
}

#[derive(Default, Debug)]
pub(crate) struct Report {
    pub name: String,
    pub text: String,
    // A terminal can complete after the foreground reply was checkpointed.
    pub step: Option<Box<StepUpdate>>,
    pub failed: bool,
    pub files: Vec<PathBuf>,
    pub locations: Vec<crate::locations::Location>,
}

pub(crate) struct Steer {
    pub turn: String,
    pub id: String,
    pub text: String,
}

pub(crate) enum Control {
    Steer(Steer),
    Submit(Box<Turn>, process::Fingerprint),
    Stop(Target),
}

pub(super) enum Input {
    Steer(Steer),
    Frame(Value),
    Tick,
    Submit(Box<Turn>),
    Stop(Target),
    End,
}

// Some providers announce that a task ended just before they start a
// separate notification turn. Only the gap between the two is bounded.
const SETTLE: Duration = Duration::from_secs(3);

pub(super) struct Runtime {
    #[cfg(any(windows, target_os = "macos"))]
    pub servers: Vec<(&'static str, crate::browser_tools::Host)>,
    commands: Receiver<Control>,
    waiting: Option<(Box<Turn>, process::Fingerprint)>,
    stop: Option<Target>,
    pub foreground: bool,
    pub reused: bool,
    quiet: Option<Instant>,
    notification: Option<Instant>,
}

impl Runtime {
    pub fn new(commands: Receiver<Control>) -> Self {
        Self {
            #[cfg(any(windows, target_os = "macos"))]
            servers: vec![],
            commands,
            waiting: None,
            stop: None,
            foreground: true,
            reused: false,
            quiet: None,
            notification: None,
        }
    }

    pub fn notification(&mut self) {
        self.quiet = None;
        self.notification = Some(Instant::now());
    }

    pub fn received_wake(&mut self) {
        self.notification = None;
    }

    pub fn detach(
        &mut self,
        events: &Events,
        requests: &mut Requests,
        keep: bool,
        result: Result<()>,
    ) -> Result<bool> {
        ensure!(!events.stopped(), "Stopped");
        if !keep {
            result?;
            return Ok(false);
        }
        self.foreground = false;
        self.quiet = None;
        requests.waiting_for_model(false);
        events.emit(Signal::Detached(result.err().map(|e| format!("{e:#}"))));
        Ok(true)
    }

    pub fn next(
        &mut self,
        pipe: &mut Pipe,
        requests: &mut Requests,
        events: &Events,
        live_tasks: bool,
        waking: bool,
    ) -> Result<Input> {
        loop {
            ensure!(!events.stopped(), "Stopped");
            if self.stop.is_none()
                && let Ok(command) = self.commands.try_recv()
            {
                match command {
                    Control::Steer(steer) => {
                        if self.foreground && !requests.pending() {
                            return Ok(Input::Steer(steer));
                        }
                        events.emit(Signal::SteerReceipt {
                            id: steer.id,
                            read: false,
                        });
                    }
                    Control::Stop(target) => self.stop = Some(target),
                    Control::Submit(turn, stamp) => {
                        ensure!(
                            !self.foreground && self.waiting.is_none(),
                            "This conversation is busy"
                        );
                        self.waiting = Some((turn, stamp));
                    }
                }
            }

            let idle = !self.foreground && !waking && !requests.pending();
            if idle && !live_tasks {
                self.quiet.get_or_insert_with(Instant::now);
            } else {
                self.quiet = None;
            }
            let submit = idle
                && self.notification.is_none_or(|t| t.elapsed() >= SETTLE)
                && self.waiting.is_some();
            // A buffered restart can invalidate Stop. A buffered wake or
            // approval can also take precedence over a queued user turn.
            if (submit || (self.stop.is_some() && live_tasks))
                && let Some(frame) = pipe.poll(Duration::ZERO)?
            {
                return Ok(Input::Frame(frame));
            }
            if let Some(target) = self.stop.take() {
                return Ok(Input::Stop(target));
            }
            if submit {
                let (turn, expected) = self.waiting.take().unwrap();
                if let Err(e) = validate(&turn, &expected) {
                    events.emit(Signal::Rejected(e.to_string()));
                    continue;
                }
                ensure!(!events.stopped(), "Stopped");
                events.emit(Signal::Submitting);
                self.foreground = true;
                self.reused = true;
                self.quiet = None;
                self.notification = None;
                requests.waiting_for_model(true);
                return Ok(Input::Submit(turn));
            }
            if self.quiet.is_some_and(|t| t.elapsed() >= SETTLE) && self.waiting.is_none() {
                return Ok(Input::End);
            }
            if idle {
                requests.waiting_for_model(false);
            }
            match requests.poll(pipe, events) {
                Ok(Some(v)) => return Ok(Input::Frame(v)),
                Ok(None) => return Ok(Input::Tick),
                Err(e)
                    if idle
                        && !live_tasks
                        && self.waiting.is_none()
                        && e.is::<process::Closed>() =>
                {
                    return Ok(Input::End);
                }
                Err(e) => return Err(e),
            }
        }
    }
}

fn validate(t: &Turn, expected: &process::Fingerprint) -> Result<()> {
    ensure!(t.resume.is_some(), "Cannot reuse this provider session");
    ensure!(
        crate::model::folders(&t.folders)? == t.folders,
        "Session folders changed"
    );
    ensure!(
        t.draft.images.iter().all(|p| p.is_file()),
        "A queued image is missing"
    );
    ensure!(
        process::fingerprint(&t.exe).as_ref() == Some(expected),
        "{} CLI changed. Check again in Providers before retrying.",
        t.provider.name()
    );
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn events_already_received_come_before_stop_and_the_next_prompt() -> Result<()> {
        let dir = tempfile::tempdir()?;
        // Far more than a pipe holds. Once it is all written, both events
        // have been read, though nobody has looked at them yet.
        let banner = "starting\n".repeat(50_000);
        std::fs::write(
            dir.path().join("events"),
            format!("{{\"n\":1}}\n{{\"n\":2}}\n{banner}"),
        )?;
        let mut cmd = process::command(Path::new("/bin/sh"));
        cmd.current_dir(dir.path());
        let mut pipe = Pipe::spawn(cmd.args(["-c", "cat events; : > written; cat"]))?;
        let deadline = Instant::now() + Duration::from_secs(120);
        while !dir.path().join("written").exists() {
            ensure!(Instant::now() < deadline, "not read");
            std::thread::sleep(Duration::from_millis(5));
        }

        let mut turn = crate::provider::tests::sample_turn(Provider::Codex);
        turn.exe = "/bin/sh".into();
        turn.folders = vec![crate::model::normalise(dir.path())?];
        let stamp = process::fingerprint(&turn.exe).unwrap();
        let target = Target {
            id: "agent".into(),
            run: "1".into(),
            command: false,
        };
        let (send, commands) = mpsc::channel();
        let mut runtime = Runtime::new(commands);
        runtime.foreground = false;
        let cancel = AtomicBool::new(false);
        let asked = std::cell::RefCell::new(vec![]);
        let ask = |signal| asked.borrow_mut().push(signal);
        let events = Events::new(&ask, &cancel);
        let mut requests = Requests::default();
        let mut next =
            |live, requests: &mut Requests| runtime.next(&mut pipe, requests, &events, live, live);

        // The provider may just have started a reply of its own.
        send.send(Control::Submit(Box::new(turn), stamp))?;
        assert!(matches!(next(false, &mut requests)?, Input::Frame(v) if v["n"] == 1));
        // Or a new run of the same agent, which this Stop never meant.
        send.send(Control::Stop(target.clone()))?;
        assert!(matches!(next(true, &mut requests)?, Input::Frame(v) if v["n"] == 2));
        assert!(matches!(next(true, &mut requests)?, Input::Stop(stopped) if stopped == target));
        // An open approval keeps the prompt waiting too.
        let approval = interaction::Request::approval("Approval".into());
        let key = ("agent", &json!(1));
        requests.ask(&events, key, approval, |_| Value::Null)?;
        assert!(matches!(next(false, &mut requests)?, Input::Tick));
        requests.withdraw(&events, "agent", None);
        assert!(matches!(next(false, &mut requests)?, Input::Submit(_)));
        Ok(())
    }
}
