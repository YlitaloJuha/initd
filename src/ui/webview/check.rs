//! What the watch script notices in a real, hidden WebKit view. The pages and
//! passwords are made up and come from a server in this process. WebKit needs
//! the main thread, so `tests/webview.rs` calls this without a test harness.
use super::{Event, Seen, WebView, plain_world};
use crate::shared::{self, Page, Refusal, Site};
use anyhow::{Context as _, Result, ensure};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_app_kit::NSView;
use objc2_foundation::{MainThreadMarker, NSPoint, NSRange, NSRect, NSSize, NSString};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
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
// Fills itself a moment after it has loaded, without any event.
const FILLED: &str = r#"<!doctype html><input id=pass type=password>
<script>setTimeout(() => pass.value = "made-up-word", 100)</script>"#;

fn serve() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for mut socket in listener.incoming().flatten() {
            thread::spawn(move || -> std::io::Result<()> {
                let mut request = BufReader::new(socket.try_clone()?).lines();
                let line = request.next().transpose()?.unwrap_or_default();
                while request.next().transpose()?.is_some_and(|l| !l.is_empty()) {}
                let path = line.split(' ').nth(1).unwrap_or_default();
                let body = match path.split('?').next().unwrap_or_default() {
                    "/login" => LOGIN.to_owned(),
                    "/filled" => FILLED.to_owned(),
                    "/outer" => format!(
                        "<!doctype html><title>outer</title><iframe src='http://localhost:{port}/filled'></iframe>"
                    ),
                    _ => "<!doctype html><title>second</title><p>second page</p>".to_owned(),
                };
                let store = if path.contains("no-store") {
                    "Cache-Control: no-store\r\n"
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

struct Lab {
    view: WebView,
    window: Retained<AnyObject>,
    port: u16,
    serial: u64,
    /// What the watch script said since the last page opened.
    said: Vec<bool>,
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
                    Event::Opened(_) => self.said.clear(),
                    Event::Watch { password } => self.said.push(password),
                    _ => {}
                }
                if let Some(found) = done(&event) {
                    return Ok(found);
                }
            }
            ensure!(Instant::now() < end, "Timed out: {what}");
            // SAFETY: this is the main thread and nothing else runs its loop.
            unsafe {
                let turn: Retained<AnyObject> =
                    msg_send![class!(NSDate), dateWithTimeIntervalSinceNow: 0.01_f64];
                let main: Retained<AnyObject> = msg_send![class!(NSRunLoop), mainRunLoop];
                let _: () = msg_send![&main, runUntilDate: &*turn];
            }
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
            shared::let_in_again(&Site::of(&format!("http://{host}/")).unwrap());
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
            .execute(id, &format!("(() => {{ {script} }})() ?? null"));
        self.wait(script, Duration::from_secs(20), |e| match e {
            Event::Script(n, answer) if *n == id => Some(answer.clone()),
            _ => None,
        })?
        .map_err(anyhow::Error::msg)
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
        self.page(&format!("{focus}.focus()"))?;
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
        said: vec![],
    };
    let long = Duration::from_secs(20);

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
        lab.view.execute(0, "setTimeout(() => history.back(), 50)");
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
    ] {
        lab.open("login")?;
        lab.page(before)?;
        lab.rest(Duration::from_millis(100));
        lab.enter(focus, "made-up-word")?;
        lab.closed(case)?;
    }

    // Before macOS 27 the script cannot look into a closed shadow root.
    let older = WebView::build(parent, dir.path(), ctx, true, plain_world(mtm), mtm)?;
    older.view.setFrame(frame);
    let newer = std::mem::replace(&mut lab.view, older);
    lab.open("login")?;
    lab.enter("closed", "made-up-word")?;
    lab.closed("a closed shadow root before macOS 27")?;
    lab.view = newer;

    lab.open("login")?;
    lab.page("pass.value = 'made-up-word'")?;
    lab.quiet("a value set by the page")?;
    ensure!(
        lab.check(long)?.password,
        "a value set by the page was missed"
    );
    lab.rest(Duration::from_millis(100));
    lab.closed("a value set by the page")?;

    lab.open("outer")?;
    lab.rest(Duration::from_millis(400));
    lab.quiet("a frame that fills itself")?;
    ensure!(
        lab.check(long)?.password,
        "a frame of another site was missed"
    );
    lab.rest(Duration::from_millis(100));
    lab.closed("a frame of another site")?;
    ensure!(lab.locked("localhost"), "the site of the frame stays open");

    lab.open("outer")?;
    lab.page("document.querySelector('iframe').remove()")?;
    ensure!(!lab.check(long)?.password, "a frame that is gone");

    lab.open("login")?;
    lab.view.execute(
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
    shared::open(dir.path());
    ensure!(lab.locked("127.0.0.1"), "A restart opened the site");
    ensure!(!lab.locked("localhost"), "A restart closed another site");
    Ok(())
}
