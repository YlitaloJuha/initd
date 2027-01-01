//! Each tab owns its PTY. Only an explicit Add to chat puts output in a draft,
//! and only a click with the shortcut key follows a link.
mod failure;
mod find;
mod links;
mod toolbar;
use super::*;
use egui::{Align2, Event, FontId, Id, Rect, Sense, Vec2, vec2};
use portable_pty::{CommandBuilder, PtySize};
use std::{
    io::{Read, Write},
    sync::{Arc, Mutex, mpsc::SyncSender},
};
use toolbar::Action;

/// Rows kept above the screen.
const HISTORY: usize = 2000;

type Cell = (u16, u16);
type Selection = (Cell, Cell);
type Screen = Arc<Mutex<vt100::Parser<Replies>>>;

#[cfg(windows)]
const SHELL: &str = "PowerShell";
#[cfg(unix)]
const SHELL: &str = "Shell";

/// A saved command. It runs in place of the shell, so its tab knows how it ended.
#[derive(Clone)]
pub(super) struct Job {
    pub title: String,
    pub command: String,
    /// The path in INITD_SOURCE.
    pub source: PathBuf,
    /// Whether it sets up a new worktree, which the chat reports.
    pub setup: bool,
}

pub(super) struct Terminal {
    cwd: PathBuf,
    pub(super) job: Option<Job>,
    shell: Option<Shell>,
    selection: Option<Selection>,
    selected: String,
    copied_until: f64,
    /// On show under the pointer. It stays the same while the button is down.
    link: Option<links::Link>,
    find: Option<find::Find>,
    paste: Option<String>,
    wheel: f32,
    notice: String,
}

struct Shell {
    screen: Screen,
    input: SyncSender<Vec<u8>>,
    resize: SyncSender<PtySize>,
    finished: Receiver<Reply<String>>,
    size: PtySize,
    exit: Option<Reply<String>>,
}

// ConPTY asks the host for its cursor position during startup. Answer only
// terminal status queries. In particular, do not implement OSC 52 clipboard I/O.
struct Replies {
    input: SyncSender<Vec<u8>>,
    tracker: failure::Tracker,
    generation: u64,
    /// Full rows from before the panel got wider. Their text may have gone on.
    cut: Vec<String>,
}

impl Replies {
    fn new(input: SyncSender<Vec<u8>>) -> Self {
        Self {
            input,
            tracker: failure::Tracker::new(),
            generation: 0,
            cut: vec![],
        }
    }
}
impl vt100::Callbacks for Replies {
    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        self.tracker.marker(params);
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        let reply = match (first, command, params) {
            (None, 'n', [[6]]) => {
                let (r, c) = screen.cursor_position();
                format!("\x1b[{};{}R", r + 1, c + 1)
            }
            (None, 'c', [[0]]) => "\x1b[?1;2c".into(),
            _ => return,
        };
        let _ = self.input.try_send(reply.into_bytes());
    }
}

impl Shell {
    fn start(ctx: &Context, cwd: PathBuf, size: PtySize, job: Option<Job>) -> Self {
        let (input, keys) = mpsc::sync_channel(128);
        let (resize, sizes) = mpsc::sync_channel(1);
        let (done, finished) = mpsc::channel();
        let screen = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            size.rows,
            size.cols,
            HISTORY,
            Replies::new(input.clone()),
        )));
        let output = screen.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = run(&ctx, &cwd, size, job, keys, sizes, output);
            let _ = done.send(result.map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        Self {
            screen,
            input,
            resize,
            finished,
            size,
            exit: None,
        }
    }

    fn resize(&mut self, size: PtySize) {
        if self.exit.is_none() && size != self.size && self.resize.try_send(size).is_ok() {
            self.size = size;
        }
    }
}

// The default Unix program is the user's login shell ($SHELL or the account
// database). With a controlling terminal and no commands it starts interactively.
#[cfg(unix)]
fn login_shell(line: Option<&str>) -> CommandBuilder {
    let mut command = CommandBuilder::new_default_prog();
    if let Some(line) = line {
        // Interactive, because that is where many people set up their tools.
        let shell = if cfg!(test) {
            "/bin/sh".into()
        } else {
            command.get_shell()
        };
        command = CommandBuilder::new(shell);
        command.args(["-ilc", line]);
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("TERM_PROGRAM", "initd");
    command.env_remove("TERM_SESSION_ID");
    command
}

// Use independent reader and writer threads. Waiting for the shell or closing
// a PTY while its output pipe is full can otherwise block the window thread.
fn run(
    ctx: &Context,
    cwd: &Path,
    size: PtySize,
    job: Option<Job>,
    input: Receiver<Vec<u8>>,
    sizes: Receiver<PtySize>,
    screen: Screen,
) -> Result<String> {
    ensure!(cwd.is_dir(), "Working folder is unavailable");
    let pair = portable_pty::native_pty_system().openpty(size)?;
    let mut reader = pair.master.try_clone_reader()?;
    let mut writer = pair.master.take_writer()?;
    let display = screen.clone();
    let repaint = ctx.clone();
    if let Some(job) = &job {
        let mut screen = screen.lock().unwrap();
        screen.process(format!("$ {}\r\n", job.command).as_bytes());
        screen.callbacks_mut().tracker.begin(job.command.clone());
    }
    let reading = thread::spawn(move || {
        let mut bytes = [0; 8192];
        while let Ok(n) = reader.read(&mut bytes) {
            if n == 0 {
                break;
            }
            failure::feed(&mut display.lock().unwrap(), &bytes[..n]);
            repaint.request_repaint();
        }
    });
    thread::spawn(move || {
        while let Ok(bytes) = input.recv() {
            if writer.write_all(&bytes).is_err() {
                break;
            }
        }
    });
    #[cfg(windows)]
    let mut command = {
        let windows = std::env::var_os("SystemRoot").context("Missing Windows folder")?;
        let exe = PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let mut command = CommandBuilder::new(exe);
        command.args(["-NoLogo", "-NoProfile"]);
        if let Some(job) = &job {
            let code = "if (-not $?) { if ($LASTEXITCODE) { exit $LASTEXITCODE }; exit 1 }";
            command.args(["-Command", &format!("{}\n{code}", job.command)]);
        }
        command
    };
    #[cfg(unix)]
    let mut command = login_shell(job.as_ref().map(|job| job.command.as_str()));
    let _hooks;
    if let Some(job) = &job {
        command.env("INITD_SOURCE", &job.source);
    } else {
        let tag = screen.lock().unwrap().callbacks().tracker.tag.clone();
        _hooks = failure::configure(&mut command, &tag);
    }
    command.cwd(cwd);
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
        // A GUI launch can still inherit "ignore Ctrl+C" from a process
        // group. Restore normal delivery before PowerShell inherits it too.
        // SAFETY: a null handler changes only the process flag. No function
        // pointer is registered or removed.
        unsafe { SetConsoleCtrlHandler(None, 0) };
    }
    let mut child = pair.slave.spawn_command(command)?;
    drop(pair.slave);
    #[cfg(windows)]
    let _job = own_tree(child.as_ref()).inspect_err(|_| {
        let _ = child.kill();
    })?;
    let result = loop {
        match child.try_wait() {
            Ok(Some(exit)) if job.is_none() => {
                return Ok(format!("{SHELL} exited ({})", exit.exit_code()));
            }
            Ok(Some(exit)) => {
                // The last of the output can still be on its way.
                let until = Instant::now() + Duration::from_millis(500);
                while !reading.is_finished() && Instant::now() < until {
                    thread::sleep(Duration::from_millis(10));
                }
                let code = exit.exit_code();
                let mut screen = screen.lock().unwrap();
                screen.callbacks_mut().tracker.end(code.cast_signed());
                match exit.signal() {
                    _ if exit.success() => return Ok("Finished".into()),
                    Some(signal) => bail!("Stopped · {signal}"),
                    None => bail!("Exit {code}"),
                }
            }
            Ok(None) => {}
            Err(error) => break Err(error.into()),
        }
        match sizes.recv_timeout(Duration::from_millis(100)) {
            Ok(next) => {
                set_size(&mut screen.lock().unwrap(), next.rows, next.cols);
                if let Err(error) = pair.master.resize(next) {
                    break Err(error);
                }
                ctx.request_repaint();
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(String::new()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    #[cfg(unix)]
    hang_up(child.as_mut(), pair.master.as_ref());
    result
}

// vt100 forgets which rows wrapped. Where the panel gets wider, note the ones
// that no longer reach its edge.
fn set_size(parser: &mut vt100::Parser<Replies>, rows: u16, cols: u16) {
    let screen = parser.screen_mut();
    let back = screen.scrollback();
    screen.set_scrollback(0);
    if cols < screen.size().1 {
        trim_wide(screen, cols);
    }
    let old = screen.size();
    let mut full = vec![];
    for r in (0..old.0).filter(|_| cols > old.1) {
        let mut line = find::Line::default();
        line.add(screen, r, false);
        if line.full {
            full.push(line.text);
        }
    }
    screen.set_size(rows, cols);
    screen.set_scrollback(back);
    let cut = &mut parser.callbacks_mut().cut;
    cut.append(&mut full);
    cut.drain(..cut.len().saturating_sub(HISTORY));
}

// vt100 panics on the next change to a wide letter that lost its second half.
// Put another in its place, also on the screen behind another program's.
fn trim_wide(shown: &mut vt100::Screen, cols: u16) {
    // The shell's own parser may be in the middle of a sequence.
    let mut parser = vt100::Parser::default();
    std::mem::swap(parser.screen_mut(), shown);
    let both: &[_] = if parser.screen().alternate_screen() {
        &["\x1b[?47l", "\x1b[?47h"]
    } else {
        &[""]
    };
    for enter in both {
        parser.process(enter.as_bytes());
        let screen = parser.screen();
        let (r, c) = screen.cursor_position();
        let halves: String = (0..screen.size().0)
            .filter(|&r| (screen.cell(r, cols - 1)).is_some_and(vt100::Cell::is_wide))
            .map(|r| format!("\x1b[{};{cols}H…", r + 1))
            .collect();
        if !halves.is_empty() {
            parser.process(format!("{halves}\x1b[{};{}H", r + 1, c + 1).as_bytes());
        }
    }
    std::mem::swap(parser.screen_mut(), shown);
}

// A foreground command often runs in its own process group. Closing the
// supervisor's master alone is insufficient while our I/O threads hold copies.
#[cfg(unix)]
fn hang_up(child: &mut dyn portable_pty::Child, master: &dyn portable_pty::MasterPty) {
    if let Some(pid) = child.process_id().and_then(|id| i32::try_from(id).ok())
        && pid > 1
        && let Some(group) = master.process_group_leader()
        && group > 1
        && group != pid
    {
        // SAFETY: portable-pty made the child a session leader with setsid().
        // Signal only the foreground group within that specific PTY session.
        unsafe {
            if libc::getsid(group) == pid {
                libc::killpg(group, libc::SIGHUP);
            }
        }
    }
    // portable-pty first sends SIGHUP, then kills an unresponsive shell.
    let _ = child.kill();
    let _ = child.wait();
}

// A long-lived command such as a dev server must exit with its terminal.
// The supervisor owns this handle until the tab drops its resize sender.
#[cfg(windows)]
fn own_tree(child: &dyn portable_pty::Child) -> Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    let process = child
        .as_raw_handle()
        .context("Missing PowerShell process handle")?;
    // SAFETY: CreateJobObjectW returns a new owned handle. The process handle
    // remains borrowed from child for the duration of this call.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, process) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(job)
    }
}

/// What a click in the panel asks of the window.
pub(super) enum Request {
    Draft(String),
    Open(super::transcript::Target),
}

pub(super) fn focused(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<Id>(Id::new("focused terminal")))
        .is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
}
/// The user types in a terminal or searches in it.
pub(super) fn typing(ctx: &Context) -> bool {
    let search = ctx.data(|d| d.get_temp::<Id>(Id::new("terminal search")));
    focused(ctx) || search.is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
}

impl Terminal {
    pub(super) fn new(cwd: &Path) -> Self {
        Self {
            cwd: cwd.to_owned(),
            job: None,
            shell: None,
            selection: None,
            selected: String::new(),
            copied_until: 0.,
            link: None,
            find: None,
            paste: None,
            wheel: 0.,
            notice: String::new(),
        }
    }

    pub(super) fn run(ctx: &Context, cwd: &Path, job: Job) -> Self {
        let mut tab = Self::new(cwd);
        // Setting up a worktree must not wait for its tab to be shown, nor take the
        // keyboard from the chat. Other commands start and get it as a shell does.
        if job.setup {
            // Lines are cut when a terminal shrinks, so start with a narrow one.
            let size = PtySize {
                cols: 36,
                ..Default::default()
            };
            tab.shell = Some(Shell::start(ctx, cwd.into(), size, Some(job.clone())));
        }
        tab.job = Some(job);
        tab
    }

    pub(super) fn title(&self) -> &str {
        self.job.as_ref().map_or("Terminal", |job| &job.title)
    }

    /// How the shell or the command ended, once it has.
    pub(super) fn ended(&mut self) -> Option<&Reply<String>> {
        let shell = self.shell.as_mut()?;
        if let Ok(status) = shell.finished.try_recv() {
            shell.exit = Some(status);
            self.paste = None;
        }
        shell.exit.as_ref()
    }

    pub(super) fn show(&mut self, ui: &mut Ui, roots: &[PathBuf]) -> Option<Request> {
        let mut report = None;
        let mut add_selection = false;
        self.ended();
        let mut focus = self.shell.is_none();
        let mut input = String::new();
        let mut approved_paste = None;
        let mut copy = false;
        let shell_id = ui.make_persistent_id("shell input");
        let find_id = ui.make_persistent_id("terminal find");
        if ui.memory(|m| m.has_focus(find_id)) {
            ui.data_mut(|d| d.insert_temp(Id::new("terminal search"), find_id));
        }
        let shortcut_pressed = self.paste.is_none()
            && ui.is_enabled()
            && ui.memory(|m| m.has_focus(shell_id) || m.has_focus(find_id))
            && super::hints::pressed(ui.ctx(), egui::Modifiers::COMMAND, Key::F);
        if shortcut_pressed {
            self.find.get_or_insert_default();
        }
        let searching = self.find.is_some();
        let focus_find = shortcut_pressed || ui.memory(|m| m.has_focus(shell_id));
        match self.toolbar(ui, find_id, focus_find) {
            Action::None => (),
            Action::Find => {
                self.find.get_or_insert_default();
                ui.memory_mut(|m| m.request_focus(find_id));
                ui.ctx().request_repaint();
            }
            Action::CloseFind => {
                self.find = None;
                focus = true;
            }
            Action::Restart => {
                let job = self.job.take();
                *self = Self {
                    job,
                    ..Self::new(&self.cwd)
                };
                focus = true;
            }
            Action::Interrupt => {
                input.push('\x03');
                focus = true;
            }
            Action::Copy => copy = true,
            Action::AddSelection => add_selection = true,
            Action::Report(text) => report = Some(Request::Draft(text)),
            Action::Paste => {
                approved_paste = self.paste.take();
                focus = true;
            }
            Action::CancelPaste => {
                self.paste = None;
                focus = true;
            }
        }
        let (_, area) = ui.allocate_space(ui.available_size());
        let response = ui.interact(area, shell_id, Sense::click_and_drag());
        let response = response.on_hover_cursor(egui::CursorIcon::Text);
        ui.painter().rect_filled(area, 6., colors().canvas);
        ui.painter().rect_stroke(
            area,
            6.,
            Stroke::new(1_f32, colors().edge),
            egui::StrokeKind::Inside,
        );
        let rect = area.shrink2(vec2(12., 10.));
        if rect.width() < 30. || rect.height() < 25. {
            return report;
        }
        let font = FontId::monospace(14.);
        let cell =
            ui.fonts_mut(|f| vec2(f.glyph_width(&font, 'M'), f.row_height(&font).ceil() + 2.));
        let size = PtySize {
            rows: ((rect.height() / cell.y) as u16).clamp(2, 200),
            cols: ((rect.width() / cell.x) as u16).clamp(8, 400),
            ..Default::default()
        };
        let shell = self.shell.get_or_insert_with(|| {
            Shell::start(ui.ctx(), self.cwd.clone(), size, self.job.clone())
        });
        if shell.size != size {
            self.selection = None;
        }
        shell.resize(size);
        if ui.is_enabled() && (focus || response.clicked() || response.drag_started()) {
            if self.find.is_some() {
                ui.memory_mut(|m| m.request_focus(find_id));
            } else {
                response.request_focus();
            }
        }
        let active = self.find.is_none()
            && response.has_focus()
            && ui.is_enabled()
            && !egui::Popup::is_any_open(ui.ctx());
        if active {
            ui.data_mut(|d| d.insert_temp(Id::new("focused terminal"), response.id));
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        vertical_arrows: true,
                        horizontal_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        let mut parser = shell.screen.lock().unwrap();
        let generation = parser.callbacks().generation;
        let screen = parser.screen_mut();
        if let Some(find) = &mut self.find {
            let previous = screen.scrollback();
            find.update(ui, screen, generation);
            if previous != screen.scrollback() {
                self.selection = None;
            }
        }
        if let Some(text) = approved_paste {
            append_paste(&mut input, &text, screen.bracketed_paste());
        }
        let (rows, cols) = screen.size();
        self.selection = self
            .selection
            .filter(|&(a, b)| a.0 < rows && b.0 < rows && a.1 < cols && b.1 < cols);
        // Output scrolls the selected text up the screen. Move the highlight with it.
        if !self.selected.is_empty()
            && let Some((a, b)) = self.selection
            && let Some(moved) = (0..=a.0)
                .map(|up| ((a.0 - up, a.1), (b.0 - up, b.1)))
                .find(|(a, b)| screen.contents_between(a.0, a.1, b.0, b.1 + 1) == self.selected)
        {
            self.selection = Some(moved);
        }
        if response.hovered() {
            self.wheel += ui.input(|i| i.raw_scroll_delta.y) / cell.y;
            let lines = self.wheel.trunc() as isize;
            if lines != 0 {
                self.wheel -= lines as f32;
                screen.set_scrollback(screen.scrollback().saturating_add_signed(lines));
                self.selection = None;
            }
        }
        let at = |p: egui::Pos2| {
            (
                (((p.y - rect.top()) / cell.y) as u16).min(rows - 1),
                (((p.x - rect.left()) / cell.x) as u16).min(cols - 1),
            )
        };
        let primary = egui::PointerButton::Primary;
        let released = response.drag_stopped_by(primary);
        let dragged = response.dragged_by(primary) || released;
        let cells = Rect::from_min_size(rect.min, vec2(f32::from(cols), f32::from(rows)) * cell);
        // Never look for links before the key is down.
        let follow = response.hovered() && ui.input(|i| i.modifiers.command_only());
        let found = (response.hover_pos())
            .filter(|p| follow && cells.contains(*p))
            .and_then(|pos| links::at(&mut parser, at(pos), &self.cwd, roots));
        let screen = parser.screen_mut();
        // Open only what was on show when the button went down, whatever has been
        // printed under the pointer since.
        let shown = self.link.take().filter(|_| follow && !dragged);
        let clicked = response.clicked_by(primary);
        self.link = if ui.input(|i| i.pointer.button_pressed(primary)) {
            shown.filter(|s| found.as_ref().is_some_and(|f| f.target == s.target))
        } else if clicked || response.is_pointer_button_down_on() {
            shown
        } else {
            found.clone()
        };
        if let Some(link) = &self.link {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let hint = link.target.hint();
            // A tooltip keeps the width of what it showed before.
            let id = response.id.with(&hint);
            let pointer = egui::PopupAnchor::Pointer;
            egui::Tooltip::always_open(ui.ctx().clone(), response.layer_id, id, pointer)
                .gap(12.)
                .show(|ui| ui.label(hint));
        }
        let underline = found.filter(|f| self.link.as_ref().is_some_and(|l| l.target == f.target));
        let mut auto_copy = false;
        if clicked && let Some(link) = &self.link {
            report = Some(Request::Open(link.target.clone()));
        } else if clicked {
            self.selection = None;
            self.selected.clear();
            if response.double_clicked_by(primary)
                && let Some(pos) = response.interact_pointer_pos()
                && rect.contains(pos)
                && pos.y < rect.top() + f32::from(rows) * cell.y
            {
                let (r, _) = at(pos);
                self.selection = Some(((r, 0), (r, cols - 1)));
                auto_copy = true;
            }
        } else if dragged && let Some(pos) = response.interact_pointer_pos() {
            let start = ui
                .input(|i| i.pointer.press_origin())
                .map(at)
                .or_else(|| self.selection.map(|s| s.0))
                .unwrap_or_else(|| at(pos));
            self.selection = Some((start, at(pos)));
            self.selected.clear();
            auto_copy = released;
        }
        if active && !searching && self.paste.is_none() && !focus {
            ui.input_mut(|i| {
                i.events.retain(|event| {
                    match event {
                        // egui-winit maps ⌘C/⌘X on Mac and Ctrl+C/Ctrl+X on
                        // Windows. On Mac Ctrl+C arrives as an ordinary key.
                        Event::Copy | Event::Cut if cfg!(target_os = "macos") => {
                            copy = self.selection.is_some();
                        }
                        Event::Copy if self.selection.is_some() => copy = true,
                        Event::Copy => input.push('\x03'),
                        Event::Cut => input.push('\x18'),
                        Event::Text(s) | Event::Ime(egui::ImeEvent::Commit(s)) => input.push_str(s),
                        Event::Paste(s) => {
                            let text = paste_text(s);
                            if text.contains('\n') {
                                self.paste = Some(text);
                            } else {
                                append_paste(&mut input, &text, screen.bracketed_paste());
                            }
                        }
                        Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } => {
                            if self.paste.is_none() {
                                input.push_str(&key_bytes(
                                    *key,
                                    *modifiers,
                                    screen.application_cursor(),
                                ));
                            }
                        }
                        _ => return true,
                    }
                    false
                })
            });
        }
        let selection = self.selection.map(|(a, b)| {
            let (mut start, mut end) = (a.min(b), a.max(b));
            // Include the complete character even if the drag hits just one
            // cell of a double-width glyph. Keep the original drag anchor.
            if screen
                .cell(start.0, start.1)
                .is_some_and(vt100::Cell::is_wide_continuation)
            {
                start.1 = start.1.saturating_sub(1);
            }
            if screen.cell(end.0, end.1).is_some_and(vt100::Cell::is_wide) {
                end.1 = (end.1 + 1).min(cols - 1);
            }
            (start, end)
        });
        if add_selection && selection.is_some() && !self.selected.is_empty() {
            report = Some(Request::Draft(format!(
                "Terminal selection\n    {}",
                self.selected.replace('\n', "\n    ")
            )));
            self.selection = None;
        }
        if copy || auto_copy {
            let text = match selection {
                Some(_) if !self.selected.is_empty() => self.selected.clone(),
                Some(((r, c), (rr, cc))) => screen.contents_between(r, c, rr, cc + 1),
                None => screen.contents(),
            };
            if !text.trim().is_empty() {
                if auto_copy {
                    self.selection = selection;
                    self.selected.clone_from(&text);
                }
                ui.ctx().copy_text(text);
                self.copied_until = ui.input(|i| i.time) + 1.2;
                ui.ctx().request_repaint_after(Duration::from_millis(1200));
            } else {
                self.selection = None;
            }
            // Mouse selection stays highlighted for the Add to chat action.
            if copy {
                self.selection = None;
            }
        }
        if !input.is_empty() && shell.exit.is_none() {
            screen.set_scrollback(0);
            self.selection = None;
            self.notice.clear();
            if input.len() > 262144 || shell.input.try_send(input.into_bytes()).is_err() {
                self.notice = "Input not sent".into();
            }
        }
        draw(
            ui,
            rect,
            cell,
            &font,
            screen,
            Marks {
                selection,
                find: self.find.as_ref(),
                link: underline.map(|link| link.cells),
            },
            active && shell.exit.is_none(),
        );
        report
    }
}

fn paste_text(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_end_matches('\n')
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect()
}

// Shells such as zsh can accept pasted text as one editable block.
fn append_paste(input: &mut String, text: &str, bracketed: bool) {
    if bracketed {
        input.push_str("\x1b[200~");
        input.push_str(text);
        input.push_str("\x1b[201~");
    } else {
        input.push_str(&text.replace('\n', "\r"));
    }
}

fn key_bytes(key: Key, mods: egui::Modifiers, app_cursor: bool) -> String {
    use Key::*;
    if mods.mac_cmd {
        return match key {
            ArrowLeft => "\x01",
            ArrowRight => "\x05",
            _ => "",
        }
        .into();
    }
    if mods.ctrl && !mods.alt && (A..=Z).contains(&key) {
        return char::from(key as u8 - A as u8 + 1).to_string();
    }
    match key {
        ArrowLeft if cfg!(target_os = "macos") && mods.alt => "\x1bb",
        ArrowRight if cfg!(target_os = "macos") && mods.alt => "\x1bf",
        ArrowUp | ArrowDown | ArrowRight | ArrowLeft | Home | End => {
            let end = match key {
                ArrowUp => 'A',
                ArrowDown => 'B',
                ArrowRight => 'C',
                ArrowLeft => 'D',
                Home => 'H',
                _ => 'F',
            };
            let modifier =
                1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
            if modifier > 1 {
                return format!("\x1b[1;{modifier}{end}");
            }
            return format!("\x1b{}{end}", if app_cursor { "O" } else { "[" });
        }
        Enter => "\r",
        Tab if mods.shift => "\x1b[Z",
        Tab => "\t",
        Backspace => "\x7f",
        Escape => "\x1b",
        Insert => "\x1b[2~",
        Delete => "\x1b[3~",
        PageUp => "\x1b[5~",
        PageDown => "\x1b[6~",
        F1 => "\x1bOP",
        F2 => "\x1bOQ",
        F3 => "\x1bOR",
        F4 => "\x1bOS",
        F5 => "\x1b[15~",
        F6 => "\x1b[17~",
        F7 => "\x1b[18~",
        F8 => "\x1b[19~",
        F9 => "\x1b[20~",
        F10 => "\x1b[21~",
        F11 => "\x1b[23~",
        F12 => "\x1b[24~",
        _ => "",
    }
    .into()
}

fn ansi(color: vt100::Color, default: Color32) -> Color32 {
    const PALETTE: [[u8; 3]; 16] = [
        [12, 12, 12],
        [212, 74, 87],
        [79, 193, 113],
        [211, 168, 75],
        [84, 140, 237],
        [177, 120, 207],
        [57, 169, 196],
        [204, 204, 204],
        [127, 127, 127],
        [244, 105, 117],
        [113, 221, 143],
        [252, 220, 129],
        [113, 175, 255],
        [213, 158, 240],
        [118, 215, 236],
        [245, 245, 245],
    ];
    let [r, g, b] = match color {
        vt100::Color::Default => return default,
        vt100::Color::Rgb(r, g, b) => [r, g, b],
        vt100::Color::Idx(i @ 0..=15) => PALETTE[i as usize],
        vt100::Color::Idx(i @ 232..=255) => [8 + (i - 232) * 10; 3],
        vt100::Color::Idx(i) => {
            let index = i - 16;
            let channel = |n: u8| if n == 0 { 0 } else { 55 + n * 40 };
            [
                channel(index / 36),
                channel(index / 6 % 6),
                channel(index % 6),
            ]
        }
    };
    Color32::from_rgb(r, g, b)
}

struct Marks<'a> {
    selection: Option<Selection>,
    find: Option<&'a find::Find>,
    link: Option<find::Hit>,
}

fn draw(
    ui: &Ui,
    rect: Rect,
    size: Vec2,
    font: &FontId,
    screen: &vt100::Screen,
    marks: Marks<'_>,
    active: bool,
) {
    let mut highlights = marks.find.map(|find| find.highlights(screen));
    // The frame of a key like 1️⃣ starts a little before its cell.
    let p = ui.painter_at(rect.expand2(vec2(2., 0.)));
    let (rows, cols) = screen.size();
    let at = |r: u16, c: u16| rect.min + vec2(c as f32 * size.x, r as f32 * size.y);
    for r in 0..rows {
        for c in 0..cols {
            let Some(cell) = screen.cell(r, c) else {
                continue;
            };
            let selected = marks
                .selection
                .is_some_and(|(start, end)| start <= (r, c) && (r, c) <= end);
            let mut bg = ansi(cell.bgcolor(), colors().canvas);
            let mut fg = ansi(cell.fgcolor(), colors().fg);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if selected {
                bg = colors().text_select;
            } else if let Some(current) = highlights.as_mut().and_then(|next| next((r, c))) {
                bg = if current {
                    colors().accent
                } else {
                    mix(colors().canvas, colors().accent, 0.22)
                };
                fg = if current {
                    colors().on_accent
                } else {
                    colors().fg
                };
            }
            let tile = Rect::from_min_size(at(r, c), size);
            if bg != colors().canvas {
                p.rect_filled(tile, 0, bg);
            }
            if cell.has_contents() && !cell.is_wide_continuation() {
                if cell.dim() {
                    fg = fg.gamma_multiply(0.7);
                }
                if cell.bold() {
                    fg = fg.gamma_multiply(1.25);
                }
                let mut font = font.clone();
                let mut place = tile.left_center();
                if !cell.contents().is_ascii() {
                    let text = p.layout_no_wrap(cell.contents().into(), font.clone(), fg);
                    let next = c + 1 + u16::from(cell.is_wide());
                    let own = size.x * f32::from(next - c);
                    let drawn = text.mesh_bounds.x_range();
                    if text.size().x <= own + 0.5 {
                        // A letter of the terminal's own font.
                    } else if drawn.span() <= own {
                        // Only the space around a sign like ⏵ is too wide.
                        place.x += (own - drawn.span()) * 0.5 - drawn.min;
                    } else {
                        // An emoji is as wide as two cells, but many programs count one. It may
                        // reach into an empty cell after it, and gets smaller before a full one.
                        let full = next == cols
                            || (screen.cell(r, next))
                                .is_some_and(|c| !c.contents().trim().is_empty());
                        let room = own + if full { 0. } else { size.x };
                        font.size *= (room / text.size().x).min(1.);
                    }
                }
                p.text(place, Align2::LEFT_CENTER, cell.contents(), font, fg);
                if cell.underline() {
                    p.hline(tile.x_range(), tile.bottom() - 1., Stroke::new(1_f32, fg));
                }
            }
        }
    }
    if let Some(link) = marks.link {
        let (cols, top) = (i32::from(cols), screen.scrollback() as i32);
        for r in 0..i32::from(rows) {
            let first = (r - top) * cols;
            let from = link.start.max(first) - first;
            let to = link.end.min(first + cols - 1) - first + 1;
            if from < to {
                let x = |c: i32| rect.left() + c as f32 * size.x;
                let y = rect.top() + (r + 1) as f32 * size.y - 1.;
                p.hline(x(from)..=x(to), y, Stroke::new(1_f32, colors().fg));
            }
        }
    }
    if active && !screen.hide_cursor() && screen.scrollback() == 0 {
        let (r, c) = screen.cursor_position();
        p.rect_filled(
            Rect::from_min_size(at(r, c.min(cols - 1)), vec2(2., size.y)),
            0,
            colors().accent,
        );
    }
}

#[cfg(test)]
pub(super) fn fixture(failed: bool) -> (Terminal, Receiver<Vec<u8>>) {
    let mut tab = Terminal::new(Path::new("."));
    let (input, typed) = mpsc::sync_channel(4);
    let (resize, sizes) = mpsc::sync_channel(1);
    // The panel takes a size only while someone listens.
    std::mem::forget(sizes);
    let (_done, finished) = mpsc::channel();
    let mut parser = vt100::Parser::new_with_callbacks(8, 48, 20, Replies::new(input.clone()));
    if failed {
        let tag = &parser.callbacks().tracker.tag;
        let marker = format!("\x1b]1337;initd;{tag}");
        let data = format!(
            "$ cargo test\r\n{marker};begin;cargo test\x07running 1 test\r\ntest cart::totals ... \x1b[31mFAILED\x1b[0m\r\n\r\nexpected 42, got 40\r\n{marker};end;101\x07$ "
        );
        failure::feed(&mut parser, data.as_bytes());
    }
    tab.shell = Some(Shell {
        screen: Arc::new(Mutex::new(parser)),
        input,
        resize,
        finished,
        size: PtySize::default(),
        exit: None,
    });
    (tab, typed)
}

/// Output from the shell. "{tag}" stands for the mark of its own reports.
#[cfg(test)]
pub(super) fn print(tab: &Terminal, text: &str) {
    let mut parser = tab.shell.as_ref().unwrap().screen.lock().unwrap();
    let text = text.replace("{tag}", &parser.callbacks().tracker.tag);
    failure::feed(&mut parser, text.as_bytes());
}
#[cfg(test)]
pub(super) fn resize(tab: &Terminal, rows: u16, cols: u16) {
    let mut parser = tab.shell.as_ref().unwrap().screen.lock().unwrap();
    set_size(&mut parser, rows, cols);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_and_paste() {
        use egui::Modifiers as M;
        assert_eq!(key_bytes(Key::C, M::CTRL, false), "\x03");
        assert_eq!(key_bytes(Key::ArrowUp, M::NONE, true), "\x1bOA");
        assert_eq!(key_bytes(Key::ArrowLeft, M::CTRL, false), "\x1b[1;5D");
        assert_eq!(key_bytes(Key::Enter, M::NONE, false), "\r");
        assert_eq!(key_bytes(Key::C, M::MAC_CMD, false), "");
        assert_eq!(paste_text("abc\x1b\r\nxyz\r\n"), "abc\nxyz");
        assert_eq!(paste_text("éäö\r\n"), "éäö");
        let mut bytes = String::new();
        append_paste(&mut bytes, "a\nb", true);
        assert_eq!(bytes, "\x1b[200~a\nb\x1b[201~");
    }
    #[test]
    fn cursor_and_colour() {
        let (tx, rx) = mpsc::sync_channel(2);
        let mut parser = vt100::Parser::new_with_callbacks(4, 12, 100, Replies::new(tx));
        parser.process(b"\x1b[4;6H\x1b[6n\x1b[38;5;202mhello");
        assert_eq!(rx.try_recv().unwrap(), b"\x1b[4;6R");
        assert_eq!(
            ansi(parser.screen().cell(3, 5).unwrap().fgcolor(), colors().fg),
            Color32::from_rgb(255, 95, 0)
        );
    }

    #[test]
    fn emoji_stay_within_their_cells() {
        let ctx = Context::default();
        configure(&ctx);
        let (mut tab, _typed) = fixture(false);
        let lines = ["🛒x", "🛠️x", "🛠️ x", "1️⃣x", "👍🏽x", "🇫🇮x", "ééx"];
        print(&tab, &lines.join("\r\n"));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(512., 260.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| tab.show(ui, &[]));
        });
        let cell = ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(14.), 'M'));
        let shapes = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.galley.text(), t.visual_bounding_rect())),
            _ => None,
        });
        let shapes = shapes.collect::<Vec<_>>();
        let ends = shapes.iter().filter(|(text, _)| *text == "x");
        let ends = ends.map(|(_, rect)| *rect).collect::<Vec<_>>();
        assert_eq!(ends.len(), lines.len());
        let left = ends[0].left() - 2. * cell;
        // The place of what follows comes from the program's cells alone.
        for (end, column) in ends.iter().zip([2., 1., 2., 1., 4., 2., 2.]) {
            assert!((end.left() - left - column * cell).abs() < 0.1, "{column}");
            for (text, rect) in &shapes {
                let beside = (rect.center().y - end.center().y).abs() < 4.;
                assert!(
                    !beside || *text == "x" || rect.right() <= end.left() + 1.,
                    "{text} runs into the text after it"
                );
            }
        }
        let shell = tab.shell.as_ref().unwrap().screen.lock().unwrap();
        assert!(shell.screen().contents().starts_with(&lines.join("\n")));
    }

    #[test]
    fn a_sign_keeps_its_size_and_an_emoji_uses_the_room_it_has() {
        let ctx = Context::default();
        configure(&ctx);
        let (mut tab, _typed) = fixture(false);
        print(&tab, "⏵⏵ on\r\n🛠️x\r\n🛠️ x\r\n1️⃣ x\r\n─│é█");
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(512., 260.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| tab.show(ui, &[]));
        });
        let find = |text: &str| {
            let shapes = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some((t.visual_bounding_rect(), s.clip_rect, t.pos.x))
                }
                _ => None,
            });
            shapes.collect::<Vec<_>>()
        };
        let cell = ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(14.), 'M'));
        let left = find("─")[0].2;
        // Both arrows of Claude Code's mode line, each in the middle of its cell.
        let arrows = find("⏵");
        assert_eq!(arrows.len(), 2);
        assert!((arrows[0].0.width() - arrows[1].0.width()).abs() < 0.1);
        for (n, (rect, ..)) in arrows.iter().enumerate() {
            let middle = left + (n as f32 + 0.5) * cell;
            assert!((rect.center().x - middle).abs() < 1., "{rect:?}");
            assert!(rect.width() <= cell + 1.);
        }
        // Tools before a letter are smaller than before an empty cell.
        let tools = find("🛠️");
        assert!(tools[0].0.width() < tools[1].0.width() * 0.8, "{tools:?}");
        // The frame of a key starts before the first cell and still shows.
        let (rect, clip, _) = find("1️⃣")[0];
        assert!(rect.left() < left && clip.left() <= rect.left());
        // What the font of the terminal has stays exactly in its cell.
        for (n, sign) in ["─", "│", "é", "█"].into_iter().enumerate() {
            assert!((find(sign)[0].2 - left - n as f32 * cell).abs() < 0.1);
        }
    }

    #[test]
    fn drag_and_double_click_copy_without_typing_or_clearing_the_highlight() {
        let ctx = Context::default();
        configure(&ctx);
        let (mut tab, typed) = fixture(false);
        let shell = tab.shell.as_ref().unwrap();
        shell
            .screen
            .lock()
            .unwrap()
            .process("  alpha 界 beta  \r\nnext".as_bytes());
        let mut time = 0.;
        let mut draw = |events| {
            time += 0.05;
            ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(512., 220.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| tab.show(ui, &[]));
                },
            )
        };
        let out = draw(vec![]);
        let glyph = |text: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let copied = |out: egui::FullOutput| {
            out.platform_output
                .commands
                .into_iter()
                .find_map(|c| match c {
                    egui::OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
        };
        let button = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ]
        };
        let first = glyph("a");
        let wide = glyph("界");
        draw(button(wide, true));
        assert_eq!(copied(draw(vec![Event::PointerMoved(first)])), None);
        assert_eq!(
            copied(draw(button(first, false))).as_deref(),
            Some("alpha 界")
        );
        let b = glyph("b");
        draw(button(b, true));
        assert_eq!(copied(draw(button(b, false))), None);
        draw(button(b, true));
        let row = copied(draw(button(b, false))).unwrap();
        assert_eq!(row.trim_end(), "  alpha 界 beta");
        assert!(!row.contains('\n'));
        let blank = b + vec2(0., 75.);
        for _ in 0..2 {
            draw(button(blank, true));
            assert_eq!(copied(draw(button(blank, false))), None);
        }
        let end = glyph("x");
        draw(button(first, true));
        draw(vec![Event::PointerMoved(end)]);
        assert_eq!(
            copied(draw(button(end, false))).as_deref(),
            Some("alpha 界 beta  \nnex")
        );
        assert!(tab.selection.is_some());
        assert!(typed.try_recv().is_err());
    }

    #[test]
    fn output_that_scrolls_the_screen_leaves_the_selected_text_alone() {
        let ctx = Context::default();
        configure(&ctx);
        let (mut tab, _typed) = fixture(false);
        let shell = tab.shell.as_ref().unwrap();
        let screen = shell.screen.clone();
        let feed = |text: &str| failure::feed(&mut screen.lock().unwrap(), text.as_bytes());
        feed("\r\n\r\n\r\nerror: missing file\r\n");
        let mut time = 0.;
        let mut draw = |events| {
            time += 0.05;
            let mut report = None;
            let raw = egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(512., 220.))),
                events,
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| report = tab.show(ui, &[]));
            });
            (out, report)
        };
        let find = |out: &egui::FullOutput, text: &str| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        let button = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ]
        };
        let row = find(&draw(vec![]).0, "m").unwrap();
        for pressed in [true, false, true, false] {
            draw(button(row, pressed));
        }
        feed("two\r\nmore\r\nlines\r\nof\r\nbuild\r\noutput");
        let out = draw(vec![]).0;
        let text = find(&out, "m").unwrap();
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                if r.fill == colors().text_select && r.rect.contains(text))),
            "the highlight stayed behind"
        );
        let add = find(&out, "Add to chat").unwrap();
        draw(button(add, true));
        let Some(Request::Draft(report)) = draw(button(add, false)).1 else {
            panic!("no text for the draft");
        };
        assert_eq!(
            report.trim_end(),
            "Terminal selection\n    error: missing file"
        );
    }

    #[test]
    fn focused_panel_keeps_keyboard_input_local() {
        let ctx = Context::default();
        configure(&ctx);
        let (mut tab, typed) = fixture(false);
        let mut draw = |events| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(330., 177.))),
                events,
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| tab.show(ui, &[]));
            });
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                    }
                    _ => None,
                })
                .collect::<HashMap<_, _>>()
        };
        let click = |pos| {
            [true, false].map(|pressed| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            })
        };
        draw(vec![]);
        for events in click(egui::pos2(105., 95.)) {
            draw(events);
        }
        assert!(focused(&ctx));
        let interrupt = if cfg!(target_os = "macos") {
            draw(vec![Event::Copy]);
            assert!(typed.try_recv().is_err());
            Event::Key {
                key: Key::C,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            }
        } else {
            Event::Copy
        };
        draw(vec![Event::Text("demo".into()), interrupt]);
        assert_eq!(typed.try_recv().unwrap(), b"demo\x03");
        draw(vec![Event::Paste("single line\n".into())]);
        assert_eq!(typed.try_recv().unwrap(), b"single line");
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for (choice, sent) in [("Cancel", ""), ("Paste", "one\rtwo")] {
            draw(vec![Event::Paste("one\ntwo\n".into()), enter.clone()]);
            let shown = draw(vec![Event::Text("y".into()), enter.clone()]);
            assert!(shown.contains_key("Pasting 2 lines may run commands immediately."));
            assert!(typed.try_recv().is_err(), "nothing runs before the choice");
            for events in click(shown[choice]) {
                draw(events);
            }
            assert_eq!(
                typed.try_iter().collect::<Vec<_>>().concat(),
                sent.as_bytes()
            );
            assert!(focused(&ctx) && !draw(vec![]).contains_key(choice));
        }
        let shown = draw(vec![]);
        for events in click(shown["Ctrl+C"]) {
            draw(events);
        }
        assert_eq!(typed.try_recv().unwrap(), b"\x03");
        // A shell that stops reading never silently loses what is typed.
        for _ in 0..4 {
            assert!(!draw(vec![Event::Text("x".into())]).contains_key("Input not sent"));
        }
        draw(vec![Event::Text("x".into())]);
        assert!(draw(vec![]).contains_key("Input not sent"));
    }

    #[test]
    #[cfg(unix)]
    fn terminal_uses_native_login_shell() {
        let command = login_shell(None);
        assert!(command.is_default_prog());
        assert_eq!(
            command.get_env("TERM"),
            Some(std::ffi::OsStr::new("xterm-256color"))
        );
    }

    #[test]
    #[cfg(unix)]
    fn closing_a_pty_reaps_its_shell() -> Result<()> {
        let pair = portable_pty::native_pty_system().openpty(PtySize::default())?;
        let mut command = CommandBuilder::new("/bin/sh");
        command.env_remove("ENV");
        command.cwd(std::env::temp_dir());
        let mut child = pair.slave.spawn_command(command)?;
        drop(pair.slave);
        hang_up(child.as_mut(), pair.master.as_ref());
        assert!(child.try_wait()?.is_some());
        Ok(())
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "Starts Windows PowerShell under ConPTY without loading any profile"]
    fn powershell_round_trip() {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

        // A launcher such as Git Bash can pass down an ignored Ctrl+C. Start
        // a separate group so this case is also exercised from PowerShell.
        const CHILD: &str = "INITD_TERMINAL_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let mut command = crate::test_support::this_test().unwrap();
            command
                .arg("--ignored")
                .env(CHILD, "1")
                .creation_flags(CREATE_NEW_PROCESS_GROUP);
            crate::test_support::check(&mut command).unwrap();
            return;
        }
        let mut size = PtySize::default();
        let mut shell = Shell::start(&Context::default(), std::env::temp_dir(), size, None);
        let slow_start = crate::process::hosted_windows_arm64();
        let interaction = Duration::from_secs(20);
        let mut until = Instant::now()
            + if slow_start {
                Duration::from_secs(60)
            } else {
                interaction
            };
        let mut sent = false;
        let mut interrupted = false;
        let mut checking = false;
        while Instant::now() < until {
            shell.exit = shell.finished.try_recv().ok();
            let text = shell.screen.lock().unwrap().screen().contents();
            if !sent && text.contains("PS ") {
                if slow_start {
                    until = Instant::now() + interaction;
                }
                size.cols = 60;
                shell.resize(size);
                shell
                    .input
                    .try_send(b"Write-Output (4321 + 1976); Start-Sleep -Seconds 30\r".to_vec())
                    .unwrap();
                sent = true;
            }
            if !interrupted && text.lines().any(|line| line.trim() == "6297") {
                assert!(sent);
                shell.input.try_send(vec![3]).unwrap();
                interrupted = true;
            }
            if interrupted
                && !checking
                && text.lines().filter(|l| l.starts_with("PS ")).count() >= 2
            {
                shell
                    .input
                    .try_send(b"Write-Output (173 * 31)\r".to_vec())
                    .unwrap();
                checking = true;
            }
            if checking && text.lines().any(|line| line.trim() == "5363") {
                drop(shell.resize);
                assert_eq!(
                    shell.finished.recv_timeout(Duration::from_secs(3)).unwrap(),
                    Ok(String::new())
                );
                return;
            }
            assert!(
                shell.exit.is_none(),
                "PowerShell exited early {:?}",
                shell.exit
            );
            thread::sleep(Duration::from_millis(50));
        }
        panic!(
            "PowerShell did not respond: {}",
            shell.screen.lock().unwrap().screen().contents()
        );
    }
}
