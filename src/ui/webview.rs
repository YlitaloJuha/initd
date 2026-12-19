//! Both native engines expose the same events, navigation policy and accelerators.
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(super) use macos::{WebView, clear_website_data};
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(super) use win32::WebView;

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
