// Bundle the existing PNG artwork without an image converter. Windows can
// read PNG frames directly inside an ICO directory.
use std::{env, fs, path::PathBuf, process::Command};

// Keep the window colours and language tiles in sync with the original
// editor. Read only the literal values. No Swift compiler or runtime.
fn theme(out: &std::path::Path) {
    let path = "Sources/Core/Swatch.swift";
    println!("cargo:rerun-if-changed={path}");
    let swatches = fs::read_to_string(path).expect("editor swatches");
    let mut constants = String::new();
    for (name, token) in [
        ("CANVAS", "background"),
        ("BAR", "raised"),
        ("SURFACE", "control"),
        ("EDGE", "border"),
        ("BORDER", "inputBorder"),
        ("HOVER", "hover"),
        ("PROMPT", "promptFill"),
        ("FG", "text"),
        ("MUTED", "muted"),
        ("FAINT", "faint"),
        ("BLUE", "link"),
        ("ACCENT", "accent"),
        ("GOOD", "added"),
        ("WARN", "modified"),
        ("RED", "removed"),
        ("SELECT", "selection"),
        ("CODE_BG", "codeBackground"),
        ("TEXT_SELECT", "textSelection"),
        ("ICON_BLUE", "iconBlue"),
        ("ICON_YELLOW", "iconYellow"),
        ("ICON_AMBER", "iconAmber"),
        ("ICON_PURPLE", "iconPurple"),
        ("ICON_RED", "iconRed"),
        ("ICON_GREEN", "iconGreen"),
        ("ICON_PINK", "iconPink"),
        ("ICON_SLATE", "iconSlate"),
        ("ICON_NEUTRAL", "iconNeutral"),
    ] {
        let marker = format!("static let {token} = Hex(dark: 0x");
        let value = swatches
            .split_once(&marker)
            .and_then(|(_, s)| s.split_once(','))
            .map(|(s, _)| s)
            .unwrap_or_else(|| panic!("Missing dark swatch {token}"));
        assert_eq!(value.len(), 6);
        let rgb = u32::from_str_radix(value, 16)
            .expect("sRGB swatch")
            .to_be_bytes();
        constants.push_str(&format!(
            "pub const {name}: Color32 = Color32::from_rgb({}, {}, {});\n",
            rgb[1], rgb[2], rgb[3]
        ));
    }

    let path = "Sources/Core/FileKinds.swift";
    println!("cargo:rerun-if-changed={path}");
    let kinds = fs::read_to_string(path).expect("editor file kinds");
    constants.push_str("pub fn language_tile(ext: &str) -> Option<(&'static str, Color32, &'static str)> {\nmatch ext {\n");
    let mut count = 0;
    for tile in kinds
        .lines()
        .filter_map(|s| s.trim().strip_prefix("add(tile(\""))
    {
        let (letters, rest) = tile.split_once("\", .").expect("tile letters");
        let (ink, rest) = rest.split_once(", \"").expect("tile ink");
        let (name, list) = rest.split_once("\"), [").expect("language name");
        let extensions = list
            .strip_suffix("])")
            .expect("file extensions")
            .split('"')
            .skip(1)
            .step_by(2)
            .map(|s| format!("{s:?}"))
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(ink.chars().all(|c| c.is_ascii_lowercase()));
        constants.push_str(&format!(
            "{extensions} => Some(({letters:?}, ICON_{}, {name:?})),\n",
            ink.to_ascii_uppercase()
        ));
        count += 1;
    }
    assert!(count > 0, "Missing language tiles");
    constants.push_str("_ => None,\n}\n}\n");
    fs::write(out.join("swatches.rs"), constants).unwrap();
}

// Both targets share the keeper drawings. Only the pixel rows are needed by
// the Rust renderer, so this also works on Windows without a Swift toolchain.
fn keeper(out: &std::path::Path) {
    let path = "Sources/Core/GlimArt.swift";
    println!("cargo:rerun-if-changed={path}");
    let art = fs::read_to_string(path).expect("Glim artwork");
    let mut constants = String::new();
    for name in [
        "quiet", "working1", "working2", "needsYou", "ready", "failed", "icon",
    ] {
        let marker = format!("static let {name} = Drawing(rows: [");
        let grid = art
            .split_once(&marker)
            .expect("keeper state")
            .1
            .split_once("])")
            .expect("end of drawing")
            .0;
        let pixels = grid
            .split('"')
            .skip(1)
            .step_by(2)
            .inspect(|row| {
                assert!(
                    row.len() == 16 && row.bytes().all(|ink| b".#lLMAhx".contains(&ink)),
                    "invalid {name} row"
                );
            })
            .collect::<String>();
        assert_eq!(pixels.len(), 256, "invalid {name} height");
        constants.push_str(&format!(
            "const {}: &[u8; 256] = b{pixels:?};\n",
            name.to_uppercase()
        ));
    }
    fs::write(out.join("glim.rs"), constants).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Sources/Assets.xcassets/AppIcon.appiconset");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    theme(&out);
    keeper(&out);
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = out.join("initd.ico");
    let mut entries = vec![0, 0, 1, 0, 4, 0];
    let mut bytes = Vec::new();
    for size in [16, 32, 128, 256] {
        let path = format!("Sources/Assets.xcassets/AppIcon.appiconset/icon_{size}x{size}.png");
        let data = fs::read(path).expect("application icon");
        entries.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        entries.extend((data.len() as u32).to_le_bytes());
        entries.extend((6 + 4 * 16 + bytes.len() as u32).to_le_bytes());
        bytes.extend(data);
    }
    entries.extend(bytes);
    fs::write(icon, entries).unwrap();
    fs::write(out.join("initd.rc"), "1 ICON \"initd.ico\"\n").unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let mut cmd = if msvc {
        let mut cmd = Command::new("rc.exe");
        cmd.args(["/nologo", "/fo", "initd.res", "initd.rc"]);
        cmd
    } else {
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        let mut cmd = Command::new(format!("{arch}-w64-mingw32-windres"));
        cmd.args(["-i", "initd.rc", "-O", "coff", "-o", "initd.o"]);
        cmd
    };
    match cmd.current_dir(&out).status() {
        Ok(status) if status.success() => {
            let object = out.join(if msvc { "initd.res" } else { "initd.o" });
            println!("cargo:rustc-link-arg-bin=initd={}", object.display());
        }
        Ok(_) => panic!("Resource compiler failed"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {} // Cross-checks without a linker
        Err(e) => panic!("Cannot run the resource compiler: {e}"),
    }
}
