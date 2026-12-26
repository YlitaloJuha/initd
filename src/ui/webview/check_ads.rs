//! Ads and trackers in the same hidden view. All web hosts here are made up. A
//! proxy in this process answers for them, so nothing leaves this Mac.
use super::super::{Shield, rules};
use super::*;
use crate::{
    blocklist::{self, Cover},
    store::Blocking,
};
use objc2_foundation::{NSArray, NSError};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char},
    io::Read,
    net::TcpStream,
    path::Path,
    ptr,
    rc::Rc,
    sync::{Arc, Mutex},
};

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> *mut AnyObject;
    fn nw_proxy_config_create_http_connect(
        endpoint: *mut AnyObject,
        tls: *mut AnyObject,
    ) -> *mut AnyObject;
}

/// The hosts and paths that WebKit asked for.
type Asked = Arc<Mutex<Vec<String>>>;

/// The head of a request, and no byte more, because a tunnel goes on after it.
fn head(mut socket: &TcpStream) -> std::io::Result<String> {
    let mut text = Vec::new();
    let mut byte = [0];
    while !text.ends_with(b"\r\n\r\n") {
        socket.read_exact(&mut byte)?;
        text.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

fn answer(mut socket: TcpStream, asked: &Asked) -> std::io::Result<()> {
    let mut request = head(&socket)?;
    if request.starts_with("CONNECT") {
        socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n")?;
        request = head(&socket)?;
    }
    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
    let host = request
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("host: ")
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    asked.lock().unwrap().push(format!("{host}{path}"));
    let (status, kind, body) = match path.split('?').next().unwrap_or_default() {
        "/page" => (
            "200 OK",
            "text/html",
            "<!doctype html><title>page</title>\
             <script src='http://x.ads.example/script.js'></script>\
             <script src='http://myads.example/script.js'></script>\
             <script src='http://good.ads.example/script.js'></script>\
             <script src='http://cdn.example/moved.js'></script>\
             <img src='http://ads.example:80/image.png'>\
             <iframe src='http://ads.example/frame'></iframe>\
             <iframe src='http://cdn.example/inner'></iframe>"
                .to_owned(),
        ),
        "/late" => {
            thread::sleep(Duration::from_millis(500));
            ("200 OK", "text/html", "<!doctype html><title>late</title>".to_owned())
        }
        "/inner" => (
            "200 OK",
            "text/html",
            "<!doctype html><img src='http://ads.example/within.png'>".to_owned(),
        ),
        "/real" => (
            "200 OK",
            "text/html",
            "<!doctype html><title>real</title>\
             <script src='http://static.hotjar.com/script.js'></script>\
             <script src='http://cdn.example/script.js'></script>"
                .to_owned(),
        ),
        "/none" => ("204 No Content", "text/plain", String::new()),
        "/moved.js" if host == "cdn.example" => ("302 Found\r\nLocation: http://ads.example/moved.js", "text/plain", String::new()),
        "/away" => ("302 Found\r\nLocation: http://ads.example/own", "text/plain", String::new()),
        "/own" => (
            "200 OK",
            "text/html",
            "<!doctype html><title>own</title><script src='http://cdn.ads.example/own.js'></script>"
                .to_owned(),
        ),
        _ => ("200 OK", "text/javascript", "window.ran = (window.ran ?? 0) + 1".to_owned()),
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn proxy(asked: Asked) -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            let asked = asked.clone();
            thread::spawn(move || answer(socket, &asked));
        }
    });
    Ok(port)
}

/// Sends all of this view's traffic to the proxy, which macOS 14 and later can.
pub(super) fn through(view: &WebView, port: u16) -> Result<()> {
    let port = CString::new(port.to_string())?;
    let host: &CStr = c"127.0.0.1";
    // SAFETY: plain calls on the main thread. Both functions hand over an object.
    unsafe {
        let end = nw_endpoint_create_host(host.as_ptr(), port.as_ptr());
        let proxy = Retained::from_raw(nw_proxy_config_create_http_connect(end, ptr::null_mut()))
            .context("No proxy")?;
        let list = NSArray::from_retained_slice(&[proxy]);
        let store = view.view.configuration().websiteDataStore();
        let _: () = msg_send![&store, setProxyConfigurations: &*list];
    }
    Ok(())
}

/// A short list with an exception, which the bundled one may not have.
fn short_list(lab: &mut Lab, folder: &Path, mtm: MainThreadMarker) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let url = objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(
        folder.to_str().context("folder")?,
    ));
    let store =
        unsafe { WKContentRuleListStore::storeWithURL(Some(&url), mtm) }.context("store")?;
    let made = Rc::new(RefCell::new(None));
    let kept = made.clone();
    let done = block2::RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
        // SAFETY: WebKit hands over a live list or nothing, on the main thread.
        kept.replace(unsafe { Retained::retain(list) });
    });
    let text = blocklist::rules_for("@good.ads.example\nads.example\n");
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str("short")),
            Some(&NSString::from_str(&text)),
            Some(&done),
        );
    }
    for _ in 0..500 {
        if let Some(list) = made.take() {
            rules::set(rules::Rules::Ready(list));
            return Ok(());
        }
        lab.rest(Duration::from_millis(10));
    }
    anyhow::bail!("The short list was not made")
}

struct Ads<'a> {
    lab: &'a mut Lab,
    asked: Asked,
}

impl Ads<'_> {
    fn visit(&mut self, address: &str) -> Result<Vec<String>> {
        self.asked.lock().unwrap().clear();
        self.lab.view.navigate(address);
        self.after()
    }
    fn after(&mut self) -> Result<Vec<String>> {
        self.lab.loaded()?;
        self.lab.rest(Duration::from_millis(250));
        let mut asked = self.asked.lock().unwrap().clone();
        asked.retain(|a| !a.ends_with("/favicon.ico"));
        asked.sort();
        asked.dedup();
        Ok(asked)
    }
    fn shield(&self, wanted: Shield) -> Result<()> {
        let shield = self.lab.view.shield();
        ensure!(shield == wanted, "{shield:?} instead of {wanted:?}");
        Ok(())
    }
}

const ALL: [&str; 9] = [
    "ads.example/frame",
    "ads.example/image.png",
    "ads.example/moved.js",
    "ads.example/within.png",
    "cdn.example/inner",
    "cdn.example/moved.js",
    "good.ads.example/script.js",
    "myads.example/script.js",
    "x.ads.example/script.js",
];
const CLEAN: [&str; 4] = [
    "cdn.example/inner",
    "cdn.example/moved.js",
    "good.ads.example/script.js",
    "myads.example/script.js",
];

fn with(page: &str, rest: &[&str]) -> Vec<String> {
    let mut all: Vec<_> = rest.iter().map(|s| s.to_string()).collect();
    all.push(page.to_owned());
    all.sort();
    all
}

pub(super) fn run(lab: &mut Lab, dir: &Path, view: WebView) -> Result<()> {
    let mtm = MainThreadMarker::new().context("Not the main thread")?;
    let asked = Asked::default();
    let port = proxy(asked.clone())?;
    through(&view, port)?;
    let _older = std::mem::replace(&mut lab.view, view);
    let mut ads = Ads { lab, asked };
    let blocked = Shield::Set(Cover::Blocked);

    // A page that initd shows itself, such as HTML in a chat, has no list.
    let news = "http://www.news.example/page";
    let asked = ads.visit(news)?;
    ensure!(
        asked == with("www.news.example/page", &ALL),
        "no list: {asked:?}"
    );
    ads.shield(Shield::Set(Cover::Off))?;

    // The bundled list, first made and then opened. An older one goes.
    let folder = dir.join("Rules");
    short_list(ads.lab, &folder, mtm)?;
    let mut blocking = Blocking::default();
    let real = "http://www.news.example/real";
    for case in ["The list was made", "The list was opened"] {
        rules::set(rules::Rules::Unused);
        let start = Instant::now();
        ads.lab.view.blocking(&blocking, dir);
        let called = start.elapsed();
        while matches!(rules::get(), rules::Rules::Loading) {
            ads.lab.rest(Duration::from_millis(1));
            ensure!(start.elapsed() < Duration::from_secs(20), "{case}: never");
        }
        ensure!(
            matches!(rules::get(), rules::Rules::Ready(_)),
            "{case}: failed"
        );
        println!(
            "{case} in {:?}, {called:?} of it in one go",
            start.elapsed()
        );
        let start = Instant::now();
        let asked = ads.visit(real)?;
        println!("  a page after that took {:?}", start.elapsed());
        ensure!(
            asked == with("www.news.example/real", &["cdn.example/script.js"]),
            "{case}: {asked:?}"
        );
        ads.shield(blocked)?;
        let kept = std::fs::read_dir(&folder)?.count();
        ensure!(kept == 1, "{case}: {kept} lists are kept");
    }

    // Nobody waits for a list that takes too long.
    for (state, shield) in [
        (rules::Rules::Loading, Shield::Late),
        (rules::Rules::Failed, Shield::Failed),
    ] {
        let waits = matches!(state, rules::Rules::Loading);
        rules::set(state);
        ads.asked.lock().unwrap().clear();
        let start = Instant::now();
        ads.lab.view.navigate(news);
        let waiting = ads.lab.view.delegate.ivars().waiting.borrow().is_some();
        ensure!(waiting == waits, "{shield:?}: waits {waiting}");
        let asked = ads.after()?;
        ensure!(asked.len() == ALL.len() + 1, "{shield:?}: {asked:?}");
        ensure!(
            !waits || start.elapsed() >= super::super::LIST_WAIT,
            "{shield:?}: {:?}",
            start.elapsed()
        );
        ads.shield(shield)?;
    }
    rules::set(rules::Rules::Loading);
    ads.lab.view.navigate(real);
    ads.lab.view.stop();
    ads.lab.rest(Duration::from_millis(1200));
    ensure!(ads.lab.opened == news, "A stopped page opened");

    short_list(ads.lab, &dir.join("Short"), mtm)?;
    let asked = ads.visit(news)?;
    ensure!(
        asked == with("www.news.example/page", &CLEAN),
        "blocked: {asked:?}"
    );
    ads.shield(blocked)?;

    // A listed site opens with its own files, also from a page that sent us there.
    let own = ["ads.example/own", "cdn.ads.example/own.js"];
    let asked = ads.visit("http://ads.example/own")?;
    ensure!(asked == own, "the site itself: {asked:?}");
    let asked = ads.visit("http://www.news.example/away")?;
    ensure!(
        asked == with("www.news.example/away", &own),
        "sent on: {asked:?}"
    );

    // A site of its own switch, and back from it to a page that is covered.
    blocking.allowed.insert("shop.example".into());
    ads.lab.view.blocking(&blocking, dir);
    ads.visit(news)?;
    let asked = ads.visit("http://www.shop.example/page")?;
    ensure!(
        asked == with("www.shop.example/page", &ALL),
        "allowed: {asked:?}"
    );
    ads.shield(Shield::Set(Cover::Allowed))?;
    ads.asked.lock().unwrap().clear();
    ads.lab.view.back();
    let asked = ads.after()?;
    ensure!(ads.lab.opened == news, "Back opened {}", ads.lab.opened);
    ensure!(
        !asked
            .iter()
            .any(|a| a.starts_with("ads.") || a.starts_with("x.")),
        "back: {asked:?}"
    );
    ads.shield(blocked)?;

    // The switch for this site reloads the page.
    blocking.allowed.insert("news.example".into());
    ads.lab.view.blocking(&blocking, dir);
    ads.asked.lock().unwrap().clear();
    ads.lab.view.reload();
    let asked = ads.after()?;
    ensure!(
        asked == with("www.news.example/page", &ALL),
        "reloaded: {asked:?}"
    );

    // Your own machine, and the switch for all.
    let asked = ads.visit("http://demo.test/page")?;
    ensure!(asked == with("demo.test/page", &ALL), "local: {asked:?}");
    ads.shield(Shield::Set(Cover::Local))?;

    // Another address may be asked for just before this page is there.
    let view = ads.lab.view.view.clone();
    ads.lab.view.navigate("http://www.other.example/late");
    ads.lab.settle(|lab| lab.view.shield() == blocked);
    let state = ads.lab.view.delegate.ivars();
    state.protect(&view, "http://demo.test/page");
    ads.lab.loaded()?;
    ads.shield(blocked)?;
    ads.visit("http://demo.test/page")?;

    // An address that brings no page leaves this one as it was.
    ads.lab.view.navigate("http://www.other.example/none");
    ads.lab.wait("no page", Duration::from_secs(20), |event| {
        matches!(event, Event::Loading(false)).then_some(())
    })?;
    ensure!(
        ads.lab.opened == "http://demo.test/page",
        "{}",
        ads.lab.opened
    );
    ads.shield(Shield::Set(Cover::Local))?;
    ads.asked.lock().unwrap().clear();
    ads.lab
        .page("new Image().src = 'http://ads.example/later.png'")?;
    ads.lab.rest(Duration::from_millis(300));
    let asked = ads.asked.lock().unwrap().clone();
    ensure!(
        asked == ["ads.example/later.png"],
        "after no page: {asked:?}"
    );
    blocking = Blocking::none();
    ads.lab.view.blocking(&blocking, dir);
    let asked = ads.visit(news)?;
    ensure!(
        asked == with("www.news.example/page", &ALL),
        "all off: {asked:?}"
    );
    Ok(())
}
