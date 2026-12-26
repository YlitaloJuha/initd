// Bundle the existing PNG artwork without an image converter. Windows can
// read PNG frames directly inside an ICO directory.
use flate2::{Compression, Crc, write::ZlibEncoder};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/initd.iconset");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    pack_blocklist(&out.join("blocklist"));

    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {}
        // Nothing looks up a symbol in the app, yet their names took over 1 MB.
        Ok("macos") => return println!("cargo:rustc-link-arg-bins=-Wl,-exported_symbol,_main"),
        _ => return,
    }
    let icon = out.join("initd.ico");
    let mut entries = vec![0, 0, 1, 0, 4, 0];
    let mut bytes = Vec::new();
    for size in [16, 32, 128, 256] {
        let path = format!("assets/initd.iconset/icon_{size}x{size}.png");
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

/// The list of ad domains takes a third of its size when packed.
fn pack_blocklist(out: &Path) {
    const LIST: &str = "assets/blocklist/domains.txt";
    println!("cargo:rerun-if-changed={LIST}");
    // Git may check it out with other line endings on Windows.
    let text = fs::read_to_string(LIST)
        .expect("blocklist")
        .replace("\r\n", "\n");
    let mut crc = Crc::new();
    crc.update(text.as_bytes());
    println!(
        "cargo:rustc-env=INITD_BLOCKLIST={:08x}-{}",
        crc.sum(),
        text.len()
    );
    let mut packed = ZlibEncoder::new(Vec::new(), Compression::best());
    packed.write_all(text.as_bytes()).unwrap();
    fs::write(out, packed.finish().unwrap()).unwrap();
}
