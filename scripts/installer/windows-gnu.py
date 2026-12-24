"""Package the ARM64 GNU executable reported by this Cargo invocation."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

TARGET = "aarch64-pc-windows-gnullvm"


def package(dest, rust_notice, paths):
    meta = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET
    ]))
    root = meta["resolve"]["root"]
    sdk, = [p for p in meta["packages"] if p["name"] == "webview2-com-sys"]
    loader = Path(sdk["manifest_path"]).parent / "arm64/WebView2Loader.dll"
    build = subprocess.check_output([
        "cargo", "build", "--config", paths, "--locked", "--release", "--target", TARGET,
        "--bin", "initd", "--message-format=json-render-diagnostics"
    ])
    binary, = [Path(m["executable"]) for m in map(json.loads, build.splitlines())
               if m.get("reason") == "compiler-artifact" and m["package_id"] == root
               and m["target"]["name"] == "initd" and m.get("executable")]
    # The target directory itself contains "aarch64". Check the PE machine
    # field instead of searching a file description containing the path.
    for image in (binary, loader):
        with image.open("rb") as stream:
            stream.seek(0x3c)
            stream.seek(int.from_bytes(stream.read(4), "little"))
            if stream.read(6) != b"PE\0\0\x64\xaa":
                raise ValueError(f"Expected an ARM64 Windows image: {image}")
    if f"{Path.home()}/".encode() in binary.read_bytes():
        raise ValueError("A build path names this account")
    files = {"initd.exe": binary, "WebView2Loader.dll": loader,
             "LICENSE.txt": Path("LICENSE"),
             "THIRD-PARTY.txt": Path("licenses/THIRD-PARTY.txt"),
             "COPYRIGHT-library.html": rust_notice}
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        archive = Path(tmp) / "initd-windows-arm64.zip"
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as out:
            for name, source in files.items():
                if not source.stat().st_size:
                    raise ValueError(f"Empty release file: {source}")
                shutil.copyfile(source, dest / name)
                out.write(source, name)
        archive.replace(dest / archive.name)


if __name__ == "__main__":
    package(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3])
