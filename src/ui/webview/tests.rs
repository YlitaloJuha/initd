use super::*;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
use windows::{Win32::UI::WindowsAndMessaging::*, core::w};

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

const PAGE: &str = r#"<!doctype html><title>initd test</title><link rel=icon href=data:,>
    <style>body{margin:0;height:3000px}input,button{display:block;width:60vw;height:20vh}</style>
    <input id=name placeholder="Your name">
    <button id=go onclick="document.querySelector('output').innerText=document.querySelector('#name').value">Display</button>
    <output></output>"#;

fn page_script(url: &str, action: Value) -> String {
    format!(
        "({})({},{})",
        include_str!("../dock/page.js"),
        serde_json::to_string(url).unwrap(),
        action
    )
}

/// An action on one control, after the look that a question needs.
fn used(url: &str, mut action: Value, kind: &str, label: &str) -> String {
    let look = page_script(url, json!({"action":"look","selector":action["selector"]}));
    action["look"] = json!({"kind":kind,"label":label,"to":"","sends":false});
    format!("[{look},{}][1]", page_script(url, action))
}

fn exercise_page(url: &str) -> String {
    let fill = |text| {
        used(
            url,
            json!({"action":"type", "selector":"#name", "text":text}),
            "text field",
            "Your name",
        )
    };
    let click = used(
        url,
        json!({"action":"click","selector":"#go"}),
        "button",
        "Display",
    );
    // Both actions must work before the login form opens. After that even
    // the same controls beside the new password field must be off limits.
    let calls = [
        page_script(url, json!({"action":"inspect"})),
        page_script(url, json!({"action":"pick", "x":0.2, "y":0.1})),
        fill("tested"),
        click.clone(),
        page_script(url, json!({"action":"inspect"})),
        page_script(&format!("{url}other"), json!({"action":"inspect"})),
        "document.querySelector('#go').insertAdjacentHTML('beforebegin','<input type=password id=protected>')".into(),
        page_script(url, json!({"action":"type","selector":"#protected","text":"refuse"})),
        fill("refuse"),
        click,
        "[document.querySelector('#name').value,document.querySelector('#protected').value]".into(),
        page_script(url, json!({"action":"scroll","x":0,"y":500})),
    ];
    format!("[{}]", calls.join(","))
}

fn check_page(results: Value) {
    assert_eq!(results[0]["title"], "initd test");
    assert_eq!(results[0]["controls"][0]["selector"], "#name");
    assert_eq!(results[1]["selector"], "#name");
    assert_eq!(results[1]["bounds"].as_array().unwrap().len(), 4);
    assert_eq!(results[2]["filled"], true, "{}", results[2]);
    assert_eq!(results[3]["clicked"], true, "{}", results[3]);
    assert!(results[4]["text"].as_str().unwrap().contains("tested"));
    assert_eq!(results[5]["error"], "Page changed. Inspect it again.");
    assert_eq!(results[7]["error"], "Unavailable or protected control.");
    for action in [&results[8], &results[9]] {
        assert_eq!(
            action["error"],
            "Agents cannot click or type beside a password field."
        );
    }
    assert_eq!(results[10], json!(["tested", ""]));
    assert!(results[11]["y"].as_f64().unwrap() > 0.0);
}

// Exercise the native loader, callbacks and pixels without the regular
// user's cookies, a provider login, a visible window, or an external site.
#[test]
#[ignore = "requires the Microsoft Edge WebView2 Runtime and a Windows desktop"]
fn native_webview_loopback() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let host = Window(unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("initd test"),
            WS_POPUP | WS_CLIPCHILDREN | WS_VISIBLE,
            -32000,
            -32000,
            640,
            480,
            None,
            None,
            None,
            None,
        )?
    });
    let server = TcpListener::bind("127.0.0.1:0")?;
    server.set_nonblocking(true)?;
    let url = format!("http://{}/", server.local_addr()?);
    let profile = dir.path().join("WebView2");
    let history = dir.path().join("sessions.json");
    std::fs::write(&history, "untouched")?;
    for phase in [0, 3, 4, 1, 2] {
        if phase == 2 {
            std::fs::remove_dir_all(&profile)?;
        }
        check_tab(&host, &profile, &server, &url, phase)?;
        assert_eq!(std::fs::read(&history)?, b"untouched");
    }
    dir.close()?;
    Ok(())
}

// The last tab can close before the WebView2 browser releases its data
// directory. Wait for that specific process and keep servicing STA messages.
fn close_browser(tab: WebView) -> anyhow::Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    let mut pid = 0;
    let (_, browser) = tab.state.native.get().unwrap();
    // SAFETY: query this live view, then own a wait-only handle before
    // dropping it. No other browser is signalled or terminated.
    let process = unsafe {
        browser.BrowserProcessId(&mut pid)?;
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        OwnedHandle::from_raw_handle(handle)
    };
    drop(tab);
    let start = Instant::now();
    loop {
        pump_messages();
        // SAFETY: the process handle remains owned throughout this wait.
        match unsafe { WaitForSingleObject(process.as_raw_handle(), 25) } {
            WAIT_OBJECT_0 => return Ok(()),
            WAIT_TIMEOUT => anyhow::ensure!(
                start.elapsed() < Duration::from_secs(30),
                "WebView2 did not release its profile"
            ),
            _ => return Err(std::io::Error::last_os_error().into()),
        }
    }
}

fn pump_messages() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn check_tab(
    host: &Window,
    profile: &Path,
    server: &TcpListener,
    url: &str,
    phase: u8,
) -> anyhow::Result<()> {
    let mut tab = WebView::new(
        host.0.0 as isize,
        profile,
        egui::Context::default(),
        phase >= 3,
    )?;
    tab.bounds(Some([0, 0, 640, 480]));
    tab.navigate(url);

    let start = Instant::now();
    let mut ready = false;
    let mut source = false;
    let mut title = false;
    let mut script = false;
    let mut captured = false;
    let mut storage = false;
    let mut locked = false;
    let mut reloaded = false;
    while start.elapsed() < Duration::from_secs(30) {
        pump_messages();
        if let Ok((mut stream, _)) = server.accept() {
            stream.set_nonblocking(false)?;
            stream.set_read_timeout(Some(Duration::from_millis(100)))?;
            if stream.read(&mut [0u8; 8192]).is_ok_and(|n| n > 0) {
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                    PAGE.len()
                )?;
            }
        }
        while let Some(event) = tab.poll() {
            match event {
                Event::Ready => ready = true,
                Event::Source(address) => source |= address == url,
                Event::Title(name) => title |= name == "initd test",
                Event::Loading(false) if !locked => {
                    tab.execute(1, &exercise_page(url));
                    tab.screenshot(2);
                    tab.execute(3, if phase==3 {
                        "(()=>{const before=[document.cookie,localStorage.getItem('test')];document.cookie='qa=temp;Max-Age=3600';localStorage.setItem('test','temp');return [...before,document.cookie]})()"
                    }else if phase == 0 {
                        "(()=>{document.cookie='qa=only;Max-Age=3600';localStorage.setItem('test','kept');return [document.cookie,localStorage.getItem('test')]})()"
                    } else { "[document.cookie,localStorage.getItem('test')]" });
                }
                Event::Script(1, result) => {
                    check_page(serde_json::from_str(&result.map_err(anyhow::Error::msg)?)?);
                    script = true;
                    tab.check(4);
                }
                Event::Script(3, result) => {
                    let actual: Value = serde_json::from_str(&result.map_err(anyhow::Error::msg)?)?;
                    assert_eq!(
                        actual,
                        if phase == 3 {
                            json!(["", null, "qa=temp"])
                        } else if phase == 2 || phase == 4 {
                            json!(["", null])
                        } else {
                            json!(["qa=only", "kept"])
                        },
                        "storage phase {phase}"
                    );
                    storage = true;
                }
                Event::Checked(4, seen) => {
                    let seen = seen.map_err(anyhow::Error::msg)?;
                    assert!(
                        !seen.password
                            && seen
                                .refusal(&crate::browser_tools::Action::Inspect, true)
                                .is_some()
                    );
                    // The page fills in a made-up password itself.
                    tab.execute(5, "(() => { const field = document.querySelector('#protected'); field.type = 'text'; field.value = 'made-up'; field.dispatchEvent(new Event('input', {bubbles: true})) })()");
                }
                Event::Script(5, result) => {
                    result.map_err(anyhow::Error::msg)?;
                    tab.check(6);
                }
                Event::Checked(6, seen) => {
                    let seen = seen.map_err(anyhow::Error::msg)?;
                    assert!(seen.filled && !seen.password);
                    // What the watch script says once the user types one.
                    tab.execute(7, "chrome.webview.postMessage('initd:password')");
                }
                Event::Watch { password: true } => {
                    let site = crate::shared::Site::of(url);
                    assert!(
                        crate::shared::may_touch(site.as_ref(), crate::shared::Page::Clean)
                            .is_err()
                    );
                    locked = true;
                    tab.reload();
                }
                Event::Opened(_) if locked => reloaded = true,
                Event::Screenshot(2, result) => {
                    let bytes = result.map_err(anyhow::Error::msg)?;
                    let image = image::load_from_memory(&bytes)?;
                    // WebView2 rounds the rendered surface at fractional DPI.
                    assert!(image.width().abs_diff(640) <= 2 && image.height().abs_diff(480) <= 2);
                    captured = true;
                }
                Event::Error(error) => anyhow::bail!("{error}"),
                _ => {}
            }
        }
        if ready && source && title && script && captured && storage && reloaded {
            tab.bounds(None);
            let mut visible = BOOL::default();
            let (controller, _) = tab.state.native.get().unwrap();
            unsafe { controller.0.IsVisible(&mut visible)? };
            assert!(!visible.as_bool());
            return close_browser(tab);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    anyhow::bail!(
        "Timed out waiting for WebView2. Ready {ready}, source {source}, title {title}, script {script}, capture {captured}, storage {storage}, locked {locked}, reloaded {reloaded}, phase {phase}"
    )
}

#[test]
#[ignore = "requires WebView2 and Windows desktop"]
fn native_html_preview_renders_css_and_blocks_page_scripts() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let host = Window(unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("initd preview test"),
            WS_POPUP | WS_CLIPCHILDREN | WS_VISIBLE,
            -32000,
            -32000,
            640,
            480,
            None,
            None,
            None,
            None,
        )?
    });
    let page = crate::ui::dock::preview::Page::start(
        "<!doctype html><title>Preview</title><style>h1{color:#123456}</style><h1>Proposal</h1><script>document.title='changed'</script>",
    )?;
    let mut tab = WebView::new(
        host.0.0 as isize,
        &dir.path().join("WebView2"),
        egui::Context::default(),
        false,
    )?;
    tab.bounds(Some([0, 0, 640, 480]));
    tab.navigate(&page.url);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(25) {
        pump_messages();
        while let Some(event) = tab.poll() {
            match event {
                Event::Loading(false)=>tab.execute(9,"[document.title,document.body.innerText.trim(),getComputedStyle(document.querySelector('h1')).color]"),
                Event::Script(9,result)=>{
                    let actual:Value=serde_json::from_str(&result.map_err(anyhow::Error::msg)?)?;
                    assert_eq!(actual,json!(["Preview","Proposal","rgb(18, 52, 86)"]));
                    return close_browser(tab);
                }
                Event::Error(e)=>anyhow::bail!("{e}"),
                _=>{}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    anyhow::bail!("Preview timeout")
}
