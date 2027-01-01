"""Refresh the checked-in, offline installer notices. Run with Python 3.9+."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
LICENSES = ROOT / "licenses"
ENDINGS = ROOT / "assets/site-endings/public-suffix-list.txt"
BLOCKLIST = ROOT / "assets/blocklist/domains.txt"
TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin", "aarch64-pc-windows-msvc",
           "x86_64-pc-windows-msvc", "aarch64-pc-windows-gnullvm")
# Some crates publish their terms only at their workspace root.
FALLBACKS = {
    "tree-sitter": "tree-sitter",
    "tree-sitter-typescript": "tree-sitter-typescript",
    "accesskit-MIT accesskit-Apache chromium": "accesskit accesskit_consumer accesskit_macos accesskit_windows accesskit_winit",
    "objc2-MIT objc2-info": "objc2 block2 objc-sys objc2-encode objc2-foundation objc2-app-kit objc2-web-kit objc2-user-notifications objc2-core-graphics objc2-core-foundation dispatch2",
    "objc2-MIT": "dispatch",  # same MIT author, Steven Sheldon
    "egui": "egui egui-wgpu egui-winit egui_glow ecolor emath eframe epaint",
    "gl-rs": "gl_generator khronos_api",
    "webview2-rs": "webview2-com webview2-com-sys webview2-com-macros",
    "CC0-1.0": "hexf-parse",
    "clipboard-win": "clipboard-win",
    "profiling": "profiling",
}


def cargo(*args):
    return subprocess.check_output(["cargo", *args, "--locked"], cwd=ROOT, encoding="utf-8")


def packages():
    result = {}
    for target in TARGETS:
        # Metadata alone overcounts features that Cargo's target resolver excludes.
        tree = cargo("tree", "--target", target, "-e", "normal,build",
                     "--prefix", "none", "--format", "{p}")
        meta = json.loads(cargo("metadata", "--filter-platform", target, "--format-version", "1"))
        by_name = {p["name"] + " v" + p["version"]: p for p in meta["packages"]}
        for row in tree.splitlines():
            key = " ".join(row.split()[:2])
            p = by_name[key]
            if p["id"] == meta["resolve"]["root"]:
                continue
            if not p["license"] or not (p["source"] or "").startswith("registry+"):
                raise ValueError(f"Review source and license for {key}")
            result[key] = p
    return result


def notices(p):
    directory = Path(p["manifest_path"]).parent
    files = [f for f in directory.iterdir() if f.is_file() and
             re.match(r"^(?:unlicen[cs]e|licen[cs]e|copyright|notice|copying)", f.name, re.I)]
    if not files:
        for names, crates in FALLBACKS.items():
            if p["name"] in crates.split():
                files = [LICENSES / "supplements" / (name + ".txt") for name in names.split()]
                break
    if not files:
        raise ValueError("Missing license text for " + p["name"])
    for extra in ("src/unicode_tables/LICENSE-UNICODE", "src/spin/LICENSE"):
        if (directory / extra).is_file():
            files.append(directory / extra)
    if p["name"] == "tree-sitter":
        # The lexer compiles ICU's UTF-8/16 headers. Fail if a new crate moves the notice.
        files.append(directory / "src/unicode/LICENSE")
    return sorted(files, key=lambda x: x.name)


def render():
    texts = {}
    def add(path):
        text = "\n".join(line.rstrip() for line in path.read_text(encoding="utf-8-sig").splitlines()).strip()
        if not text:
            raise ValueError(f"Empty notice {path}")
        return str(texts.setdefault(text, len(texts) + 1))

    lines = [
        "initd | Third-party acknowledgements",
        "This index covers the macOS and Windows builds, including build tools.",
        "Some entries apply only to certain platforms. Numbers refer to texts below.",
        "The Rust standard library has a separate copyright file in this directory.",
        "The terms below apply to the respective components.",
        "",
        "Project sources, integrations and assets",
        "Microsoft FreeHand and SkillOpt inspired the corresponding workflows.",
        "MarkItDown is an optional external tool. The VS Code entry concerns its source.",
        "Claude and OpenAI marks identify providers and belong to their owners.",
        "Claude mark derived from the VS Code provider icon. OpenAI mark via Simple Icons.",
        "No endorsement is implied. T3 Code informed provider compatibility testing.",
        "JetBrains Mono [" + add(ROOT / "assets/fonts/OFL.txt") + "]",
    ]
    for name in ("FreeHand", "SkillOpt", "markitdown", "vscode"):
        lines.append(name + " [" + add(LICENSES / (name + ".txt")) + "]")
    lines += [
        "Windows WebView2 loader, Microsoft.Web.WebView2 1.0.3800.47 [" +
        ", ".join(add(LICENSES / "supplements" / ("WebView2-" + n + ".txt"))
                  for n in ("LICENSE", "NOTICE")) + "]",
        "Windows setup created with Inno Setup [" + add(LICENSES / "supplements/InnoSetup.txt") + "]",
        "AccessKit includes work by the AccessKit Authors (2021-2025),",
        "the Chromium Authors (2018, 2021) and the kurbo Authors (2018).",
        "Noto Emoji Copyright 2013 Google LLC. (OFL)",
        "Ubuntu Light Copyright 2011 Canonical Ltd. (Ubuntu Font Licence)",
        "initd carries reduced copies of these fonts, Hack, the emoji icon font,",
        "JetBrains Mono, Inter and Lucide. In Noto Emoji the skin tones have no picture,",
        "and the letters of flags and the frame of keys are changed.",
        "Ubuntu Light is named Ubuntu Light derivative initd.",
        "",
        "Rust packages | version | declared terms | notice numbers",
        "Obtain the corresponding unmodified source from https://crates.io/crates/NAME/VERSION",
        "MPL source for option-ext: https://crates.io/api/v1/crates/option-ext/0.2.0/download",
    ]
    for key, p in sorted(packages().items()):
        if (p["name"] == "option-ext" and p["version"] != "0.2.0") or (
                p["name"] == "webview2-com-sys" and p["version"] != "0.39.1"):
            raise ValueError("Review source links and SDK notices for " + key)
        ids = ", ".join(add(f) for f in notices(p))
        lines.append(f"{key} | {p['license']} | [{ids}]")
    # Append new font terms after crate notices to keep existing text IDs stable.
    lines.extend(["", "Interface type and icon fonts",
                  "Inter (Latin subset, regular and medium) [" + add(LICENSES / "Inter.txt") + "]",
                  "Lucide 0.564.0 icon subset [" + add(LICENSES / "Lucide.txt") + "]",
                  "Noto Emoji 3.002 [" + add(LICENSES / "NotoEmoji.txt") + "]"])
    for name, file in (("Hack", "Hack"), ("Ubuntu Light", "UbuntuLight"), ("Emoji icon font", "emoji-icon-font")):
        lines.append(name + " [" + add(LICENSES / "supplements" / (file + ".txt")) + "]")
    version = re.search(r"^// Version (.+)$", ENDINGS.read_text(encoding="utf-8"), re.M).group(1)
    lines.extend(["", "Data", "Public suffix list, version " + version + ", changed by initd [" +
                  add(LICENSES / "public-suffix-list.txt") + "]",
                  "Original: https://publicsuffix.org/list/public_suffix_list.dat",
                  "Source of the changed list: https://github.com/YlitaloJuha/initd/tree/main/assets/site-endings"])
    lists = re.findall(r"^# (Easy\w+, .+)$", BLOCKLIST.read_text(encoding="utf-8"), re.M)
    lines.extend(["The EasyList authors (https://easylist.to/), " + " and ".join(lists) +
                  ", changed by initd [" + add(LICENSES / "EasyList.txt") + "]",
                  "Source of the changed list: https://github.com/YlitaloJuha/initd/tree/main/assets/blocklist"])
    for text, n in texts.items():
        lines.extend(("", f"========== [{n}] ==========", text))
    return ("\n".join(lines) + "\n").encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    check = parser.parse_args().check
    output = LICENSES / "THIRD-PARTY.txt"
    data = render()
    if not check:
        output.write_bytes(data)
    inputs = [ROOT / f for f in ("LICENSE", "website/assets/LICENSE.txt", "Cargo.lock", "Cargo.toml", "rust-toolchain.toml",
                                 "assets/fonts/OFL.txt", "scripts/release-notices.py")] + [ENDINGS, BLOCKLIST]
    inputs += sorted((ROOT / "assets/fonts").glob("*.ttf"))
    inputs += sorted(LICENSES.glob("*.txt")) + sorted((LICENSES / "supplements").glob("*.txt"))
    hashes = "".join(hashlib.sha256(p.read_bytes()).hexdigest() + "  " +
                     p.relative_to(ROOT).as_posix() + "\n" for p in inputs).encode()
    manifest = LICENSES / "release.sha256"
    if check:
        if data != output.read_bytes() or hashes != manifest.read_bytes():
            raise SystemExit("Refresh and review installer notices with scripts/release-notices.py")
    else:
        manifest.write_bytes(hashes)


if __name__ == "__main__":
    main()
