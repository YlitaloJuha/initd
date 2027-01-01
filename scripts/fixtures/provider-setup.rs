//! Standalone offline installer and CLI. Each test uses a private destination
//! directory, so no PATH, provider account or shell configuration is touched.
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    process, thread,
    time::{Duration, Instant},
};

fn expect(fragment: &str) -> io::Result<()> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    assert!(line.contains(fragment), "unexpected discovery request");
    Ok(())
}

fn main() -> io::Result<()> {
    let exe = env::current_exe()?;
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let name = exe.file_stem().unwrap().to_str().unwrap();
    let (provider, action, dest) = match (name, args.as_slice()) {
        (_, [stage @ ("download" | "install"), provider, dest]) => {
            (*provider, *stage, Path::new(dest))
        }
        (_, ["--version"]) => (name, "version", exe.as_path()),
        ("claude", ["auth", "status"]) | ("codex", ["login", "status"]) => {
            (name, "status", exe.as_path())
        }
        ("claude", ["auth", "login", ..]) | ("codex", ["login"]) => (name, "login", exe.as_path()),
        ("claude", ["--print", ..]) | ("codex", ["app-server", "--listen", "stdio://"]) => {
            (name, "models", exe.as_path())
        }
        _ => panic!("unexpected provider invocation"),
    };
    assert!(matches!(provider, "claude" | "codex"));
    for key in [
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
    ] {
        assert!(
            env::var_os(key).is_none(),
            "inherited a provider credential"
        );
    }
    let root = dest.parent().unwrap();
    let marker = |name: &str| root.join(name).exists();
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("calls"))?;
    writeln!(&log, "{provider} {action}")?;
    if marker(&format!("fail-{action}")) {
        eprintln!("Authorization: Bearer fixture-private");
        process::exit(1);
    }
    if marker(&format!("hang-{action}")) {
        thread::sleep(Duration::from_secs(30));
        process::exit(1);
    }
    if !matches!(action, "download" | "install") {
        // A project folder could supply its own settings and tools.
        for entry in fs::read_dir(".")? {
            let name = entry?.file_name();
            assert!(
                name.to_string_lossy().starts_with("install."),
                "ran in a project"
            );
        }
    }
    if marker(&format!("update-{action}")) {
        // As a self-updater does. A running program can be renamed, not rewritten.
        let previous = root.join("previous");
        fs::rename(&exe, &previous)?;
        fs::copy(&previous, &exe)?;
        fs::OpenOptions::new()
            .append(true)
            .open(&exe)?
            .write_all(b"\n")?;
    }
    let claude = provider == "claude";
    let signed_in = marker("signed-in");
    match action {
        "download" => {
            let (file, mut script) = if cfg!(windows) {
                (
                    "install.ps1",
                    format!(
                        "& $env:FIXTURE_PROGRAM install {provider} $env:FIXTURE_DEST\r\nexit $LASTEXITCODE\r\n"
                    ),
                )
            } else {
                (
                    "install.sh",
                    format!("exec \"$FIXTURE_PROGRAM\" install {provider} \"$FIXTURE_DEST\"\n"),
                )
            };
            if marker("unapproved") {
                script.insert_str(0, "# A later release\n");
            }
            fs::write(file, script)?;
            fs::write(root.join("downloaded"), provider)?;
        }
        "install" => {
            assert_eq!(fs::read_to_string(root.join("downloaded"))?, provider);
            fs::copy(&exe, dest)?;
        }
        "version" => println!("1.2.3"),
        "status" if marker("bad-status") => {
            if claude {
                println!("malformed status");
            } else {
                eprintln!("Could not read the login store");
                process::exit(1);
            }
        }
        "status" => {
            if claude {
                println!(r#"{{"loggedIn":{signed_in}}}"#);
            } else if signed_in {
                eprintln!("Logged in using ChatGPT");
            } else {
                eprintln!("Not logged in");
            }
            if !signed_in {
                process::exit(1);
            }
        }
        "login" => {
            let host = if claude {
                "claude.ai"
            } else {
                "auth.openai.com"
            };
            eprintln!("Open https://{host}/oauth/authorize?state=fixture-private");
            if claude && marker("needs-code") {
                let mut code = String::new();
                io::stdin().read_line(&mut code)?;
                assert!(code.trim() == "fixture-otp-123");
            } else {
                let start = Instant::now();
                while !marker("approve") {
                    assert!(start.elapsed() < Duration::from_secs(30), "no approval");
                    thread::sleep(Duration::from_millis(10));
                }
            }
            if !marker("refuse-login") {
                fs::write(root.join("signed-in"), "")?;
            }
        }
        "models" if !signed_in => process::exit(1),
        "models" if claude => {
            expect(r#""request_id":"catalog""#)?;
            println!(
                "{}",
                r#"{"type":"control_response","response":{"request_id":"catalog","subtype":"success","response":{"models":[{"value":"fixture-claude"}],"commands":["review"]}}}"#
            );
        }
        "models" => {
            expect(r#""method":"initialize""#)?;
            println!("{}", r#"{"id":1,"result":{}}"#);
            expect(r#""method":"initialized""#)?;
            expect(r#""method":"model/list""#)?;
            println!(
                "{}",
                r#"{"id":2,"result":{"data":[{"model":"fixture-codex"}]}}"#
            );
        }
        _ => unreachable!(),
    }
    Ok(())
}
