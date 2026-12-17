use super::*;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
use windows::{Win32::UI::WindowsAndMessaging::*, core::w};

#[test]
fn web_addresses_only() {
    assert!(web_url("http://127.0.0.1:8080/hello"));
    assert!(web_url("HTTPS://example.org?q=one"));
    for url in [
        "file:///C:/test.txt",
        "javascript:alert(1)",
        "mailto:user@example.org",
        "ms-settings:privacy",
        "data:text/html,test",
        "https://",
        "https://example.org/\0spoof",
        "https://name:password@example.org",
        "https://example.org/\nnext",
    ] {
        assert!(!web_url(url), "{url}");
    }
}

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
    <input id=name placeholder="Your name"><input type=password id=protected>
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

fn check_page(results: Value) {
    assert_eq!(results[0]["title"], "initd test");
    assert_eq!(results[0]["controls"][0]["selector"], "#name");
    assert_eq!(results[1]["selector"], "#name");
    assert_eq!(results[1]["bounds"].as_array().unwrap().len(), 4);
    assert_eq!(results[2]["filled"], true);
    assert_eq!(results[3]["clicked"], true);
    assert!(results[4]["text"].as_str().unwrap().contains("tested"));
    assert!(results[5]["error"].is_string());
    assert!(results[6]["error"].is_string());
    assert!(results[7]["y"].as_f64().unwrap() > 0.0);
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
    let mut tab = WebView::new(host.0.0 as isize, dir.path(), egui::Context::default())?;
    tab.bounds(Some([0, 0, 640, 480]));
    tab.navigate(&url);

    let start = Instant::now();
    let mut ready = false;
    let mut source = false;
    let mut title = false;
    let mut script = false;
    let mut captured = false;
    let mut msg = MSG::default();
    while start.elapsed() < Duration::from_secs(30) {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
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
                Event::Loading(false) => {
                    let calls = [
                        page_script(&url, json!({"action":"inspect"})),
                        page_script(&url, json!({"action":"pick", "x":0.2, "y":0.1})),
                        page_script(
                            &url,
                            json!({"action":"type", "selector":"#name","text":"tested"}),
                        ),
                        page_script(&url, json!({"action":"click","selector":"#go"})),
                        page_script(&url, json!({"action":"inspect"})),
                        page_script(
                            &url,
                            json!({"action":"type","selector":"#protected","text":"refuse"}),
                        ),
                        page_script(&format!("{url}other"), json!({"action":"inspect"})),
                        page_script(&url, json!({"action":"scroll","x":0,"y":500})),
                    ];
                    tab.execute(1, &format!("[{}]", calls.join(",")));
                    tab.screenshot(2);
                }
                Event::Script(1, result) => {
                    check_page(serde_json::from_str(&result.map_err(anyhow::Error::msg)?)?);
                    script = true;
                }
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
        if ready && source && title && script && captured {
            tab.bounds(None);
            let mut visible = BOOL::default();
            let (controller, _) = tab.state.native.get().unwrap();
            unsafe { controller.0.IsVisible(&mut visible)? };
            assert!(!visible.as_bool());
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    anyhow::bail!(
        "Timed out waiting for WebView2. Ready {ready}, source {source}, title {title}, script {script}, capture {captured}"
    )
}
