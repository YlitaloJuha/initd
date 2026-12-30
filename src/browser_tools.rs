//! A grant belongs to the browser tabs of one initd session. Only the UI owns
//! the grant. Prepared turns and provider processes can never keep it alive.
mod mcp;

use crate::model::Provider;
use anyhow::{Context as _, Result, ensure};
use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc, LazyLock, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const CHAT_MODE: &str = "--initd-chat-mcp";
const CHAT_CONNECTION: &str = "INITD_CHAT_CONNECTION";
const APP_MODE: &str = "--initd-app-mcp";
const APP_CONNECTION: &str = "INITD_APP_CONNECTION";
const CODE_MODE: &str = "--initd-code-mcp";
const CODE_CONNECTION: &str = "INITD_CODE_CONNECTION";
const MODE: &str = "--initd-browser-mcp";
const CONNECTION: &str = "INITD_BROWSER_CONNECTION";
const MAX_REPLY: usize = 12 * 1024 * 1024;
/// How long a question waits for the user. The CLIs must wait a little longer.
const APPROVAL: Duration = Duration::from_secs(600);
/// Calls that one CLI process can have open. The rest is turned away.
const CALLS: usize = 16;
/// The tools of the shared tabs. The CLIs run them without a question of their
/// own, because initd decides about each call.
pub(crate) const TOOLS: [&str; 11] = [
    "tabs",
    "open_tab",
    "select_tab",
    "close_tab",
    "inspect",
    "screenshot",
    "navigate",
    "click",
    "type",
    "scroll",
    "answer_dialog",
];
type Answer = Result<String, String>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Tabs,
    #[serde(rename = "open_tab")]
    OpenTab {
        url: String,
    },
    #[serde(rename = "select_tab")]
    SelectTab {
        tab: u64,
    },
    #[serde(rename = "close_tab")]
    CloseTab {
        tab: u64,
    },
    Inspect,
    Screenshot,
    Navigate {
        url: String,
    },
    Click {
        selector: String,
    },
    Type {
        selector: String,
        text: String,
    },
    Scroll {
        x: i32,
        y: i32,
    },
    #[serde(rename = "answer_dialog")]
    AnswerDialog {
        dialog: u64,
        accept: bool,
        /// Only for a prompt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
}

impl Action {
    fn validate(&self) -> Result<()> {
        let valid_selector = |s: &str| !s.trim().is_empty() && s.len() <= 1024 && !s.contains('\0');
        match self {
            Self::Navigate { url } | Self::OpenTab { url } => {
                let parsed = url::Url::parse(url).context("Enter an absolute HTTP or HTTPS URL")?;
                ensure!(
                    url.len() <= 4096
                        && !url.chars().any(|c| c.is_control())
                        && matches!(parsed.scheme(), "http" | "https")
                        && parsed.host().is_some()
                        && parsed.username().is_empty()
                        && parsed.password().is_none(),
                    "Use an HTTP(S) URL without credentials"
                );
            }
            Self::Click { selector } => ensure!(valid_selector(selector), "Invalid selector"),
            Self::Type { selector, text } => ensure!(
                valid_selector(selector) && text.len() <= 4096 && !text.contains('\0'),
                "Invalid selector or input text"
            ),
            Self::Scroll { x, y } => ensure!(
                x.unsigned_abs() <= 10_000 && y.unsigned_abs() <= 10_000,
                "Scroll by up to 10000 pixels"
            ),
            Self::AnswerDialog { accept, text, .. } => ensure!(
                text.as_ref()
                    .is_none_or(|text| *accept && text.len() <= 4096 && !text.contains('\0')),
                "Only a prompt that you accept takes a text"
            ),
            Self::Tabs
            | Self::SelectTab { .. }
            | Self::CloseTab { .. }
            | Self::Inspect
            | Self::Screenshot => {}
        }
        Ok(())
    }
}

pub struct Request {
    pub action: Action,
    provider: Provider,
    mode: String,
    answer: SyncSender<Answer>,
    grant: Grant,
    live: Weak<()>,
    client: Weak<()>,
    expires: Instant,
}

impl Request {
    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// The permission mode that the prompt was sent with.
    pub(crate) fn mode(&self) -> &str {
        &self.mode
    }

    /// Gone once the CLI process has ended.
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn process(&self) -> Weak<()> {
        self.live.clone()
    }

    pub fn expired(&self) -> bool {
        Instant::now() >= self.expires
            || self.live.strong_count() == 0
            || self.client.strong_count() == 0
            || !self.grant.active()
    }

    pub fn reply(self, result: Answer) {
        if !self.expired() {
            let _ = self.answer.try_send(result);
        }
    }
}

/// A request without a tool process, and what an agent would get for it. The
/// check with a web view makes one too.
#[cfg(any(test, all(debug_assertions, target_os = "macos")))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Asked {
    answers: Receiver<Answer>,
    _alive: (Arc<()>, Arc<Gate>),
}
#[cfg(any(test, all(debug_assertions, target_os = "macos")))]
#[cfg_attr(not(test), allow(dead_code))]
impl Asked {
    pub(crate) fn new(action: Action, provider: Provider, mode: &str) -> (Request, Self) {
        let alive = Arc::new(());
        let gate = Arc::new(Gate {
            active: AtomicBool::new(true),
            tx: mpsc::sync_channel(1).0,
            ctx: egui::Context::default(),
        });
        let (answer, answers) = mpsc::sync_channel(1);
        let request = Request {
            action,
            provider,
            mode: mode.into(),
            answer,
            grant: Grant(Arc::downgrade(&gate)),
            live: Arc::downgrade(&alive),
            client: Arc::downgrade(&alive),
            expires: Instant::now() + APPROVAL,
        };
        let _alive = (alive, gate);
        (request, Self { answers, _alive })
    }
    /// The CLI took its call back.
    pub(crate) fn cancel(self) {}
    pub(crate) fn waiting(&self) -> bool {
        matches!(self.answers.try_recv(), Err(mpsc::TryRecvError::Empty))
    }
    pub(crate) fn answer(&self) -> Answer {
        self.answers.try_recv().expect("no answer")
    }
}

struct Gate {
    active: AtomicBool,
    tx: SyncSender<Request>,
    ctx: egui::Context,
}

#[derive(Clone)]
pub(crate) struct Grant(Weak<Gate>);

impl PartialEq for Grant {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}
impl Eq for Grant {}

static GRANTS: LazyLock<Mutex<HashMap<String, Grant>>> = LazyLock::new(Default::default);

impl Grant {
    fn active(&self) -> bool {
        self.0
            .upgrade()
            .is_some_and(|gate| gate.active.load(Ordering::Acquire))
    }

    pub(crate) fn for_turn(session: &str) -> Option<Self> {
        GRANTS
            .lock()
            .ok()?
            .get(session)
            .filter(|g| g.active())
            .cloned()
    }
}

pub struct Bridge {
    session: String,
    gate: Arc<Gate>,
    rx: Receiver<Request>,
}

impl Bridge {
    pub fn new(session_id: &str, ctx: egui::Context) -> Result<Self> {
        let mut grants = GRANTS.lock().ok().context("Browser access unavailable")?;
        ensure!(
            !grants.contains_key(session_id),
            "Agents already have access in this session"
        );
        let (tx, rx) = mpsc::sync_channel(CALLS);
        let gate = Arc::new(Gate {
            active: AtomicBool::new(true),
            tx,
            ctx,
        });
        grants.insert(session_id.to_owned(), Grant(Arc::downgrade(&gate)));
        Ok(Self {
            session: session_id.to_owned(),
            gate,
            rx,
        })
    }

    pub fn try_recv(&self) -> Option<Request> {
        self.rx.try_iter().find(|r| !r.expired())
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.gate.active.store(false, Ordering::Release);
        if let Ok(mut grants) = GRANTS.lock() {
            grants.remove(&self.session);
        }
    }
}

// Each provider process receives a fresh capability over its private stdin.
// The two random halves let each end verify its peer before disclosing a
// request or page data, even if a revoked loopback port gets reused.
pub(crate) struct Host {
    pub config: Value,
    _live: Arc<()>,
}

impl Host {
    pub fn start(grant: &Grant, provider: Provider, mode: &str) -> Result<Self> {
        ensure!(grant.active(), "Agent access has been turned off");
        let shared = grant.clone();
        let (grant, mode) = (grant.clone(), mode.to_owned());
        host(
            MODE,
            CONNECTION,
            Duration::from_millis(60),
            move || shared.active(),
            move |socket, live| serve(socket, &grant, live, provider, &mode),
        )
    }
}

fn serve(
    mut socket: TcpStream,
    grant: &Grant,
    live: &Weak<()>,
    provider: Provider,
    mode: &str,
) -> Result<()> {
    let action: Action = serde_json::from_slice(&read_line(&mut BufReader::new(&socket), 65536)?)?;
    action.validate()?;
    let client = Arc::new(());
    let expires = Instant::now() + APPROVAL;
    let (answer, replies) = mpsc::sync_channel(1);
    let request = Request {
        action,
        provider,
        mode: mode.to_owned(),
        answer,
        grant: grant.clone(),
        live: live.clone(),
        client: Arc::downgrade(&client),
        expires,
    };
    ensure!(!request.expired(), "Access expired");
    let gate = grant.0.upgrade().context("Browser disconnected")?;
    gate.tx
        .try_send(request)
        .map_err(|_| anyhow::anyhow!("Browser busy"))?;
    gate.ctx.request_repaint();
    socket.set_nonblocking(true)?;
    let result = loop {
        if !grant.active() || live.strong_count() == 0 {
            break Err("Browser access expired or was revoked".to_owned());
        }
        if Instant::now() >= expires {
            break Err("Nobody answered in time. Do not retry unless the user asks.".to_owned());
        }
        match replies.recv_timeout(Duration::from_millis(75)) {
            Ok(result) => break result,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err("Browser request dismissed".into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // A cancelled tool or terminated CLI closes this connection.
                if !matches!(socket.peek(&mut [0]), Err(err) if err.kind() == std::io::ErrorKind::WouldBlock)
                {
                    drop(client);
                    gate.ctx.request_repaint();
                    return Ok(());
                }
            }
        }
    };
    drop(client);
    gate.ctx.request_repaint();
    socket.set_nonblocking(false)?;
    let mut response = serde_json::to_vec(&result)?;
    if response.len() > MAX_REPLY {
        response = serde_json::to_vec(&Answer::Err("Browser result too large".into()))?;
    }
    response.push(b'\n');
    socket.write_all(&response)?;
    Ok(())
}

fn read_line(reader: &mut impl BufRead, limit: u64) -> Result<Vec<u8>> {
    let mut line = Vec::new();
    let size = reader.take(limit + 1).read_until(b'\n', &mut line)?;
    ensure!(
        size as u64 <= limit && (size == 0 || line.ends_with(b"\n")),
        "Invalid browser frame"
    );
    Ok(line)
}

pub fn serve_if_requested() -> Option<Result<()>> {
    match std::env::args_os().nth(1)?.to_str()? {
        MODE => Some(mcp::run(mcp::Server::Browser)),
        CHAT_MODE => Some(mcp::run(mcp::Server::Chat)),
        CODE_MODE => Some(mcp::run(mcp::Server::Code)),
        APP_MODE => Some(mcp::run(mcp::Server::App)),
        _ => None,
    }
}

fn host(
    mode: &str,
    connection: &str,
    poll: Duration,
    open: impl Fn() -> bool + Send + 'static,
    serve: impl Fn(TcpStream, &Weak<()>) -> Result<()> + Send + Sync + 'static,
) -> Result<Host> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let client_key = Uuid::new_v4();
    let server_key = Uuid::new_v4();
    let credential = format!("{port}:{client_key}:{server_key}");
    let executable = std::env::current_exe()?;
    #[cfg(test)]
    let executable =
        if [CHAT_MODE, APP_MODE].contains(&mode) && std::env::var("INITD_LIVE_CHAT").is_ok() {
            std::env::var_os("INITD_TEST_MCP_EXE")
                .map(std::path::PathBuf::from)
                .unwrap_or(executable)
        } else {
            executable
        };
    let config = json!({
        "command": executable.to_str().context("Invalid executable path")?,
        "args":[mode],
        "env":{(connection): credential}
    });
    let alive = Arc::new(());
    let live = Arc::downgrade(&alive);
    // One call can wait for the user while others are answered.
    let serve = Arc::new(serve);
    thread::Builder::new()
        .name(format!("{mode} requests"))
        .spawn(move || {
            while live.strong_count() > 0 && open() {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let (serve, live) = (serve.clone(), live.clone());
                        if Arc::strong_count(&serve) > CALLS + 1 {
                            continue;
                        }
                        let answer = move || {
                            let _ = authenticate(&mut socket, &client_key, &server_key)
                                .and_then(|()| serve(socket, &live));
                        };
                        let _ = thread::Builder::new()
                            .name("tool call".into())
                            .spawn(answer);
                    }
                    // Nothing waiting, or a passing error such as a client that left.
                    Err(_) => thread::sleep(poll),
                }
            }
        })?;
    Ok(Host {
        config,
        _live: alive,
    })
}

fn authenticate(socket: &mut TcpStream, client_key: &Uuid, server_key: &Uuid) -> Result<()> {
    // Accepted sockets can inherit the listener's nonblocking mode.
    socket.set_nonblocking(false)?;
    let handshake = Some(Duration::from_secs(2));
    socket.set_read_timeout(handshake)?;
    socket.set_write_timeout(handshake)?;
    let mut key = [0; 16];
    socket.read_exact(&mut key)?;
    ensure!(key == *client_key.as_bytes(), "Invalid local connection");
    socket.write_all(server_key.as_bytes())?;

    Ok(())
}

pub(crate) fn app_host(grant: crate::app_tools::Grant) -> Result<Host> {
    request_host(APP_MODE, APP_CONNECTION, move |params, reply, _| {
        reply.try_send(grant.answer(&params)).is_ok()
    })
}

pub(crate) fn code_host(grant: crate::intelligence::Grant) -> Result<Host> {
    request_host(CODE_MODE, CODE_CONNECTION, move |params, reply, _| {
        reply.try_send(grant.answer(params)).is_ok()
    })
}

pub(crate) fn chat_host(grant: crate::coordination::Grant) -> Result<Host> {
    request_host(CHAT_MODE, CHAT_CONNECTION, move |params, reply, call| {
        let sent = grant.0.try_send((params, reply, call)).is_ok();
        grant.1.request_repaint();
        sent
    })
}

fn request_host(
    mode: &str,
    connection: &str,
    send: impl Fn(Value, SyncSender<Answer>, Weak<()>) -> bool + Send + Sync + 'static,
) -> Result<Host> {
    host(
        mode,
        connection,
        Duration::from_millis(20),
        || true,
        move |socket, live| local_call(socket, live, &send),
    )
}

fn local_call(
    mut socket: TcpStream,
    live: &Weak<()>,
    send: &impl Fn(Value, SyncSender<Answer>, Weak<()>) -> bool,
) -> Result<()> {
    let params: Value = serde_json::from_slice(&read_line(&mut BufReader::new(&socket), 65536)?)?;
    let timeout = if params["name"] == "chat_wait" {
        600
    } else {
        12
    };
    let (tx, rx) = mpsc::sync_channel(1);
    let call = Arc::new(());
    if live.strong_count() == 0 || !send(params, tx, Arc::downgrade(&call)) {
        return Ok(());
    }
    socket.set_nonblocking(true)?;
    let start = Instant::now();
    while live.strong_count() > 0 && start.elapsed() < Duration::from_secs(timeout) {
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(answer) => {
                socket.set_nonblocking(false)?;
                serde_json::to_writer(&socket, &answer)?;
                socket.write_all(b"\n")?;
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !matches!(socket.peek(&mut [0]),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock)
                {
                    break;
                }
            }
        }
    }
    Ok(())
}
