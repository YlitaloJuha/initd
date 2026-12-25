//! Runs on the main thread, which WebKit needs and the test harness does not use.
fn main() {
    #[cfg(all(target_os = "macos", debug_assertions))]
    match initd::check_webview() {
        Ok(()) => println!("the hidden web view noticed every password and blocked every ad"),
        Err(error) => {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
    }
}
