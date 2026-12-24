//! Standalone setup app. Build with rustc so setup never starts the workspace.
use std::{env, fs, io, path::Path, process::Command};

const APP: &str = "initd Rust.app";
const VERSION: &str = env!("INITD_VERSION");

fn version(text: &str) -> io::Result<[u16; 3]> {
    let invalid = || io::Error::other(format!("Invalid initd version: {text}"));
    let mut parts = text.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        *number = parts
            .next()
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?;
    }
    if parts.next().is_some() {
        return Err(invalid());
    }
    Ok(numbers)
}

fn action(installed: Option<&str>, incoming: &str) -> io::Result<&'static str> {
    let new = version(incoming)?;
    Ok(match installed.map(version).transpose()? {
        None => "Install",
        Some(old) if old < new => "Update",
        Some(old) if old == new => "Repair",
        Some(_) => "Newer",
    })
}

fn output(command: &mut Command) -> io::Result<String> {
    let result = command.output()?;
    if !result.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&result.stderr).trim().to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&result.stdout)
        .trim_end()
        .to_owned())
}

// Pass text as arguments so paths and version strings never become AppleScript.
fn dialog(message: &str, buttons: &[&str]) -> io::Result<String> {
    output(Command::new("/usr/bin/osascript").args(["-e", r#"
        on run argv
            set buttonNames to items 2 thru -1 of argv
            try
                if (count of buttonNames) is 1 then
                    display dialog (item 1 of argv) with title "initd Setup" buttons buttonNames default button 1
                    return "OK"
                end if
                return button returned of (display dialog (item 1 of argv) with title "initd Setup" buttons buttonNames default button (count of buttonNames) cancel button "Cancel")
            on error number -128
                return "Cancel"
            end try
        end run"#, message]).args(buttons))
}

fn installed_version(app: &Path) -> io::Result<Option<String>> {
    let meta = match app.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let read = |key| {
        output(
            Command::new("/usr/bin/plutil")
                .args(["-extract", key, "raw", "-o", "-"])
                .arg(app.join("Contents/Info.plist")),
        )
    };
    if !meta.is_dir() || read("CFBundleIdentifier").as_deref().ok() != Some("dev.initd.rust") {
        return Err(io::Error::other(format!(
            "Cannot verify the app at {}. Move it aside before continuing.",
            app.display()
        )));
    }
    let installed = read("CFBundleShortVersionString")?;
    version(&installed)?;
    Ok(Some(installed))
}

fn check_closed() -> io::Result<()> {
    match Command::new("/usr/bin/pgrep")
        .args(["-x", "initd"])
        .status()?
        .code()
    {
        Some(1) => Ok(()),
        Some(0) => Err(io::Error::other(
            "Save your work and quit initd before continuing.",
        )),
        _ => Err(io::Error::other(
            "Could not check whether initd is running.",
        )),
    }
}

#[cfg(target_os = "macos")]
fn replace(source: &Path, target: &Path, existing: bool) -> io::Result<()> {
    use std::{
        ffi::{CString, c_char},
        os::unix::ffi::OsStrExt,
    };
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
    }
    let from = CString::new(source.as_os_str().as_bytes())?;
    let to = CString::new(target.as_os_str().as_bytes())?;
    // Darwin RENAME_SWAP and RENAME_EXCL. Both paths are on the same volume.
    let flags = if existing { 0x2 } else { 0x4 };
    if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), flags) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn setup() -> io::Result<()> {
    let shared = Path::new("/Applications");
    let home = env::home_dir().ok_or_else(|| io::Error::other("Cannot find your home folder."))?;
    let personal = home.join("Applications");
    // Recognise the previous build.sh install location as well as per-user installs.
    let parent = if personal.join(APP).try_exists()? || !shared.join(APP).try_exists()? {
        &personal
    } else {
        shared
    };
    let target = parent.join(APP);
    let installed = installed_version(&target)?;
    let mode = action(installed.as_deref(), VERSION)?;
    let description = match installed.as_deref() {
        None => format!("Install initd {VERSION} for your account?"),
        Some(old) if mode == "Newer" => {
            format!("initd {old} is newer than {VERSION}. Use the newer setup app to repair it.")
        }
        Some(old) if mode == "Update" => format!("Update initd from {old} to {VERSION}?"),
        _ => format!("Repair initd {VERSION}? This restores the application files."),
    };
    let buttons: &[&str] = match mode {
        "Install" => &["Cancel", "Install"],
        "Newer" => &["Uninstall", "Cancel"],
        _ => &["Uninstall", "Cancel", mode],
    };
    let path = target.display();
    let choice = dialog(
        &format!("{description}\n\n{path}\n\nYour sessions, settings and projects will be kept."),
        buttons,
    )?;
    if choice == "Cancel" || !buttons.contains(&choice.as_str()) {
        return Ok(());
    }
    let remove = choice == "Uninstall";
    if remove
        && dialog(
            &format!("Remove {path}?\n\nThis deletes only the application."),
            &["Uninstall", "Cancel"],
        )? != "Uninstall"
    {
        return Ok(());
    }
    let payload = env::current_exe()?.with_file_name("../Resources/initd.aar");
    maintain(parent, &payload, installed.as_deref(), remove)?;
    if remove {
        dialog(
            "initd was uninstalled. Your sessions and settings are still available.",
            &["OK"],
        )?;
    } else if dialog(
        &format!(
            "initd {VERSION} is ready.\n\n{path}\n\nOpen initd Setup again to repair or uninstall."
        ),
        &["Cancel", "Open initd"],
    )? == "Open initd"
    {
        output(Command::new("/usr/bin/open").arg(&target))?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn maintain(
    parent: &Path,
    payload: &Path,
    installed: Option<&str>,
    remove: bool,
) -> io::Result<()> {
    let target = parent.join(APP);
    check_closed()?;
    fs::create_dir_all(parent)?;
    let folder = fs::File::open(parent)?;
    folder
        .try_lock()
        .map_err(|_| io::Error::other("Another installation is in progress."))?;
    if installed_version(&target)?.as_deref() != installed {
        return Err(io::Error::other(
            "The installation changed. Open initd Setup again.",
        ));
    }
    if remove {
        if installed.is_none() {
            return Err(io::Error::other("No installed copy found."));
        }
        return fs::remove_dir_all(&target);
    }
    if action(installed, VERSION)? == "Newer" {
        return Err(io::Error::other("A newer version is already installed."));
    }
    let temp = output(
        Command::new("/usr/bin/mktemp")
            .arg("-d")
            .arg(parent.join(".initd-XXXXXXXX")),
    )?;
    let stage = Path::new(&temp);
    let result = (|| {
        output(
            Command::new("/usr/bin/aa")
                .args(["extract", "-i"])
                .arg(payload)
                .arg("-d")
                .arg(stage),
        )?;
        let app = stage.join(APP);
        if installed_version(&app)?.as_deref() != Some(VERSION)
            || !app.join("Contents/MacOS/initd").is_file()
        {
            return Err(io::Error::other(
                "The bundled app does not match this installer.",
            ));
        }
        output(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict"])
                .arg(&app),
        )?;
        check_closed()?;
        replace(&app, &target, installed.is_some())
    })();
    let cleanup = fs::remove_dir_all(stage);
    result?;
    cleanup
}

#[cfg(target_os = "macos")]
fn main() {
    if let Err(error) = setup() {
        let _ = dialog(&format!("Setup could not finish.\n\n{error}"), &["OK"]);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintenance_modes() {
        assert_eq!(action(None, VERSION).unwrap(), "Install");
        assert_eq!(action(Some(VERSION), VERSION).unwrap(), "Repair");
        assert_eq!(action(Some("0.2.9"), "0.2.10").unwrap(), "Update");
        assert_eq!(action(Some("1.0.0"), "0.9.9").unwrap(), "Newer");
        for bad in ["", "1.2", "1.2.3-beta", "1.2.3.4", "1.2.65536"] {
            assert!(action(Some(bad), VERSION).is_err());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn packaged_app_lifecycle() -> io::Result<()> {
        let payload = Path::new("build/rust/initd Setup.app/Contents/Resources/initd.aar");
        let temp = output(Command::new("/usr/bin/mktemp").arg("-d"))?;
        let dir = Path::new(&temp);
        let app = dir.join(APP);
        let binary = app.join("Contents/MacOS/initd");
        let sentinel = dir.join("sessions.json");
        fs::write(&sentinel, "keep")?;
        maintain(dir, payload, None, false)?;
        assert_eq!(installed_version(&app)?.as_deref(), Some(VERSION));
        fs::remove_file(&binary)?;
        maintain(dir, payload, Some(VERSION), false)?;
        assert!(binary.is_file());
        assert!(maintain(dir, &sentinel, Some(VERSION), false).is_err());
        assert!(binary.is_file());
        let set_version = |v| {
            output(
                Command::new("/usr/bin/plutil")
                    .args(["-replace", "CFBundleShortVersionString", "-string", v])
                    .arg(app.join("Contents/Info.plist")),
            )
        };
        set_version("0.0.0")?;
        maintain(dir, payload, Some("0.0.0"), false)?;
        assert_eq!(installed_version(&app)?.as_deref(), Some(VERSION));
        set_version("65535.0.0")?;
        assert!(maintain(dir, payload, Some("65535.0.0"), false).is_err());
        maintain(dir, payload, Some("65535.0.0"), true)?;
        assert!(!app.exists());
        assert_eq!(fs::read_to_string(&sentinel)?, "keep");
        fs::remove_dir_all(dir)
    }
}
