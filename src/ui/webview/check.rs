//! What the watch script notices in a real, hidden WebKit view. The pages and
//! passwords are made up and come from a server in this process. WebKit needs
//! the main thread, so `tests/webview.rs` calls this without a test harness.
#[path = "check_ads.rs"]
mod ads;
#[path = "check_fill.rs"]
mod fill;
#[path = "check_show.rs"]
mod show;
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
                    path if path.starts_with("/show/") => show::page(path).unwrap_or_default(),
                    "/login" => LOGIN.to_owned(),
                    "/filled" => FILLED.to_owned(),
                    "/fields" => FIELDS.to_owned(),
                    "/demo" => DEMO.to_owned(),
                    "/greedy" => fill::GREEDY.to_owned(),
                    "/slow" => {
                        thread::sleep(Duration::from_millis(700));
                        fill::GREEDY.to_owned()
                    }
                    "/hides" => HIDES.to_owned(),
                    "/inner" => INNER.to_owned(),
                    "/asks" => format!(
                        "<!doctype html><title>asks</title><iframe src='http://localhost:{port}/inner'></iframe>"
                    ),
                    "/around" => format!(
                        "<!doctype html><title>around</title><iframe src='http://localhost:{port}/hides'></iframe>"
                    ),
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

struct Lab {
    view: WebView,
    window: Retained<AnyObject>,
    port: u16,
    serial: u64,
    /// The address of the last page that opened.
    opened: String,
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
                    Event::Opened(ref address) => {
                        self.said.clear();
                        self.opened.clone_from(address);
                    }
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
        .map_err(|e| anyhow::anyhow!("{script}: {e}"))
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
        opened: String::new(),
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

    // Before macOS 27 the script cannot look into a closed shadow root.
    let older = WebView::build(parent, dir.path(), ctx, true, plain_world(mtm), mtm)?;
    older.view.setFrame(frame);
    let newer = std::mem::replace(&mut lab.view, older);
    lab.open("login")?;
    lab.enter("closed", "made-up-word")?;
    lab.closed("a closed shadow root before macOS 27")?;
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
    view.view.setFrame(frame);
    ads::run(&mut lab, dir.path(), view).context("Ads and trackers")?;

    let view = WebView::new(parent, dir.path(), Default::default(), true)?;
    view.view.setFrame(frame);
    fill::run(&mut lab, dir.path(), view).context("Choosing a login")
}
