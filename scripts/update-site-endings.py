"""Refresh the bundled public suffix list. Run with Python 3.9+.

Without a file it fetches the list from publicsuffix.org, the only address its
authors want it to be taken from. The app itself never fetches it.
"""
import argparse
from pathlib import Path
import re
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "assets/site-endings/public-suffix-list.txt"
SOURCE = "https://publicsuffix.org/list/public_suffix_list.dat"
LICENCE = """// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/."""
LIMIT = 2_000_000


def convert(text):
    if not text.startswith(LICENCE):
        raise ValueError("The licence of the list has changed. Review it first.")
    found = re.findall(r"^// (VERSION|COMMIT): (\S+)$", text, re.M)
    version = dict(found)
    for part in ("ICANN", "PRIVATE"):
        if f"// ===END {part} DOMAINS===" not in text:
            raise ValueError(f"The list has no {part} part")
    rules = set()
    for line in text.splitlines():
        if not line or line.startswith("//"):
            continue
        rule = line.split()[0]
        mark = "!" if rule[0] == "!" else ""
        labels = rule[len(mark):].lower().split(".")
        if "*" in labels[1:] or (mark and "*" in labels):
            raise ValueError(f"Unknown rule {rule}")
        name = ".".join(l if l == "*" else l.encode("idna").decode() for l in labels)
        # The last part of a name is an ending without any rule.
        if "." in name:
            rules.add(mark + name)
    if not 5_000 < len(rules) < 50_000:
        raise ValueError(f"{len(rules)} rules")
    head = [LICENCE, "//", f"// Changed by initd from {SOURCE}",
            f"// Version {version['VERSION']}, commit {version['COMMIT']}",
            "// Only the rules with more than one part, without comments, in Punycode and sorted.",
            "// scripts/update-site-endings.py writes this file."]
    return "\n".join(head + sorted(rules)) + "\n", len(rules)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", nargs="?", type=Path, help="a copy that is already here")
    file = parser.parse_args().file
    if file:
        data = file.read_bytes()
    else:
        with urllib.request.urlopen(SOURCE, timeout=60) as reply:
            data = reply.read(LIMIT + 1)
    if len(data) > LIMIT:
        raise ValueError("The list is larger than expected")
    text, count = convert(data.decode("utf-8"))
    before = set(OUTPUT.read_text(encoding="utf-8").splitlines()) if OUTPUT.is_file() else set()
    after = set(text.splitlines())
    OUTPUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"{count} rules, {len(text)} bytes, {len(after - before)} lines added, {len(before - after)} removed")


if __name__ == "__main__":
    main()
