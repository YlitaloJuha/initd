//! Both native engines expose the same events, navigation policy and accelerators.
use eframe::egui::{Context, Rect};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(super) use macos::{WebView, clear_website_data};
#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(unused_imports))]
pub(crate) use macos::{button_down, deliver_control_tab, window_moves};
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(super) use win32::WebView;

/// Website data folder, shared by the Browser and previews in chat.
pub(super) const PROFILE: &str = if cfg!(windows) { "WebView2" } else { "WebKit" };

#[derive(Debug)]
pub(super) enum Event {
    Ready,
    Loading(bool),
    Source(String),
    Title(String),
    Error(String),
    Script(u64, Result<String, String>),
    Screenshot(u64, Result<Vec<u8>, String>),
    Shortcut(char),
}

/// Physical pixels for a native view, or nothing when it is hidden or squeezed out.
pub(super) fn pixels(ctx: &Context, area: Option<Rect>) -> Option<[i32; 4]> {
    let scale = ctx.pixels_per_point();
    area.filter(|r| r.width() > 4. && r.height() > 4.)
        .map(|r| [r.left(), r.top(), r.right(), r.bottom()].map(|n| (n * scale).round() as i32))
}

pub(super) fn allowed(url: &url::Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
}
fn web_url(url: &str) -> bool {
    !url.chars().any(char::is_control) && url::Url::parse(url).is_ok_and(|u| allowed(&u))
}

fn browser_shortcut(key: char, shift: bool) -> bool {
    matches!((key, shift), ('t' | 'w' | 'l', false) | ('b', true))
}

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
        "https://:password@example.org",
        "https://example.org/\nnext",
    ] {
        assert!(!web_url(url), "{url}");
    }
}
