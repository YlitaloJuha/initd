"""Prepare static download links for the README and home page without publishing."""
import argparse
import hashlib
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
START = "<!-- downloads -->"
END = "<!-- /downloads -->"


def prepare(directory):
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    version = re.search(r'^version = "(\d+\.\d+\.\d+)"$', manifest, re.M)[1]
    releases = "https://github.com/YlitaloJuha/initd/releases"
    notes = f"{releases}/tag/v{version}"

    def asset(suffix):
        name = f"initd-{version}-{suffix}"
        path = directory / name
        if not path.is_file() or not path.stat().st_size:
            raise SystemExit(f"Missing or empty installer: {path}")
        checksum = (f"initd-{version}-macos-universal.sha256"
                    if suffix.startswith("macos-") else name + ".sha256")
        manifest = directory / checksum
        if not manifest.is_file():
            raise SystemExit(f"Missing checksum file: {manifest}")
        hashes = [line.split()[0].lower() for line in manifest.read_text(encoding="ascii").splitlines()
                  if re.fullmatch(r"[a-fA-F0-9]{64}  " + re.escape(name), line)]
        digest = hashlib.sha256()
        with path.open("rb") as installer:
            for chunk in iter(lambda: installer.read(1024 * 1024), b""):
                digest.update(chunk)
        if hashes != [digest.hexdigest()]:
            raise SystemExit(f"Missing, duplicate or incorrect SHA-256 for {name}")
        return f"{releases}/download/v{version}/{name}"

    mac = asset("macos-universal-setup.zip")
    x64 = asset("windows-x64-setup.exe")
    arm = asset("windows-arm64-setup.exe")
    blocks = {
        "README.md": f"""<p align="center">
  <strong>Download initd {version}</strong><br>
  <a href="{mac}">Mac (Apple silicon and Intel)</a> ·
  <a href="{x64}">Windows (x64)</a> ·
  <a href="{arm}">Windows (ARM64)</a> ·
  <a href="{notes}">Release notes and checksums</a><br>
  Windows installers are unsigned.
</p>""",
        "website/index.html": f"""<div class="ctas">
  <a class="btn" href="{mac}">Download for Mac ↓</a>
  <a class="btn alt" href="{x64}">Download for Windows x64 ↓</a>
  <a class="btn alt" href="{arm}">Download for Windows ARM64 ↓</a>
</div>
<p class="availability">Mac supports Apple silicon and Intel · Windows installers are unsigned · <a href="{notes}">Release notes and checksums for {version}</a></p>""",
    }
    changes = {}
    for filename, block in blocks.items():
        path = ROOT / filename
        source = path.read_text(encoding="utf-8")
        if source.count(START) != 1 or source.count(END) != 1 or source.index(END) < source.index(START):
            raise SystemExit(f"Invalid download markers in {filename}")
        changes[path] = source.split(START)[0] + f"{START}\n{block}\n{END}" + source.split(END)[1]
        print(filename, block, sep="\n")
    return changes


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory with the three release installers")
    parser.add_argument("--write", action="store_true", help="update both files locally")
    args = parser.parse_args()
    changes = prepare(args.directory)
    if args.write:
        for path, content in changes.items():
            path.write_text(content, encoding="utf-8")
