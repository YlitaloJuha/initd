#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(result) = initd::browser_tools::serve_if_requested() {
        // MCP owns the redirected standard handles. Never show a dialog here.
        if result.is_err() {
            std::process::exit(1);
        }
        return;
    }
    if let Err(error) = initd::run() {
        // Windows started this one for a click while another is open.
        #[cfg(windows)]
        if std::env::args_os().any(|arg| arg == initd::CLICKED)
            && error.to_string().contains("already open")
        {
            return;
        }
        eprintln!("{error}");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Could not start initd")
            .set_description(error.to_string())
            .show();
        std::process::exit(1);
    }
}
