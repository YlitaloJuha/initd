"""Refresh the bundled list of ad and tracker domains. Run with Python 3.9+.

Without files it fetches EasyList and EasyPrivacy from easylist.to. The app
itself never fetches them.
"""
import argparse
import ipaddress
from pathlib import Path
import re
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "assets/blocklist/domains.txt"
NOTICE = ROOT / "licenses/EasyList.txt"
SOURCE = "https://easylist.to/easylist/{}.txt"
LISTS = {"easylist": "EasyList", "easyprivacy": "EasyPrivacy"}
LICENCE = "! Licence: https://easylist.to/pages/licence.html"
LIMIT = 20_000_000
# WebKit takes no more than 150,000 rules in one list.
MOST = 140_000
RULE = re.compile(r"(@@)?\|\|([^/^$*|]+)\^(?:\$([a-z,-]+))?")
LABEL = re.compile(r"[a-z0-9_](?:[a-z0-9_-]*[a-z0-9_])?")


def domain(name):
    """The name in Punycode, or nothing for a part of a name or a local address."""
    name = name.lower()
    try:
        return name if ipaddress.ip_address(name).is_global else None
    except ValueError:
        pass
    try:
        name = ".".join(l if l.isascii() else l.encode("idna").decode() for l in name.split("."))
    except UnicodeError:
        return None
    labels = name.split(".")
    if len(labels) < 2 or not all(LABEL.fullmatch(l) for l in labels) or labels[-1].isdigit():
        return None
    return None if labels[-1] in ("localhost", "test", "local", "internal") else name


def whole(options, exception):
    """Whether a rule is for all that a domain sends to other sites."""
    kinds = set((options or "").split(",")) - {"", "third-party"}
    # Scripts and data are what matter. The rest of such a domain goes with them.
    broad = {"script", "xmlhttprequest"}
    return not kinds or (not exception and broad <= kinds <= broad | {"image", "ping", "subdocument"})


def parents(name):
    while "." in name:
        name = name.split(".", 1)[1]
        yield name


def read(text, title):
    """The version, the blocked domains and the exceptions of one list."""
    lines = text.splitlines()
    head = lines[:40]
    if f"! Title: {title}" not in head or LICENCE not in head:
        raise ValueError(f"The title or licence of {title} has changed. Review it first.")
    version = next((l.split(": ", 1)[1] for l in head if l.startswith("! Last modified: ")), None)
    if not version:
        raise ValueError(f"{title} has no date")
    blocked, allowed = set(), set()
    for line in lines:
        rule = RULE.fullmatch(line)
        name = rule and whole(rule[3], rule[1]) and domain(rule[2])
        if name:
            (allowed if rule[1] else blocked).add(name)
    return version, blocked, allowed


def convert(texts):
    versions, blocked, allowed = [], set(), set()
    for key, title in LISTS.items():
        version, block, allow = read(texts[key], title)
        versions.append(f"{title}, {version}")
        blocked |= block
        allowed |= allow
    under = lambda name, names: name in names or any(p in names for p in parents(name))
    # A name below another blocked one adds nothing, and neither does one that
    # an exception covers or an exception to nothing.
    blocked = {n for n in blocked if not any(p in blocked for p in parents(n)) and not under(n, allowed)}
    allowed = {n for n in allowed if any(p in blocked for p in parents(n))}
    if not blocked or len(blocked) + len(allowed) > MOST:
        raise ValueError(f"{len(blocked)} domains")
    head = ["# The EasyList authors (https://easylist.to/)", *(f"# {v}" for v in versions),
            "# Changed by initd: only the rules for whole domains, sorted and joined.",
            "# An @ marks a domain that is never blocked.",
            "# License: CC BY-SA 3.0, https://creativecommons.org/licenses/by-sa/3.0/",
            "# scripts/update-blocklist.py writes this file."]
    rules = sorted(["@" + n for n in allowed] + list(blocked), key=lambda n: n.split(".")[::-1])
    return "\n".join(head + rules) + "\n", versions


def dated(notice, versions):
    """The notice with the dates of these lists."""
    for title, version in zip(LISTS.values(), versions):
        notice, count = re.subn(rf"^{title}, .*$", lambda _: version, notice, flags=re.M)
        if count != 1:
            raise ValueError(f"The notice does not name {title} once")
    return notice


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", nargs="?", type=Path, help="a folder that already has both lists")
    folder = parser.parse_args().folder
    texts = {}
    for key in LISTS:
        if folder:
            data = (folder / f"{key}.txt").read_bytes()
        else:
            with urllib.request.urlopen(SOURCE.format(key), timeout=120) as reply:
                data = reply.read(LIMIT + 1)
        if len(data) > LIMIT:
            raise ValueError(f"{key} is larger than expected")
        texts[key] = data.decode("utf-8")
    text, versions = convert(texts)
    rules = lambda t: {l for l in t.splitlines() if not l.startswith("#")}
    before = rules(OUTPUT.read_text(encoding="utf-8")) if OUTPUT.is_file() else set()
    after = rules(text)
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(text, encoding="utf-8", newline="\n")
    NOTICE.write_text(dated(NOTICE.read_text(encoding="utf-8"), versions), encoding="utf-8", newline="\n")
    print(*versions, sep="\n")
    print(f"{len(after)} domains, {len(text)} bytes, {len(after - before)} added, {len(before - after)} removed")
    print("Next: python3 scripts/release-notices.py, which puts the dates into the release notices")


if __name__ == "__main__":
    main()
