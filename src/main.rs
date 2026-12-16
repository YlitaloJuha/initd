#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    if let Err(error) = initd::run() {
        eprintln!("{error}");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Could not start initd")
            .set_description(error.to_string())
            .show();
        std::process::exit(1);
    }
}
