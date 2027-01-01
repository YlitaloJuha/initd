//! What the watch script notices in a real, hidden WebKit view. The pages and
//! passwords are made up and come from a server in this process. WebKit needs
//! the main thread, so `tests/webview.rs` calls this without a test harness.
#[path = "check_ads.rs"]
mod ads;
#[path = "check_cursor.rs"]
mod cursor;
#[path = "check_dialogs.rs"]
mod dialogs;
#[path = "check_fill.rs"]
mod fill;
#[path = "check_show.rs"]
mod show;
#[path = "check_tabs.rs"]
mod tabs;
use super::{Event, Seen, WebView, heard, plain_world, private_world};
use crate::model::Provider;
use crate::shared::{
    self, Page, Refusal, Site,
    access::{Agent, Rights},
};
use anyhow::{Context as _, Result, ensure};
use objc2::{DefinedClass, class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventType, NSView};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRange, NSRect, NSSize, NSString};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    ptr::{self, null_mut},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const LOGIN: &str = r#"<!doctype html><title>login</title>
<script>for (const kind of ["input", "change", "pageshow", "click"])
    for (const target of [window, document])
        target.addEventListener(kind, e => e.stopImmediatePropagation(), true)</script>
<input id=note><textarea id=text></textarea><select id=list><option>a<option>b</select>
<div id=rich contenteditable>x</div><input type=checkbox name=show-password value=on checked>
<input id=user autocomplete=username><input id=pass type=password>
<div id=open></div><div id=closed></div>
<script>
const inside = (id, mode) => {
    const root = document.getElementById(id).attachShadow({mode});
    root.innerHTML = "<input type=password><button></button>";
    return root.querySelector("input");
};
const opened = inside("open", "open"), closed = inside("closed", "closed");
</script>"#;
// Different ways to show a password, and fields that only sound like one.
const FIELDS: &str = r#"<!doctype html><title>fields</title>
<script>const press = then => { const at = document.createElement("button"); at.onclick = then; document.body.append(at); at.click(); at.remove(); }</script>
<div><input id=swap type=password><button onclick="swap.outerHTML = '<input id=swapped>'"></button></div>
<form><input name=user><input id=later type=password></form>
<div><input id=masked type=password><input id=plain style="display:none"></div>
<input id=byplaceholder placeholder="Enter your password"><label>Password <input id=bylabel></label>
<span id=hint>Salasana</span><input id=bylabelled aria-labelledby=hint>
<input id=email type=email name=password-contact><input id=less name=passwordless><input id=reset name=password_reset_email>
<input id=seek placeholder="Search passwords"><input id=fresh autocomplete=new-password>
<input name=passwordPolicy value=strict><input name=passwordMode value=strict style="display:none"><input id=other>"#;
const DEMO: &str = r#"<!doctype html><title>demo</title>
<input id=user value=demo><input id=pass type=password value="made-up-word">"#;
// Fills itself a moment after it has loaded, without any event.
const FILLED: &str = r#"<!doctype html><input id=pass type=password>
<script>setTimeout(() => pass.value = "made-up-word", 100)</script>"#;

const INNER: &str = r#"<!doctype html><input id=pass type=password>
<script>addEventListener("focus", () => pass.focus())</script>"#;
// Says that it is gone, and fills itself after that.
const HIDES: &str = r#"<!doctype html><input id=pass type=password>
<script>dispatchEvent(new PageTransitionEvent("pagehide"));
setTimeout(() => pass.value = "made-up-word", 100)</script>"#;

// The page comes with a closed shadow root, which no script has made.
const ROOTED: &str = r#"<!doctype html><title>rooted</title>
<div><template shadowrootmode=closed><input type=password></template></div>"#;

fn serve() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for mut socket in listener.incoming().flatten() {
            thread::spawn(move || -> std::io::Result<()> {
                let mut request = BufReader::new(socket.try_clone()?).lines();
                let line = request.next().transpose()?.unwrap_or_default();
                let mut key = String::new();
                while let Some(line) = request.next().transpose()?.filter(|l| !l.is_empty()) {
                    if line.to_ascii_lowercase().starts_with("authorization:") {
                        key = line;
                    }
                }
                if line.starts_with("POST") {
                    // Closing with the form unread would reset the connection.
                    socket.set_read_timeout(Some(Duration::from_millis(100)))?;
                    let _ = std::io::copy(&mut socket, &mut std::io::sink());
                }
                let path = line.split(' ').nth(1).unwrap_or_default();
                let body = match path.split('?').next().unwrap_or_default() {
                    "/private" if !key.ends_with(dialogs::KEY) => {
                        return dialogs::refuse(&mut socket);
                    }
                    path if path.starts_with("/ask/") => dialogs::page(path, port),
                    path if path.starts_with("/show/") => show::page(path).unwrap_or_default(),
                    "/aim" => cursor::PAGE.to_owned(),
                    "/login" => LOGIN.to_owned(),
                    "/filled" => FILLED.to_owned(),
                    "/fields" => FIELDS.to_owned(),
                    "/demo" => DEMO.to_owned(),
                    "/player" => show::player(),
                    "/greedy" => fill::GREEDY.to_owned(),
                    "/slow" => {
                        thread::sleep(Duration::from_millis(700));
                        fill::GREEDY.to_owned()
                    }
                    "/hides" => HIDES.to_owned(),
                    "/inner" => INNER.to_owned(),
                    "/rooted" => ROOTED.to_owned(),
                    "/asks" => format!(
                        "<!doctype html><title>asks</title><iframe src='http://localhost:{port}/inner'></iframe>"
                    ),
                    "/around" => format!(
                        "<!doctype html><title>around</title><iframe src='http://localhost:{port}/hides'></iframe>"
                    ),
                    "/grabs" => {
                        "<!doctype html><title>grabs</title><input id=a><script>a.focus();setInterval(() => a.focus(), 50)</script>".to_owned()
                    }
                    "/frames" => format!(
                        "<!doctype html><title>frames</title><iframe src='/redirect?http://localhost:{port}/framed'></iframe>"
                    ),
                    "/sandbox" => format!(
                        "<!doctype html><title>sandbox</title><iframe sandbox src='http://localhost:{port}/framed'></iframe>"
                    ),
                    "/boxed" => format!(
                        "<!doctype html><title>boxed</title><iframe sandbox src='http://localhost:{port}/inner'></iframe>"
                    ),
                    "/object" => format!(
                        "<!doctype html><title>object</title><object type='text/html' width=300 height=200 data='http://localhost:{port}/framed'></object>"
                    ),
                    "/embed" => format!(
                        "<!doctype html><title>embed</title><embed type='text/html' width=300 height=200 src='http://localhost:{port}/framed'>"
                    ),
                    "/file" => {
                        return write!(
                            socket,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\n\
                             Content-Disposition: attachment; filename=a.zip\r\n\
                             Content-Length: 4\r\nConnection: close\r\n\r\nPK\x05\x06"
                        );
                    }
                    "/none" => {
                        return write!(
                            socket,
                            "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n"
                        );
                    }
                    "/outer" => format!(
                        "<!doctype html><title>outer</title><iframe src='http://localhost:{port}/filled'></iframe>"
                    ),
                    _ => "<!doctype html><title>second</title><p>second page</p>".to_owned(),
                };
                HEARD.lock().unwrap().push(line.clone());
                if let Some(to) = path.strip_prefix("/redirect?") {
                    return write!(
                        socket,
                        "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                }
                let store = if path.contains("no-store") {
                    "Cache-Control: no-store\r\n"
                } else if path.contains("no-script") {
                    "Content-Security-Policy: sandbox\r\n"
                } else {
                    ""
                };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{store}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            });
        }
    });
    Ok(port)
}

/// The first line of every request that reached the server.
static HEARD: Mutex<Vec<String>> = Mutex::new(vec![]);

struct Lab {
    view: WebView,
    window: Retained<AnyObject>,
    port: u16,
    serial: u64,
    /// The address of the last page that opened.
    opened: String,
    /// What the watch script said since the last page opened.
    said: Vec<bool>,
    /// Where its frames were.
    framed: Vec<String>,
}

impl Lab {
    /// Runs the main loop until `done` picks something out of an event.
    fn wait<T>(
        &mut self,
        what: &str,
        limit: Duration,
        mut done: impl FnMut(&Event) -> Option<T>,
    ) -> Result<T> {
        let end = Instant::now() + limit;
        loop {
            while let Some(event) = self.view.poll() {
                match event {
                    Event::Opened(ref address) => {
                        self.said.clear();
                        self.framed.clear();
                        self.opened.clone_from(address);
                    }
                    Event::Watch { password } => self.said.push(password),
                    Event::Framed(ref address) => self.framed.push(address.clone()),
                    _ => {}
                }
                if let Some(found) = done(&event) {
                    return Ok(found);
                }
            }
            ensure!(Instant::now() < end, "Timed out: {what}");
            turn();
        }
    }
    /// Runs the main loop until something is so, or for a long time.
    fn settle(&mut self, mut so: impl FnMut(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !so(self) && Instant::now() < end {
            self.rest(Duration::from_millis(50));
        }
    }
    fn rest(&mut self, time: Duration) {
        let _ = self.wait::<()>("", time, |_| None);
    }
    fn loaded(&mut self) -> Result<()> {
        self.wait("a page", Duration::from_secs(20), |e| {
            matches!(e, Event::Opened(_)).then_some(())
        })?;
        self.wait("its end", Duration::from_secs(20), |e| {
            matches!(e, Event::Loading(false)).then_some(())
        })?;
        self.rest(Duration::from_millis(250));
        Ok(())
    }
    fn open(&mut self, path: &str) -> Result<()> {
        for host in ["127.0.0.1", "localhost"] {
            shared::let_in_again(&Site::of(&format!("http://{host}/")).unwrap(), true);
        }
        let address = format!("http://127.0.0.1:{}/{path}", self.port);
        self.view.navigate(&address);
        self.loaded()
    }
    /// Runs in the page's own world, as the page would.
    fn page(&mut self, script: &str) -> Result<String> {
        self.serial += 1;
        let id = self.serial;
        self.view
            .execute_as_page(id, &format!("(() => {{ {script} }})() ?? null"));
        self.wait(script, Duration::from_secs(20), |e| match e {
            Event::Script(n, answer) if *n == id => Some(answer.clone()),
            _ => None,
        })?
        .map_err(|e| anyhow::anyhow!("{script}: {e}"))
    }
    /// Runs `page.js`, as the Browser does.
    fn action(&mut self, request: &Value) -> Result<Value> {
        self.serial += 1;
        let id = self.serial;
        let source = include_str!("../dock/page.js");
        let script = format!("({source})({},{request})", json!(self.opened));
        self.view.execute(id, &script);
        let answer = self.wait("an action", Duration::from_secs(20), |e| match e {
            Event::Script(n, answer) if *n == id => Some(answer.clone()),
            _ => None,
        })?;
        Ok(serde_json::from_str(&answer.map_err(anyhow::Error::msg)?)?)
    }
    fn check(&mut self, limit: Duration) -> Result<Seen> {
        self.serial += 1;
        let id = self.serial;
        self.view.check(id);
        self.wait("the check", limit, |e| match e {
            Event::Checked(n, answer) if *n == id => Some(answer.clone()),
            _ => None,
        })?
        .map_err(anyhow::Error::msg)
    }
    /// Puts text into the field with the keyboard, the way the system does it.
    fn enter(&mut self, focus: &str, text: &str) -> Result<()> {
        if !focus.is_empty() {
            self.page(&format!("{focus}.focus()"))?;
        }
        self.view.delegate.ivars().held.set(false);
        // SAFETY: a web view takes text input, and both objects are alive.
        unsafe {
            let _: bool = msg_send![&self.window, makeFirstResponder: &*self.view.view];
            let text = NSString::from_str(text);
            let end = NSRange::new(isize::MAX as usize, 0);
            let _: () = msg_send![&self.view.view, insertText: &*text, replacementRange: end];
        }
        self.rest(Duration::from_millis(250));
        Ok(())
    }
    /// Hands initd a click in the middle of the page, before the page has it.
    fn press_mouse(&self) -> Result<()> {
        self.view.view.setHidden(false);
        self.press_there()
    }
    /// The same where the page would be, also while it is out of sight.
    fn press_there(&self) -> Result<()> {
        // SAFETY: the window is alive and this is the main thread.
        let event: Option<Retained<NSEvent>> = unsafe {
            let window: isize = msg_send![&self.window, windowNumber];
            msg_send![class!(NSEvent), mouseEventWithType: NSEventType::LeftMouseDown,
                location: NSPoint::new(300., 250.), modifierFlags: 0_usize, timestamp: 0_f64,
                windowNumber: window, context: null_mut::<AnyObject>(), eventNumber: 0_isize,
                clickCount: 1_isize, pressure: 1_f32]
        };
        let event = event.context("No mouse event")?;
        heard(&self.view.view, self.view.delegate.ivars(), &event);
        Ok(())
    }
    /// The same with the letter A. Whether initd keeps it for itself.
    fn key(&self) -> Result<bool> {
        let letter = NSString::from_str("a");
        // SAFETY: as above.
        let event: Option<Retained<NSEvent>> = unsafe {
            let window: isize = msg_send![&self.window, windowNumber];
            msg_send![class!(NSEvent), keyEventWithType: NSEventType::KeyDown,
                location: NSPoint::new(0., 0.), modifierFlags: 0_usize, timestamp: 0_f64,
                windowNumber: window, context: null_mut::<AnyObject>(), characters: &*letter,
                charactersIgnoringModifiers: &*letter, isARepeat: false, keyCode: 0_u16]
        };
        let event = event.context("No key event")?;
        self.view.view.setHidden(false);
        Ok(heard(&self.view.view, self.view.delegate.ivars(), &event))
    }
    fn locked(&self, host: &str) -> bool {
        let site = Site::of(&format!("http://{host}/"));
        shared::may_touch(site.as_ref(), Page::Clean) == Err(Refusal::Locked)
    }
    fn closed(&self, case: &str) -> Result<()> {
        ensure!(self.said.last() == Some(&true), "{case}: no signal");
        ensure!(self.locked("127.0.0.1"), "{case}: the site stays open");
        Ok(())
    }
    fn quiet(&self, case: &str) -> Result<()> {
        ensure!(self.said == [false], "{case}: {:?}", self.said);
        ensure!(!self.locked("127.0.0.1"), "{case}: the site closed");
        Ok(())
    }
}

/// An agent leads the page, and may not go to `localhost`, which is locked.
/// The rules for other sites have tests of their own.
fn moves(lab: &mut Lab) -> Result<()> {
    let process = Arc::new(());
    let agent = |mode| Agent {
        session: "moves".into(),
        provider: Provider::Claude,
        rights: Rights::of(Provider::Claude, mode),
        local: false,
    };
    let away = format!("http://localhost:{}/away", lab.port);
    let form = format!(
        "const f = document.createElement('form'); f.action = '{away}'; f.method = 'post'; \
         f.innerHTML = '<input name=secret value=made-up>'; document.body.append(f); f.submit()"
    );
    let reached = || {
        HEARD
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains(" /away"))
    };
    for (case, script) in [
        ("a script", format!("location.href = '{away}?secret'")),
        (
            "a redirect",
            format!("location.href = '/redirect?{away}?secret'"),
        ),
        ("a form", form.clone()),
        (
            "a link",
            format!(
                "const a = document.createElement('a'); a.href = '{away}'; document.body.append(a); a.click()"
            ),
        ),
        (
            "a link to a new window",
            format!(
                "const a = document.createElement('a'); a.href = '{away}'; a.target = '_blank'; document.body.append(a); a.click()"
            ),
        ),
        (
            "a frame that takes the whole page",
            format!(
                "const f = document.createElement('iframe'); document.body.append(f); f.contentWindow.eval(\"top.location = '{away}'\")"
            ),
        ),
    ] {
        lab.open("second")?;
        shared::lock(Site::of(&away).unwrap(), false);
        let page = lab.opened.clone();
        lab.view
            .lead()
            .take(agent("manual"), Arc::downgrade(&process), None);
        lab.view
            .execute_as_page(0, &format!("(() => {{ {script} }})()"));
        let to = lab.wait(case, Duration::from_secs(20), |e| match e {
            Event::Stopped(to) => Some(to.clone()),
            Event::Error(e) => Some(format!("error: {e}")),
            _ => None,
        })?;
        ensure!(to.starts_with(&away), "{case}: {to}");
        let error = lab.wait("nothing more", Duration::from_millis(300), |e| {
            matches!(e, Event::Error(_) | Event::Opened(_)).then(|| format!("{e:?}"))
        });
        ensure!(error.is_err(), "{case}: {error:?}");
        ensure!(!reached(), "{case}: the other site heard of it");
        ensure!(lab.opened == page, "{case}: the page is gone");
    }
    // The same page goes on inside its own site, and where the mode allows it.
    lab.view
        .execute_as_page(0, "(() => { location.href = '/redirect?/second?own' })()");
    lab.loaded()?;
    ensure!(lab.opened.ends_with("/second?own"), "{}", lab.opened);
    for (mode, user) in [("manual", true), ("bypassPermissions", false)] {
        lab.open("second")?;
        if user {
            shared::lock(Site::of(&away).unwrap(), false);
        }
        HEARD.lock().unwrap().clear();
        lab.view
            .lead()
            .take(agent(mode), Arc::downgrade(&process), None);
        if user {
            lab.press_mouse()?;
        }
        lab.view
            .execute_as_page(0, &format!("(() => {{ {form} }})()"));
        lab.loaded()?;
        ensure!(reached(), "{mode}: the page could not leave");
        lab.view.lead().end();
    }
    Ok(())
}

/// What decides whether session access is enough. The page cannot fake it.
fn probe(lab: &mut Lab) -> Result<()> {
    lab.open("second")?;
    let link = format!("http://127.0.0.1:{}/next?q=1", lab.port);
    let ask = |lab: &mut Lab| -> Result<String> {
        lab.serial += 1;
        let id = lab.serial;
        let source = include_str!("../dock/probe.js");
        lab.view.execute(id, &format!("({source})(\"{link}\")"));
        lab.wait("a probe", Duration::from_secs(20), |e| match e {
            Event::Script(n, answer) if *n == id => Some(answer.clone()),
            _ => None,
        })?
        .map_err(anyhow::Error::msg)
    };
    lab.page(
        "document.body.insertAdjacentHTML('beforeend', '<input id=search value=x><input id=card autocomplete=cc-number>'); \
         Object.defineProperty(document, 'links', {get: () => [{href: location.origin + '/next?q=1'}]})",
    )?;
    let answer = ask(lab)?;
    ensure!(answer == r#"{"link":false,"guarded":false}"#, "{answer}");
    lab.page(
        "document.body.insertAdjacentHTML('beforeend', '<a href=\"/next?q=1\">next</a>'); card.value = '1'; \
         document.querySelectorAll = () => []",
    )?;
    let answer = ask(lab)?;
    ensure!(answer == r#"{"link":true,"guarded":true}"#, "{answer}");
    lab.page("card.value = ''; document.body.insertAdjacentHTML('beforeend', '<label>Card number <input value=1></label>')")?;
    let answer = ask(lab)?;
    ensure!(answer.contains(r#""guarded":true"#), "a label: {answer}");
    // A card field in a page inside this one.
    for kind in ["iframe src", "object type=text/html data"] {
        lab.open("second")?;
        lab.page(&format!(
            "document.body.insertAdjacentHTML('beforeend', '<{kind}=/second>'); \
             document.body.lastElementChild.id = 'inner'"
        ))?;
        lab.rest(Duration::from_millis(500));
        let guarded = |answer: String| answer.contains(r#""guarded":true"#);
        ensure!(!guarded(ask(lab)?), "{kind}");
        lab.page(
            "inner.contentDocument.body.innerHTML = '<input autocomplete=cc-number value=1>'",
        )?;
        ensure!(guarded(ask(lab)?), "{kind}: a card field was missed");
    }
    Ok(())
}

/// A screenshot shows every frame, so initd has to know where each one was.
fn frames(lab: &mut Lab) -> Result<()> {
    let other = format!("http://localhost:{}", lab.port);
    for path in ["frames", "sandbox"] {
        lab.open(path)?;
        ensure!(
            lab.framed.iter().any(|at| at.starts_with(&other)),
            "{path}: {:?}",
            lab.framed
        );
        ensure!(lab.check(Duration::from_secs(20))?.foreign, "{path}");
        // Back shows the page again, and its frames may not load again.
        let page = lab.opened.clone();
        lab.open("second")?;
        lab.view.back();
        lab.loaded()?;
        ensure!(lab.opened == page, "{path}: {}", lab.opened);
        lab.settle(|lab| lab.framed.iter().any(|at| at.starts_with(&other)));
        ensure!(
            lab.framed.iter().any(|at| at.starts_with(&other)),
            "{path} after Back: {:?}",
            lab.framed
        );
        // One that has already gone was in a picture taken before. An ad loads
        // address after address, and one word about its site is enough.
        let late = format!("http://127.0.0.2:{}", lab.port);
        lab.page(&format!(
            "for (let n = 0; n < 3; n++) {{ const f = document.createElement('iframe'); f.src = '{late}/late?' + n; document.body.append(f); setTimeout(() => f.remove(), 100) }}"
        ))?;
        let known = |lab: &Lab| lab.framed.iter().filter(|at| **at == late).count();
        lab.settle(|lab| known(lab) > 0);
        lab.rest(Duration::from_millis(300));
        ensure!(
            known(lab) == 1,
            "{path}: frames that did not stay: {:?}",
            lab.framed
        );
    }
    // The user goes back in the page, and not when only a frame does.
    lab.open("second")?;
    lab.page(
        "const f = document.createElement('iframe'), then = go => f.onload = () => setTimeout(go, 50); \
         f.src = '/second?one'; document.body.append(f); \
         then(() => { then(() => { f.onload = null; history.back() }); f.contentWindow.location = '/second?two' })",
    )?;
    let went = |e: &Event| matches!(e, Event::History).then_some(());
    let back = lab.wait("", Duration::from_secs(1), went);
    let at = lab.page("return frames[0].location.search")?;
    ensure!(at == "\"?one\"", "the frame did not go back: {at}");
    ensure!(back.is_err(), "a frame that goes back counts as the user");
    // It says nothing when Back shows it again, and is asked all the same.
    lab.open("boxed")?;
    for case in ["at first", "after Back"] {
        let seen = lab.check(Duration::from_secs(20))?;
        ensure!(seen.field && seen.shown, "a frame {case}: {seen:?}");
        lab.open("second")?;
        lab.view.back();
        lab.loaded()?;
    }
    for path in ["object", "embed"] {
        lab.open(path)?;
        ensure!(
            lab.framed.iter().any(|at| at.starts_with(&other)),
            "{path}: {:?}",
            lab.framed
        );
        ensure!(lab.check(Duration::from_secs(20))?.foreign, "{path}");
    }
    lab.open("second")?;
    ensure!(lab.framed.is_empty(), "the frames of the page before");
    Ok(())
}

/// The control that the user was asked about, and no other one.
fn controls(lab: &mut Lab) -> Result<()> {
    let page = |lab: &mut Lab| {
        lab.open("second")?;
        lab.page(
        "document.body.insertAdjacentHTML('beforeend', '<button id=pay onclick=\"document.title += 1\"><svg><title>Eye</title></svg> Show\\n   password</button><label>Your name <input id=name></label><input type=submit id=send value=Send aria-label=Search>\
         <p onclick=\"event.preventDefault(); document.title += 1\"><a id=away href=\"/next?q=1\"><b id=inner>Next</b></a></p>\
         <form id=form action=\"/save\" onsubmit=\"event.preventDefault(); document.title += 1\"><input name=action><input name=getAttribute><button id=save>Save</button><button id=other formaction=\"/other\">Other</button><button id=plain type=button>Plain</button></form>'); \
         document.querySelectorAll = () => [document.body]; HTMLElement.prototype.click = () => {}",
        )
    };
    page(lab)?;
    let look =
        |lab: &mut Lab, selector: &str| lab.action(&json!({"action":"look", "selector":selector}));
    let port = lab.port;
    let at = |path: &str| format!("http://127.0.0.1:{port}{path}");
    for (selector, seen) in [
        ("#pay", json!(["button", "Show password · Eye", "", false])),
        ("#name", json!(["text field", "Your name", "", false])),
        ("#send", json!(["button", "Send · Search", "", false])),
        ("#away", json!(["link", "Next", at("/next?q=1"), false])),
        ("#inner", json!(["", "Next", at("/next?q=1"), false])),
        ("#save", json!(["button", "Save", at("/save"), true])),
        ("#other", json!(["button", "Other", at("/other"), true])),
        ("#plain", json!(["button", "Plain", "", false])),
    ] {
        let found = look(lab, selector)?;
        let found = json!([found["kind"], found["label"], found["to"], found["sends"]]);
        ensure!(found == seen, "{selector}: {found}");
    }
    ensure!(look(lab, "#none")?["error"].is_string());
    let click =
        |selector: &str, look: &Value| json!({"action":"click", "selector":selector, "look":look});
    for (selector, change) in [
        ("#pay", "pay.outerHTML = pay.outerHTML"),
        ("#pay", "pay.innerText = 'Delete everything'"),
        ("#pay", "pay.setAttribute('aria-label', 'Search')"),
        ("#away", "away.href = '/next?q=2'"),
        ("#inner", "away.href = 'https://elsewhere.test/'"),
        ("#save", "form.setAttribute('action', '/delete')"),
        ("#save", "save.setAttribute('formaction', '/remove')"),
        ("#plain", "plain.type = 'submit'"),
    ] {
        let seen = look(lab, selector)?;
        let before = lab.page("return document.title")?;
        lab.page(change)?;
        let answer = lab.action(&click(selector, &seen))?;
        let error = answer["error"].as_str().unwrap_or_default();
        ensure!(error.contains("changed after"), "{change}: {answer}");
        ensure!(
            lab.page("return document.title")? == before,
            "{change}: clicked"
        );
    }
    // An agent that needs no question names the control itself.
    let free = |selector: &str| json!({"action":"click", "selector":selector, "free":true});
    let before = lab.page("return document.title")?;
    ensure!(lab.action(&free("#pay"))?["clicked"] == true);
    ensure!(
        lab.page("return document.title")? != before,
        "no free click"
    );
    let named = json!({"action":"click", "selector":"#pay", "look":null});
    ensure!(lab.action(&named)?["error"].is_string(), "nobody saw it");
    lab.page("document.body.insertAdjacentHTML('beforeend', '<input id=secret type=password>')")?;
    for action in ["click", "type"] {
        let request = json!({"action":action, "selector":"#name", "text":"hello", "free":true});
        let answer = lab.action(&request)?;
        let error = answer["error"].as_str().unwrap_or_default();
        ensure!(error.contains("password field"), "{action}: {answer}");
    }
    // Also one that only watch.js can see.
    for mode in ["open", "closed"] {
        page(lab)?;
        lab.page(&format!("const box = document.createElement('div'); document.body.append(box); box.attachShadow({{mode:'{mode}'}}).innerHTML = '<input type=password>'"))?;
        let answer = lab.action(&free("#pay"))?;
        let error = answer["error"].as_str().unwrap_or_default();
        ensure!(error.contains("password field"), "{mode}: {answer}");
    }
    page(lab)?;
    for selector in ["#pay", "#away", "#save"] {
        let seen = look(lab, selector)?;
        let before = lab.page("return document.title")?;
        ensure!(lab.action(&click(selector, &seen))?["clicked"] == true);
        ensure!(
            lab.page("return document.title")? != before,
            "{selector}: no click"
        );
        // One yes is one click.
        ensure!(lab.action(&click(selector, &seen))?["error"].is_string());
    }
    Ok(())
}

/// No agent clicks beside a password field in a closed shadow root, and every
/// other page with such a root stays open. `all` is for a world that can look
/// into each one, however the page made it.
fn roots(lab: &mut Lab, all: bool) -> Result<()> {
    const PASSWORD: &str = "<input type=password>";
    let closed = |at: &str, inside: &str| {
        format!("{at}.attachShadow({{mode: 'closed'}}).innerHTML = '{inside}'")
    };
    let plain = closed("box", PASSWORD);
    let nested = format!(
        "const root = box.attachShadow({{mode: 'closed'}}); root.innerHTML = '<p></p>'; {}",
        closed("root.firstChild", PASSWORD)
    );
    let framed = format!(
        "const f = document.createElement('iframe'); f.srcdoc = `<p></p><script>{}</script>`; box.append(f)",
        closed("document.querySelector(\"p\")", PASSWORD).replace('\'', "\"")
    );
    let html = format!(
        "box.setHTMLUnsafe?.('<p><template shadowrootmode=closed>{PASSWORD}</template></p>')"
    );
    // Nothing of initd runs yet in a frame that is still on its way.
    let borrowed = format!(
        "const f = document.createElement('iframe'); f.src = '/slow'; document.body.append(f); \
         f.contentWindow.Element.prototype.attachShadow.call(box, {{mode: 'closed'}}).innerHTML = '{PASSWORD}'"
    );
    for (case, path, script, everywhere, refused) in [
        ("a closed root", "second", plain, true, true),
        ("one in another", "second", nested, true, true),
        ("one in a frame", "second", framed, true, true),
        (
            "no password",
            "second",
            closed("box", "<input>"),
            true,
            false,
        ),
        ("one from HTML", "second", html, false, true),
        ("one of another window", "second", borrowed, false, true),
        (
            "one that came with the page",
            "rooted",
            String::new(),
            false,
            true,
        ),
    ] {
        if !everywhere && !all {
            continue;
        }
        lab.open(path)?;
        lab.page("document.body.insertAdjacentHTML('beforeend', '<button id=pay>Pay</button><div id=box></div>')")?;
        // WebKit has this since Safari 17.4.
        if case == "one from HTML" && lab.page("return 'setHTMLUnsafe' in box")? != "true" {
            continue;
        }
        lab.page(&script)?;
        lab.rest(Duration::from_millis(200));
        let answer = lab.action(&json!({"action":"click", "selector":"#pay", "free":true}))?;
        let error = answer["error"].as_str().unwrap_or_default();
        ensure!(
            error.contains("password field") == refused,
            "{case}: {answer}"
        );
        ensure!(refused || answer["clicked"] == true, "{case}: {answer}");
    }
    Ok(())
}

/// What no agent gets from a page or does there, also in a mode that never asks.
fn limits(lab: &mut Lab) -> Result<()> {
    lab.open("second?token=made-up")?;
    lab.page(
        "document.body.insertAdjacentHTML('beforeend', '<style>.x{display:block;height:20px}</style>\
         <input id=note class=x><input id=card class=x autocomplete=cc-number><input id=pin class=x placeholder=\"One-time code\">\
         <input id=named class=x name=user_password><input id=fixed class=x readonly><button id=off class=x disabled>Off</button>\
         <button id=unseen class=x style=\"opacity:0\">Unseen</button><button id=none style=\"display:none\">None</button>\
         <input id=file class=x type=file><label id=pick class=x>File <input type=file style=\"display:none\"></label>\
         <div style=\"position:relative\"><button id=under class=x>Under</button><div style=\"position:absolute;inset:0\"></div></div>\
         <button id=pay class=x>Pay</button><div style=\"height:3000px\"></div>'); \
         document.onclick = e => { if (e.target.id) document.title += e.target.id }",
    )?;
    let before = lab.page("return document.title")?;
    for selector in [
        "#off", "#unseen", "#none", "#file", "#pick", "#under", ".x", "#gone",
    ] {
        let request = json!({"action":"click", "selector":selector, "free":true});
        let answer = lab.action(&request)?;
        ensure!(answer["error"].is_string(), "{selector}: {answer}");
    }
    ensure!(lab.page("return document.title")? == before, "clicked");
    let fill =
        |selector: &str| json!({"action":"type", "selector":selector, "text":"hello", "free":true});
    for selector in ["#card", "#pin", "#named", "#fixed", "#pay"] {
        let answer = lab.action(&fill(selector))?;
        ensure!(answer["error"].is_string(), "{selector}: {answer}");
        let value = lab.page(&format!(
            "return document.querySelector('{selector}').value"
        ))?;
        ensure!(value == "\"\"", "{selector}: {value}");
    }
    ensure!(lab.action(&fill("#note"))?["filled"] == true);
    ensure!(lab.page("return note.value")? == "\"hello\"", "no text");

    let read = lab.action(&json!({"action":"inspect"}))?;
    // The rest of an address can hold a key.
    let address = format!("http://127.0.0.1:{}/second", lab.port);
    ensure!(read["url"] == address.as_str(), "{}", read["url"]);
    let controls = read["controls"].as_array().context("No controls")?;
    let seen = |id: &str| controls.iter().any(|c| c["selector"] == id);
    ensure!(seen("#pay") && seen("#note") && !seen("#unseen") && !seen("#none"));
    ensure!(read["text"].as_str().is_some_and(|t| t.contains("Pay")));
    let request = json!({"action":"scroll", "x":0, "y":400});
    ensure!(lab.action(&request)?["y"] == 400);

    // The page has become another one that initd has not heard of yet.
    let known = lab.opened.clone();
    lab.page("history.pushState(0, '', '/next')")?;
    for request in [
        json!({"action":"inspect"}),
        json!({"action":"click", "selector":"#pay", "free":true}),
    ] {
        lab.opened.clone_from(&known);
        let answer = lab.action(&request)?;
        let error = answer["error"].as_str().unwrap_or_default();
        ensure!(error.contains("Page changed"), "another page: {answer}");
    }
    ensure!(lab.page("return document.title")? == before, "clicked");
    Ok(())
}

/// A page that an agent opens asks for the keyboard as soon as it is there.
fn opened_page(lab: &mut Lab) -> Result<()> {
    let process = Arc::new(());
    let agent = Agent {
        session: "opened".into(),
        provider: Provider::Claude,
        rights: Rights::of(Provider::Claude, "manual"),
        local: false,
    };
    lab.open("second")?;
    // The user has used the page before and is back in the chat.
    lab.press_mouse()?;
    let parent = lab.view.parent.clone();
    // SAFETY: as in `keyboard`.
    unsafe {
        let _: bool = msg_send![&lab.window, makeFirstResponder: &*parent];
    }
    let address = format!("http://127.0.0.1:{}/grabs", lab.port);
    lab.view.before_agent();
    lab.view
        .open_for(agent.clone(), Arc::downgrade(&process), &address);
    lab.loaded()?;
    // SAFETY: as in `keyboard`.
    let chat = |lab: &Lab| unsafe {
        let first: Option<Retained<AnyObject>> = msg_send![&lab.window, firstResponder];
        first.is_some_and(|first| ptr::addr_eq(&*first, &*parent))
    };
    let grabs = |lab: &mut Lab| -> Result<()> {
        lab.rest(Duration::from_millis(300));
        ensure!(
            lab.page("return document.activeElement.id")? == "\"a\"",
            "the page did not ask for the keyboard"
        );
        Ok(())
    };
    grabs(lab)?;
    // Back, Reload and the Agent switch end the lead. The user is still in the chat.
    lab.view.lead().end();
    grabs(lab)?;
    ensure!(!lab.key()? && chat(lab), "a key went to the opened page");
    // Tab and VoiceOver get the user into the page as well, and it goes anywhere again.
    lab.view.lead().take(agent, Arc::downgrade(&process), None);
    let stops = |lab: &Lab| lab.view.lead().stops(&address, "https://elsewhere.test/");
    ensure!(stops(lab), "an agent's page went elsewhere");
    lab.view.view.setHidden(false);
    lab.view.enter();
    ensure!(!chat(lab) && !stops(lab), "the user did not take over");
    lab.view.before_agent();
    grabs(lab)?;
    ensure!(!lab.key()? && chat(lab), "the page kept the keyboard");
    // The user goes on in the page. A real click also gives it the keyboard.
    lab.press_mouse()?;
    // SAFETY: as in `keyboard`.
    unsafe {
        let _: bool = msg_send![&lab.window, makeFirstResponder: &*lab.view.view];
    }
    ensure!(!lab.key()? && !chat(lab), "the user's own page lost a key");
    lab.view.lead().end();
    // The next page still counts as the agent's. The other checks start afresh.
    lab.open("second")?;
    lab.press_mouse()?;
    Ok(())
}

/// Whatever an agent does, the keys that the user presses reach the chat.
fn keyboard(lab: &mut Lab) -> Result<()> {
    lab.open("second")?;
    lab.page("document.body.insertAdjacentHTML('beforeend', '<input id=user><input id=note>')")?;
    let parent = lab.view.parent.clone();
    // SAFETY: the window and its content view are alive on the main thread.
    let chat = |lab: &Lab| unsafe {
        let first: Option<Retained<AnyObject>> = msg_send![&lab.window, firstResponder];
        first.is_some_and(|first| ptr::addr_eq(&*first, &*parent))
    };
    let act = |lab: &mut Lab, mut request: Value| -> Result<()> {
        let selector = &request["selector"];
        request["look"] = lab.action(&json!({"action":"look", "selector":selector}))?;
        lab.view.before_agent();
        let answer = lab.action(&request)?;
        ensure!(answer["error"].is_null(), "{request}: {answer}");
        Ok(())
    };
    // SAFETY: as above. The parent takes the keyboard like the chat does.
    let to_chat = |lab: &Lab| unsafe {
        let _: bool = msg_send![&lab.window, makeFirstResponder: &*parent];
    };
    lab.page("user.addEventListener('focus', () => setTimeout(() => note.focus(), 150))")?;
    lab.page("note.addEventListener('click', () => note.focus())")?;
    for request in [
        json!({"action":"type","selector":"#user","text":"hello"}),
        json!({"action":"click","selector":"#note"}),
    ] {
        to_chat(lab);
        act(lab, request.clone())?;
        // A key between the action and its end.
        ensure!(!lab.key()?, "{request}: initd kept a key");
        ensure!(chat(lab), "{request}: a key went to the page");
        // The page asks for it later.
        lab.page("note.blur(); setTimeout(() => user.focus(), 50)")?;
        lab.rest(Duration::from_millis(300));
        ensure!(
            !lab.key()? && chat(lab),
            "{request}: a later key went to the page"
        );
    }
    // After a click of the user the page has it.
    lab.press_mouse()?;
    lab.page("note.focus()")?;
    // SAFETY: as above.
    unsafe {
        let _: bool = msg_send![&lab.window, makeFirstResponder: &*lab.view.view];
    }
    ensure!(!lab.key()? && !chat(lab), "the user's own page lost a key");

    // Back in the chat, the user is not taken to a field that the page selects.
    let dialog = "setTimeout(() => { const d = document.createElement('dialog'); d.innerHTML = '<input>'; document.body.append(d); d.showModal() }, 300)";
    for then in ["setTimeout(() => user.focus(), 300)", dialog] {
        lab.press_mouse()?;
        fill::hand(&lab.view);
        lab.page(&format!("note.focus(); {then}"))?;
        ensure!(!chat(lab), "{then}: too early");
        // It only takes the keyboard from a window that has it, unlike this one.
        lab.view.focus_parent();
        to_chat(lab);
        lab.rest(Duration::from_millis(700));
        ensure!(chat(lab), "{then}: the page took the keyboard");
    }
    // The same with a press beside the page, whatever gets it.
    lab.open("second")?;
    lab.press_mouse()?;
    fill::hand(&lab.view);
    lab.page("document.body.innerHTML = '<input id=user>'; setTimeout(() => user.focus(), 300)")?;
    fill::press_beside(&lab.view)?;
    to_chat(lab);
    lab.rest(Duration::from_millis(700));
    ensure!(chat(lab), "a press beside the page");
    // The user opens a slow address and goes on in the chat before it is there.
    let away: [fn(&WebView) -> Result<()>; 4] = [
        fill::press_beside,
        // It may not be on show before it is there.
        |view| {
            view.view.setHidden(true);
            fill::press_beside(view)
        },
        |view| {
            view.focus_parent();
            Ok(())
        },
        // With a shortcut or Tab, into the chat or a question of a page.
        |view| {
            view.stay_away();
            Ok(())
        },
    ];
    for go in away {
        lab.press_mouse()?;
        lab.view.user_opens();
        let slow = format!("http://127.0.0.1:{}/slow", lab.port);
        lab.view.navigate(&slow);
        go(&lab.view)?;
        to_chat(lab);
        lab.loaded()?;
        let there = lab.page("return document.activeElement.id")?;
        ensure!(there == "\"z\"", "the slow page selects nothing: {there}");
        ensure!(chat(lab), "a slow page took the keyboard");
    }
    // A press on what stands in front of the page is not for the page.
    lab.view.view.setHidden(true);
    lab.press_there()?;
    ensure!(lab.view.delegate.ivars().held.get(), "a page out of sight");
    lab.press_mouse()?;
    ensure!(!lab.view.delegate.ivars().held.get(), "a page on show");
    // Where the user types in the page, it stays theirs.
    fill::hand(&lab.view);
    lab.view.stay_away();
    ensure!(!lab.view.delegate.ivars().held.get(), "a page in use");
    ensure!(!chat(lab), "a page in use lost the keyboard");
    lab.view.focus_parent();
    Ok(())
}

/// Lets WebKit work for a moment.
fn turn() {
    // SAFETY: this is the main thread and nothing else runs its loop.
    unsafe {
        let turn: Retained<AnyObject> =
            msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.01_f64];
        let main: Retained<AnyObject> = msg_send![class!(NSRunLoop), mainRunLoop];
        let _: () = msg_send![&main, runUntilDate: &*turn];
    }
}

pub(crate) fn run() -> Result<()> {
    let dir = tempfile::tempdir()?;
    ensure!(
        shared::may_touch(Site::of("http://localhost/").as_ref(), Page::Clean)
            == Err(Refusal::Unreadable),
        "A site was open before the saved list"
    );
    shared::open(dir.path());
    let port = serve()?;
    let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(600., 500.));
    // SAFETY: plain AppKit set-up on the main thread. The window is never shown
    // and the app never becomes active.
    let (window, parent) = unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        const PROHIBITED: isize = 2;
        let _: bool = msg_send![&app, setActivationPolicy: PROHIBITED];
        const BUFFERED: usize = 2;
        let window: Retained<AnyObject> = msg_send![
            msg_send![class!(NSWindow), alloc],
            initWithContentRect: frame, styleMask: 0_usize, backing: BUFFERED, defer: false
        ];
        let _: () = msg_send![&window, setReleasedWhenClosed: false];
        let parent: Retained<NSView> = msg_send![&window, contentView];
        (window, parent)
    };
    let parent = &*parent as *const NSView as isize;
    let ctx = eframe::egui::Context::default();
    let mtm = MainThreadMarker::new().context("Not the main thread")?;
    let view = WebView::new(parent, dir.path(), ctx.clone(), true)?;
    view.view.setFrame(frame);
    let mut lab = Lab {
        view,
        window,
        port,
        serial: 0,
        opened: String::new(),
        said: vec![],
        framed: vec![],
    };
    let long = Duration::from_secs(20);

    dialogs::run(&mut lab, dir.path(), &ctx).context("Dialogs")?;
    tabs::run(&mut lab, dir.path(), &ctx).context("Tabs")?;
    cursor::run(&mut lab).context("Pointer")?;
    moves(&mut lab)?;
    keyboard(&mut lab)?;
    opened_page(&mut lab)?;
    probe(&mut lab)?;
    frames(&mut lab)?;
    controls(&mut lab)?;
    let sees = super::world(mtm).1;
    ensure!(
        sees || !objc2::available!(macos = 15.4),
        "WebKit no longer opens closed shadow roots"
    );
    roots(&mut lab, sees).context("Closed shadow roots")?;
    limits(&mut lab)?;

    lab.open("login")?;
    lab.quiet("an untouched login page")?;
    let seen = lab.check(long)?;
    ensure!(!seen.password && seen.field, "an empty field: {seen:?}");
    let hidden = "return typeof initdWatch + (window.webkit?.messageHandlers?.initd ? 1 : 0)";
    ensure!(
        lab.page(hidden)? == "\"undefined0\"",
        "the page sees the script"
    );
    for focus in ["note", "text", "rich", "user"] {
        lab.enter(focus, "hello")?;
    }
    lab.page("list.value = 'b'; list.dispatchEvent(new Event('input', {bubbles: true}))")?;
    lab.quiet("ordinary fields")?;
    ensure!(!lab.check(long)?.password, "ordinary fields were searched");

    for path in ["login", "login?no-store"] {
        lab.open(path)?;
        lab.enter("pass", "made-up-word")?;
        lab.closed("a typed password")?;
        lab.page("pass.type = 'text'")?;
        lab.open("second")?;
        lab.quiet("the next page")?;
        // The page itself goes back, as an agent's approved click could make it.
        lab.view
            .execute_as_page(0, "setTimeout(() => history.back(), 50)");
        lab.loaded()?;
        let shown = lab.page("return pass.type + ' ' + pass.value")?;
        ensure!(shown == "\"text made-up-word\"", "Back shows {shown}");
        ensure!(lab.said == [true], "{path}: Back said {:?}", lab.said);
        lab.closed("Back to a shown password")?;
        ensure!(lab.check(long)?.password, "Back was not searched");
        lab.view.forward();
        lab.loaded()?;
        ensure!(lab.said == [false], "Forward said {:?}", lab.said);
        ensure!(lab.locked("127.0.0.1"), "Forward opened the site");
    }

    for (case, before, focus) in [
        ("Show password first", "pass.type = 'text'", "pass"),
        ("an open shadow root", "", "opened"),
        (
            "Show password in a shadow root",
            "opened.nextSibling.click(); opened.type = 'text'",
            "opened",
        ),
        (
            "an ordinary field that was one for a password",
            "note.type = 'password'; note.type = 'text'",
            "note",
        ),
        ("a closed shadow root", "", "closed"),
        (
            "a page written anew",
            "document.open(); document.write('<input id=fresh type=password>'); document.close()",
            "fresh",
        ),
        (
            "a frame without an address",
            "const f = document.createElement('iframe'); document.body.append(f); \
             f.contentDocument.write('<input type=password>'); \
             window.field = f.contentDocument.querySelector('input')",
            "field",
        ),
        (
            "a frame that the page wrote",
            "const f = document.createElement('iframe'); f.srcdoc = '<input type=password>'; \
             f.onload = () => window.field = f.contentDocument.querySelector('input'); \
             document.body.append(f)",
            "field",
        ),
    ] {
        lab.open("login")?;
        lab.page(before)?;
        lab.rest(Duration::from_millis(100));
        lab.enter(focus, "made-up-word")?;
        lab.closed(case)?;
    }

    // What older systems use, also where there is something newer.
    let build = |lab: &mut Lab, world, open| -> Result<WebView> {
        let view = WebView::build(parent, dir.path(), ctx.clone(), true, world, open, mtm)?;
        view.view.setFrame(frame);
        Ok(std::mem::replace(&mut lab.view, view))
    };
    let newer = build(&mut lab, plain_world(mtm), true)?;
    roots(&mut lab, false).context("Closed shadow roots before macOS 15.4")?;
    if let Some(world) = private_world() {
        build(&mut lab, world, false)?;
        roots(&mut lab, true).context("Closed shadow roots before macOS 27")?;
    }
    // Where the script cannot look into a closed shadow root.
    build(&mut lab, plain_world(mtm), false)?;
    lab.open("login")?;
    lab.enter("closed", "made-up-word")?;
    lab.closed("a closed shadow root out of reach")?;
    lab.view = newer;

    // Fields that only the page's wording or its changes give away.
    for (case, before, focus) in [
        (
            "a field in place of the first one",
            "document.querySelector('button').click()",
            "swapped",
        ),
        (
            "a form drawn again with a plain field",
            "const form = later.form; press(() => form.innerHTML = '<input name=user><input id=drawn>')",
            "drawn",
        ),
        (
            "a field put there a moment later",
            "const at = swap.parentNode; press(() => { swap.remove(); \
             setTimeout(() => at.prepend(Object.assign(document.createElement('input'), {id: 'late'})), 50) })",
            "late",
        ),
        (
            "a plain field beside a hidden one",
            "press(() => { masked.style.display = 'none'; plain.style.display = '' })",
            "plain",
        ),
        ("a placeholder", "", "byplaceholder"),
        ("a label", "", "bylabel"),
        ("a label elsewhere", "", "bylabelled"),
    ] {
        lab.open("fields")?;
        lab.page(before)?;
        lab.rest(Duration::from_millis(200));
        lab.enter(focus, "made-up-word")?;
        lab.closed(case)?;
    }
    lab.open("fields")?;
    lab.page("later.form.innerHTML = '<input id=who name=username><input id=company>'")?;
    lab.page("document.querySelector('button').parentNode.innerHTML = '<input id=mail placeholder=Email>'")?;
    lab.rest(Duration::from_millis(100));
    for focus in [
        "email", "less", "reset", "seek", "fresh", "other", "who", "mail",
    ] {
        lab.enter(focus, "hello")?;
        lab.quiet(focus)?;
    }
    let seen = lab.check(long)?;
    ensure!(!seen.password && !seen.filled, "ordinary fields: {seen:?}");

    show::run(&mut lab).context("Show password")?;

    // What the page fills in closes that page, and never the site.
    for (path, fill) in [
        ("demo", ""),
        (
            "login",
            "pass.value = 'made-up-word'; pass.dispatchEvent(new Event('input', {bubbles: true}))",
        ),
        ("outer", ""),
        // The frame is still there, whatever it says about itself.
        ("around", ""),
    ] {
        lab.open(path)?;
        lab.page(fill)?;
        lab.rest(Duration::from_millis(400));
        let seen = lab.check(long)?;
        ensure!(seen.filled && !seen.password, "{path}: {seen:?}");
        // Also one in a frame, or an agent could click there.
        ensure!(seen.shown, "{path}: {seen:?}");
        lab.quiet(path)?;
        ensure!(
            !lab.locked("localhost"),
            "{path}: the site of the frame closed"
        );
    }
    lab.open("demo")?;
    lab.enter("pass", "made-up-word-too")?;
    lab.closed("a password typed over the one of the page")?;
    // A page copies what the user typed into a field that said nothing.
    lab.open("fields")?;
    lab.enter("other", "made-up-word")?;
    lab.quiet("a field that says nothing")?;
    lab.page("masked.value = other.value; other.value = ''")?;
    ensure!(lab.check(long)?.password, "a copied password was missed");

    // A page without scripts sends no events, so only the check can notice.
    lab.open("login?no-script")?;
    // SAFETY: the view lives here on the main thread, and nothing waits for this.
    unsafe {
        let focus = NSString::from_str("document.getElementById('pass').focus()");
        (lab.view.view).evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &focus,
            None,
            &lab.view.world,
            None,
        );
    }
    lab.rest(Duration::from_millis(100));
    lab.enter("", "made-up-word")?;
    ensure!(lab.said == [false], "a page without scripts sent events");
    ensure!(
        lab.check(long)?.password,
        "a page without scripts was missed"
    );
    lab.rest(Duration::from_millis(100));
    ensure!(
        lab.locked("127.0.0.1"),
        "a page without scripts left its site open"
    );

    // Another address was asked for just before this page came.
    lab.open("second")?;
    for n in 0..160 {
        lab.view
            .navigate(&format!("http://127.0.0.1:{port}/second?{n}"));
        lab.rest(Duration::from_millis(n % 20));
        lab.view.navigate(&format!("http://localhost:{port}/none"));
        lab.rest(Duration::from_millis(60));
        let shown = lab.page("return location.href")?;
        ensure!(
            shown.trim_matches('"') == lab.opened,
            "initd took {shown} for {}",
            lab.opened
        );
    }

    lab.open("asks")?;
    lab.page("document.querySelector('iframe').focus()")?;
    lab.rest(Duration::from_millis(100));
    lab.enter("", "made-up-word")?;
    lab.closed("a frame of another site")?;
    ensure!(lab.locked("localhost"), "the site of the frame stays open");

    lab.open("outer")?;
    lab.page("document.querySelector('iframe').remove()")?;
    ensure!(!lab.check(long)?.password, "a frame that is gone");

    lab.open("login")?;
    lab.view.execute_as_page(
        0,
        "setTimeout(() => { const end = Date.now() + 3000; while (Date.now() < end); }, 50)",
    );
    lab.rest(Duration::from_millis(200));
    ensure!(
        lab.check(Duration::from_secs(1)).is_err(),
        "a page that hangs was called clean"
    );

    lab.open("login")?;
    lab.enter("pass", "made-up-word")?;
    lab.closed("a password before a restart")?;
    // This tab has session-only cookies. One with saved cookies would also
    // leave them on this Mac, so only its last step runs here.
    super::password_entered("http://localhost/", "", false);
    shared::open(dir.path());
    ensure!(lab.locked("localhost"), "A restart opened the site");
    ensure!(
        !lab.locked("127.0.0.1"),
        "The name from a session-only tab was saved"
    );

    let view = WebView::new(parent, dir.path(), Default::default(), true)?;
    let address = format!("http://127.0.0.1:{port}/second");
    fn held(view: &WebView) -> &std::cell::Cell<bool> {
        &view.delegate.ivars().held
    }
    fn watched(view: &WebView) -> &std::cell::Cell<bool> {
        &view.delegate.ivars().watched
    }
    crate::ui::dock::check_tab(view, &address, held, watched, turn, parent, dir.path())
        .context("A tab with a web view")?;

    let view = WebView::new(parent, dir.path(), Default::default(), true)?;
    view.view.setFrame(frame);
    ads::run(&mut lab, dir.path(), view).context("Ads and trackers")?;

    let view = WebView::new(parent, dir.path(), Default::default(), true)?;
    view.view.setFrame(frame);
    fill::run(&mut lab, dir.path(), view).context("Choosing a login")
}
