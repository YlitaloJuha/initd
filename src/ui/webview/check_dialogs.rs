//! What a page and WebKit ask, in a real, hidden view. WebKit ends the process
//! when an answer is lost or comes twice, so coming to the end is a test too.
use super::super::dialogs::{GOING, Way};
use super::*;
use crate::ui::dock::nobody;
use crate::ui::webview::{Ask, Dialog, Said};
use std::{cell::Cell, fs, path::Path, rc::Rc};

/// "demo:made-up-word", the way a browser sends it.
pub(super) const KEY: &str = "Basic ZGVtbzptYWRlLXVwLXdvcmQ=";

pub(super) fn refuse(socket: &mut std::net::TcpStream) -> std::io::Result<()> {
    let body = "<!doctype html><title>refused</title>";
    write!(
        socket,
        "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"The bank\"\r\n\
         Content-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

pub(super) fn page(path: &str, port: u16) -> String {
    let body = match path.trim_start_matches("/ask/") {
        "early" => "<script>window.first = confirm('at once')</script>".to_owned(),
        "typed" => "<input id=pass type=password oninput=\"alert('typed')\">".to_owned(),
        "text" => "<input id=name><script>addEventListener('beforeunload', e => { if (document.getElementById('name').value) e.preventDefault() })</script>".to_owned(),
        "handler" => "<input id=name><script>onbeforeunload = () => document.getElementById('name').value ? 'unsaved' : undefined</script>".to_owned(),
        "file" => "<input id=one type=file><input id=many type=file multiple>".to_owned(),
        "picture" => format!("<img src='http://localhost:{port}/private?picture'>"),
        "private-frame" => format!("<iframe src='http://localhost:{port}/private?frame'></iframe>"),
        "own-picture" => "<img src='/private?picture'>".to_owned(),
        "frame" => format!("<iframe src='http://localhost:{port}/ask/early'></iframe>"),
        "same-frame" => "<iframe src='/ask/early'></iframe>".to_owned(),
        _ => String::new(),
    };
    format!("<!doctype html><title>asks</title>{body}")
}

const LONG: Duration = Duration::from_secs(20);

impl Lab {
    fn asked(&mut self, what: &str) -> Result<Dialog> {
        self.wait(what, LONG, |e| match e {
            Event::Dialog(dialog) => Some(dialog.clone()),
            _ => None,
        })
    }
    fn nothing_asked(&mut self, what: &str) -> Result<()> {
        let asked = self.wait("", Duration::from_millis(500), |e| match e {
            Event::Dialog(dialog) => Some(dialog.clone()),
            _ => None,
        });
        ensure!(asked.is_err(), "{what}: {asked:?}");
        Ok(())
    }
    /// Lets the page run something after this call has returned.
    fn later(&self, script: &str) {
        self.view
            .execute_as_page(0, &format!("(setTimeout(() => {{ {script} }}), 0)"));
    }
    fn type_name(&mut self) -> Result<()> {
        self.page("document.getElementById('name').value = 'hello'")?;
        self.view.used();
        Ok(())
    }
}

pub(super) fn run(lab: &mut Lab, dir: &Path, ctx: &eframe::egui::Context) -> Result<()> {
    messages(lab).context("messages")?;
    ways_out(lab, dir, ctx).context("ways_out")?;
    changed_destination(lab).context("navigation after a close request")?;
    stopped_with_edits(lab).context("Stop before leaving")?;
    leaving(lab).context("leaving")?;
    files(lab, dir).context("files")?;
    sign_in(lab).context("sign_in")?;
    // Without a word from the user a page learns no place, and nobody else is asked.
    lab.open("ask/none")?;
    lab.later("navigator.geolocation?.getCurrentPosition(() => window.place = 'told', () => window.place = 'refused')");
    let asked = lab.wait("", Duration::from_millis(1500), |e| match e {
        Event::Dialog(dialog) => Some(dialog.clone()),
        _ => None,
    });
    if let Ok(dialog) = asked {
        ensure!(
            dialog.ask == Ask::Permission("know your location"),
            "{dialog:?}"
        );
        lab.view.answer(dialog.id, Said::No);
        lab.rest(Duration::from_millis(300));
    }
    ensure!(
        lab.page("return window.place ?? ''")? != "\"told\"",
        "a place"
    );
    lab.open("second")
}

fn messages(lab: &mut Lab) -> Result<()> {
    let here = format!("http://127.0.0.1:{}", lab.port);
    let there = format!("http://localhost:{}", lab.port);
    lab.open("ask/none")?;
    let prompt = Ask::Prompt {
        default: "Anna".into(),
    };
    for (script, ask, said, result) in [
        ("alert('one')", Ask::Alert, Said::Yes, "undefined"),
        ("alert('one')", Ask::Alert, Said::No, "undefined"),
        ("confirm('one')", Ask::Confirm, Said::Yes, "true"),
        ("confirm('one')", Ask::Confirm, Said::No, "false"),
        (
            "prompt('one', 'Anna')",
            prompt.clone(),
            Said::Text("typed".into()),
            "typed",
        ),
        ("prompt('one', 'Anna')", prompt, Said::No, "null"),
    ] {
        lab.later(&format!(
            "window.result = 'none'; result = String({script})"
        ));
        let dialog = lab.asked(script)?;
        ensure!(dialog.ask == ask && dialog.text == "one", "{dialog:?}");
        ensure!(dialog.from == here, "{dialog:?}");
        // The page stands still, so an agent would wait for ever.
        lab.serial += 1;
        let id = lab.serial;
        lab.view.execute(id, "1");
        let ran = lab.wait("", Duration::from_millis(200), |e| {
            matches!(e, Event::Script(n, _) if *n == id).then_some(())
        });
        ensure!(ran.is_err(), "{script}: the page went on");
        lab.view.answer(dialog.id, said);
        // An old number reaches nobody.
        lab.view.answer(dialog.id, Said::Yes);
        let answer = lab.page("return window.result")?;
        ensure!(answer == format!("\"{result}\""), "{script}: {answer}");
    }

    // One while the page opens, and in frames.
    for (path, from) in [
        ("ask/early", &here),
        ("ask/frame", &there),
        ("ask/same-frame", &here),
    ] {
        lab.view.navigate(&format!("{here}/{path}"));
        let dialog = lab.asked(path)?;
        ensure!(
            dialog.text == "at once" && dialog.from == *from,
            "{dialog:?}"
        );
        lab.view.answer(dialog.id, Said::Yes);
        lab.wait(path, LONG, |e| {
            matches!(e, Event::Loading(false)).then_some(())
        })?;
    }

    // Many in a row, until the user has had enough.
    lab.open("ask/none")?;
    lab.later("window.count = 0; for (let n = 0; n < 6; n++) { alert('x'.repeat(5000)); count++ }");
    for n in 0..3 {
        let dialog = lab.asked("one of many")?;
        ensure!(dialog.again == (n > 0), "{n}");
        ensure!(dialog.text.len() == 2000, "{}", dialog.text.len());
        if n == 2 {
            lab.view.no_more_dialogs();
        }
        lab.view.answer(dialog.id, Said::No);
    }
    lab.nothing_asked("no more")?;
    ensure!(lab.page("return window.count")? == "6", "the page waits");
    lab.open("ask/none")?;
    lab.later("alert('the next page')");
    let dialog = lab.asked("the next page")?;
    ensure!(!dialog.again, "{dialog:?}");
    lab.view.answer(dialog.id, Said::Yes);

    // initd knows of a password before the message that the same key opens.
    lab.open("ask/typed")?;
    lab.view.delegate.ivars().held.set(false);
    lab.page("pass.focus()")?;
    // SAFETY: as in `Lab::enter`.
    unsafe {
        let _: bool = msg_send![&lab.window, makeFirstResponder: &*lab.view.view];
        let text = NSString::from_str("made-up-word");
        let end = NSRange::new(isize::MAX as usize, 0);
        let _: () = msg_send![&lab.view.view, insertText: &*text, replacementRange: end];
    }
    let dialog = lab.asked("typed")?;
    ensure!(lab.said.last() == Some(&true), "the message came first");
    ensure!(lab.locked("127.0.0.1"), "the message came before the lock");
    lab.view.answer(dialog.id, Said::Yes);
    Ok(())
}

/// Every way to leave a page with a message still open.
fn ways_out(lab: &mut Lab, dir: &Path, ctx: &eframe::egui::Context) -> Result<()> {
    let next = format!("http://127.0.0.1:{}/second", lab.port);
    type Out = fn(&WebView, &str);
    let ways: [(&str, Out); 5] = [
        ("an address", |view, to| view.navigate(to)),
        ("Back", |view, _| view.back()),
        ("Reload", |view, _| view.reload()),
        ("Stop", |view, _| view.stop()),
        ("closing", |view, _| {
            view.may_close();
        }),
    ];
    for (case, out) in ways {
        lab.open("second")?;
        lab.open("ask/none")?;
        lab.later("window.result = String(confirm('still open'))");
        let dialog = lab.asked(case)?;
        out(&lab.view, &next);
        lab.wait(case, LONG, |e| {
            matches!(e, Event::Answered(id) if *id == dialog.id).then_some(())
        })?;
        if ["Stop", "closing"].contains(&case) {
            ensure!(lab.page("return result")? == "\"false\"", "{case}");
        } else {
            lab.loaded().context(case)?;
        }
    }
    // A page that never stops asking cannot keep the user from going elsewhere.
    for (case, script) in [
        ("again and again", "setInterval(() => alert('stay'), 1)"),
        ("many", "for (let n = 0; n < 30; n++) alert('stay')"),
    ] {
        for (way, out) in [ways[0], ways[2]] {
            lab.open("ask/none")?;
            lab.view.used();
            lab.later(script);
            lab.asked(case)?;
            out(&lab.view, &next);
            lab.loaded().with_context(|| format!("{case}, {way}"))?;
            // The next page may ask again.
            lab.later("alert('there')");
            let dialog = lab.asked("the next page")?;
            ensure!(dialog.text == "there" && !dialog.again, "{dialog:?}");
            lab.view.answer(dialog.id, Said::Yes);
        }
    }
    // It says something again if it stays, also where the address is no other page.
    lab.open("ask/text")?;
    lab.type_name()?;
    lab.view.navigate(&next);
    let dialog = lab.asked("leaving")?;
    lab.view.answer(dialog.id, Said::No);
    lab.rest(Duration::from_millis(300));
    lab.later("alert('still here')");
    let dialog = lab.asked("a page that stays")?;
    ensure!(dialog.text == "still here", "{dialog:?}");
    lab.view.answer(dialog.id, Said::Yes);
    lab.page("document.getElementById('name').value = ''; onhashchange = () => alert('inside')")?;
    let inside = format!("{}#below", lab.opened);
    lab.view.navigate(&inside);
    let dialog = lab.asked("a place inside the page")?;
    ensure!(dialog.text == "inside", "{dialog:?}");
    lab.view.answer(dialog.id, Said::Yes);
    // No page came after all: an empty answer, a file, nobody there, a port that
    // WebKit refuses, a stop.
    let host = format!("http://127.0.0.1:{}", lab.port);
    for (case, to) in [
        ("nothing", format!("{host}/none")),
        ("a file", format!("{host}/file")),
        ("nothing after a redirect", format!("{host}/redirect?/none")),
        ("nobody there", format!("http://{}/", nobody()?)),
        ("a blocked port", "http://127.0.0.1:1/".to_owned()),
        ("Stop", format!("{host}/slow")),
    ] {
        lab.open("ask/none")?;
        lab.view.navigate(&to);
        lab.rest(Duration::from_millis(100));
        if case == "Stop" {
            lab.view.stop();
        }
        let going = |lab: &Lab| lab.view.delegate.ivars().dialogs.going.get().is_some();
        lab.settle(|lab| !going(lab));
        ensure!(!going(lab), "{case}: the page stays silent");
        lab.later("alert('still open')");
        let dialog = lab.asked(case)?;
        lab.view.answer(dialog.id, Said::Yes);
    }
    // A site that takes long does not keep the page silent for ever.
    lab.view.delegate.ivars().goes(&next);
    lab.later("alert('too early')");
    lab.nothing_asked("a page on its way out")?;
    let before = Instant::now().checked_sub(GOING);
    lab.view.delegate.ivars().dialogs.going.set(before);
    lab.later("alert('late')");
    let dialog = lab.asked("a slow site")?;
    ensure!(dialog.text == "late", "{dialog:?}");
    lab.view.answer(dialog.id, Said::Yes);
    // Only so many wait, and every one of the rest gets its no.
    lab.open("ask/none")?;
    let said = Rc::new(Cell::new(0));
    for _ in 0..20 {
        let said = said.clone();
        let way = Way::Leave(Box::new(move |yes| {
            said.set(said.get() + 1 + 99 * i32::from(yes))
        }));
        let state = lab.view.delegate.ivars();
        state.ask(Ask::Permission("use your camera"), "", next.clone(), way);
    }
    ensure!(said.get() == 12, "{} at once", said.get());
    lab.view.delegate.ivars().settle();
    ensure!(said.get() == 20, "{} answers", said.get());
    // The tab goes, and the answer with it.
    let parent = &*lab.view.parent as *const NSView as isize;
    let extra = WebView::new(parent, dir, ctx.clone(), true)?;
    let kept = std::mem::replace(&mut lab.view, extra);
    lab.open("ask/none")?;
    lab.later("confirm('a tab that closes')");
    lab.asked("a tab that closes")?;
    lab.view = kept;
    lab.rest(Duration::from_millis(300));
    Ok(())
}

/// An earlier close must not be delivered to a new navigation. Exercise both
/// a pending reply from WebKit and an answer waiting for the UI to poll it.
fn changed_destination(lab: &mut Lab) -> Result<()> {
    for (filled, queued) in [(false, false), (true, false), (false, true)] {
        lab.open("ask/text")?;
        if filled {
            lab.type_name()?;
        } else {
            lab.view.used();
        }
        ensure!(!lab.view.may_close(), "expected an asynchronous close");
        if queued {
            let end = Instant::now() + LONG;
            let events = &lab.view.delegate.ivars().events;
            while !events.borrow().iter().any(|e| matches!(e, Event::Close)) {
                ensure!(Instant::now() < end, "no close to supersede");
                turn();
            }
        }
        let next = format!("http://127.0.0.1:{}/second", lab.port);
        lab.view.navigate(&next);
        let dialog = lab.wait("the latest navigation", LONG, |event| match event {
            Event::Dialog(d) => Some(Ok(Some(d.clone()))),
            Event::Opened(address) if address == &next => Some(Ok(None)),
            Event::Close => Some(Err(anyhow::anyhow!(
                "a superseded close reached the new navigation (queued: {queued})"
            ))),
            _ => None,
        })??;
        if filled {
            let dialog = dialog.context("left without asking about the edit")?;
            ensure!(
                dialog.ask == Ask::Leave { closes: false },
                "stale close dialog: {dialog:?}"
            );
            lab.view.answer(dialog.id, Said::No);
            ensure!(
                lab.page("return document.getElementById('name').value")? == "\"hello\"",
                "the edit was lost"
            );
            lab.page("document.getElementById('name').value = ''")?;
        } else {
            ensure!(dialog.is_none(), "unexpected question");
            lab.wait("the end of the new navigation", LONG, |event| {
                matches!(event, Event::Loading(false)).then_some(())
            })?;
        }
    }
    Ok(())
}

/// Stop before WebKit has asked about leaving a page with unsaved edits.
fn stopped_with_edits(lab: &mut Lab) -> Result<()> {
    lab.open("ask/text")?;
    lab.type_name()?;
    let page = lab.opened.clone();
    let next = format!("http://127.0.0.1:{}/second", lab.port);
    for blocked in [false, true] {
        lab.view.navigate(&next);
        if blocked {
            // An address on a blocked port also stops the previous request.
            lab.view.navigate("http://127.0.0.1:1/");
        } else {
            lab.view.stop();
        }
        lab.wait("a stopped request", LONG, |event| match event {
            Event::Loading(false) if !blocked => Some(Ok(())),
            Event::Error(e) if blocked && e == super::super::BLOCKED_PORT => Some(Ok(())),
            Event::Dialog(_) | Event::Opened(_) | Event::Error(_) => {
                Some(Err(anyhow::anyhow!("after Stop: {event:?}")))
            }
            _ => None,
        })??;
        // The blocked-port error can arrive before WebKit finishes cancelling.
        let end = Instant::now() + LONG;
        while unsafe { lab.view.view.isLoading() } {
            ensure!(Instant::now() < end, "WebKit is still loading after Stop");
            turn();
        }
        ensure!(
            lab.opened == page
                && lab.page("return document.getElementById('name').value")? == "\"hello\"",
            "Stop lost an edit"
        );
    }
    lab.view.navigate(&next);
    let question = lab.asked("leaving after Stop")?;
    ensure!(question.ask == Ask::Leave { closes: false } && question.from == page);
    lab.view.answer(question.id, Said::No);
    lab.page("document.getElementById('name').value = ''")?;
    Ok(())
}

fn leaving(lab: &mut Lab) -> Result<()> {
    let away = format!(
        "http://127.0.0.1:{}/redirect?/redirect?/second?left",
        lab.port
    );
    for path in ["ask/text", "ask/handler"] {
        lab.open(path)?;
        let page = lab.opened.clone();
        // Nobody has used the page, so it has nothing to say.
        lab.page("document.getElementById('name').value = 'from the page'")?;
        lab.view.navigate(&away);
        lab.loaded()?;
        ensure!(lab.opened.ends_with("second?left"), "{}", lab.opened);

        type Go = fn(&mut Lab, &str);
        let ways: [(&str, Go); 4] = [
            ("the address", |lab, to| lab.view.navigate(to)),
            ("a link", |lab, to| {
                lab.later(&format!("location.href = '{to}'"))
            }),
            ("Reload", |lab, _| lab.view.reload()),
            ("Back", |lab, _| lab.view.back()),
        ];
        for (case, go) in ways {
            for leave in [false, true] {
                lab.open("second")?;
                lab.open(path)?;
                lab.type_name()?;
                go(lab, &away);
                let dialog = lab.asked(case)?;
                ensure!(
                    dialog.ask == Ask::Leave { closes: false },
                    "{case}: {dialog:?}"
                );
                ensure!(dialog.from == page, "{case}: {dialog:?}");
                // It is only a question. The page goes on behind it.
                lab.page("return 1")?;
                lab.view
                    .answer(dialog.id, if leave { Said::Yes } else { Said::No });
                if leave {
                    // Asked once, also where the site sends the page on.
                    let again = lab.wait(case, LONG, |e| match e {
                        Event::Dialog(_) => Some(true),
                        Event::Opened(_) => Some(false),
                        _ => None,
                    })?;
                    ensure!(!again, "{case}: asked twice");
                    lab.wait(case, LONG, |e| {
                        matches!(e, Event::Loading(false)).then_some(())
                    })?;
                } else {
                    let error = lab.wait("", Duration::from_millis(500), |e| {
                        matches!(e, Event::Error(_) | Event::Opened(_)).then(|| format!("{e:?}"))
                    });
                    ensure!(error.is_err(), "{case}: {error:?}");
                    let text = lab.page("return document.getElementById('name').value")?;
                    ensure!(text == "\"hello\"", "{case}: {text}");
                    lab.page("document.getElementById('name').value = ''")?;
                }
            }
        }

        // A place inside the page.
        lab.open(path)?;
        lab.type_name()?;
        lab.page("location.hash = 'below'; history.pushState(null, '', '/pushed')")?;
        lab.nothing_asked("a place inside the page")?;
        lab.page("history.back()")?;
        lab.nothing_asked("back inside the page")?;

        // The tab closes only with a yes.
        for close in [false, true] {
            ensure!(!lab.view.may_close(), "closed without a question");
            let dialog = lab.asked("closing")?;
            ensure!(dialog.ask == Ask::Leave { closes: true }, "{dialog:?}");
            lab.view
                .answer(dialog.id, if close { Said::Yes } else { Said::No });
            let closes = lab.wait("", Duration::from_millis(300), |e| {
                matches!(e, Event::Close).then_some(())
            });
            ensure!(closes.is_ok() == close, "{close}");
        }
        lab.page("document.getElementById('name').value = ''")?;
        ensure!(!lab.view.may_close(), "it was not asked");
        lab.wait("an empty page", LONG, |e| {
            matches!(e, Event::Close).then_some(())
        })?;
        // One that hangs cannot keep the tab.
        lab.later("const end = Date.now() + 2500; while (Date.now() < end);");
        lab.rest(Duration::from_millis(200));
        let since = Instant::now();
        ensure!(!lab.view.may_close(), "it was not asked");
        lab.wait("a page that hangs", LONG, |e| {
            matches!(e, Event::Close).then_some(())
        })?;
        ensure!(
            since.elapsed() < Duration::from_secs(2),
            "it waited for the page"
        );
        lab.rest(Duration::from_secs(2));
        lab.open("second")?;
        ensure!(lab.view.may_close(), "a page that nobody used");
    }
    Ok(())
}

fn files(lab: &mut Lab, dir: &Path) -> Result<()> {
    let file = dir.join("made up ä.txt");
    fs::write(&file, "hello from a file")?;
    for (id, many) in [("one", false), ("many", true)] {
        lab.open("ask/file")?;
        for by_user in [false, true] {
            // An agent's click comes after the one of the user.
            lab.press_mouse()?;
            if !by_user {
                lab.view.before_agent();
            }
            lab.view
                .execute_as_page(0, &format!("(document.getElementById('{id}').click(), 0)"));
            let dialog = lab.asked("a file")?;
            let ask = Ask::Files {
                many,
                folders: false,
                by_user,
            };
            ensure!(dialog.ask == ask, "{dialog:?}");
            // The page goes on behind it.
            lab.page("return 1")?;
            let said = if by_user {
                Said::Files(vec![file.clone()])
            } else {
                Said::No
            };
            lab.view.answer(dialog.id, said);
            lab.rest(Duration::from_millis(300));
            let names = lab.page(&format!(
                "return [...document.getElementById('{id}').files].map(f => f.name.normalize()).join()"
            ))?;
            let expected = if by_user {
                "\"made up ä.txt\""
            } else {
                "\"\""
            };
            ensure!(names == expected, "{id}: {names}");
        }
        lab.page(&format!(
            "document.getElementById('{id}').files[0].text().then(t => window.read = t)"
        ))?;
        lab.rest(Duration::from_millis(300));
        ensure!(lab.page("return window.read")? == "\"hello from a file\"");
    }
    Ok(())
}

fn sign_in(lab: &mut Lab) -> Result<()> {
    let private = format!("http://127.0.0.1:{}/private?", lab.port);
    let asks = |again| Ask::SignIn {
        secure: true,
        again,
    };
    let sign = |password: &str| Said::SignIn {
        name: "demo".into(),
        password: password.into(),
    };
    // A picture from elsewhere must not ask in the name of its host.
    lab.open("ask/picture")?;
    lab.nothing_asked("a picture from another host")?;
    lab.open("ask/private-frame")?;
    lab.nothing_asked("a frame from another host")?;

    lab.open("second")?;
    lab.view.navigate(&format!("{private}no"));
    let dialog = lab.asked("a sign-in")?;
    ensure!(dialog.ask == asks(false), "{dialog:?}");
    ensure!(private.starts_with(&dialog.from), "{dialog:?}");
    // The words of the server are not passed on.
    ensure!(dialog.text.is_empty(), "{dialog:?}");
    lab.view.answer(dialog.id, Said::No);
    lab.loaded()?;
    ensure!(lab.page("return document.title")? == "\"refused\"");

    lab.view.navigate(&format!("{private}yes"));
    let dialog = lab.asked("a second sign-in")?;
    lab.view.answer(dialog.id, sign("wrong"));
    let dialog = lab.asked("a wrong password")?;
    ensure!(dialog.ask == asks(true), "{dialog:?}");
    lab.view.answer(dialog.id, sign("made-up-word"));
    lab.loaded()?;
    ensure!(lab.page("return document.title")? == "\"second\"");
    // The pictures of the site need no question of their own.
    lab.open("ask/own-picture")?;
    lab.nothing_asked("a picture of the same site")
}
