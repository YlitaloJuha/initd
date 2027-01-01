"""Stop keys and passwords before they are committed or pushed.

Without an option it reads every tracked file. The hooks in .githooks use --staged and --pushed.
"""
import argparse
import math
import os
from pathlib import Path
import re
import subprocess
import sys

KINDS = {
    "AWS access key ID": r"\b(?:AKIA|ASIA|ABIA|ACCA|AROA|AIDA|AGPA|ANPA|ANVA)(?!\w*EXAMPLE\b)[A-Z0-9]{16}\b",
    "AWS secret key": r"(?i)aws.{0,20}(?:secret|session).{0,30}[\"'\s:=][a-z0-9/+=]{40,}",
    "Anthropic key": r"\bsk-ant-[\w-]{16,}",
    "OpenAI key": r"\bsk-(?!ant-)(?:[a-z]+-)?[A-Za-z0-9_-]{20,}",
    "GitHub token": r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_\w{30,})",
    "GitLab token": r"\bgl(?:pat|ptt|cbt|rt|dt|ft|soat|agent|oas)-[\w-]{16,}",
    "Slack token": r"\bx(?:ox[abeoprs]|app)-[\w-]{10,}|hooks\.slack\.com/(?:services|workflows)/T\w+/\w+",
    "Discord webhook": r"discord(?:app)?\.com/api/webhooks/\d{15,}/[\w-]{30,}",
    "Google key": r"\bAIza[\w-]{35}|\bya29\.[\w-]{20,}|\bGOCSPX-[\w-]{20,}",
    "Azure key": r"(?i)(?:AccountKey|SharedAccessKey|sig)=[a-z0-9+/%]{40,}",
    "Stripe key": r"\b(?:[rs]k_(?:live|test)|whsec)_[A-Za-z0-9+/]{16,}",
    "npm token": r"\bnpm_[A-Za-z0-9]{36}|_authToken\s*=\s*[^\s$]{16,}",
    "PyPI token": r"\bpypi-[\w-]{50,}",
    "crates.io token": r"\bcio[A-Za-z0-9]{32}\b",
    "Hugging Face token": r"\bhf_[A-Za-z0-9]{30,}",
    "SendGrid key": r"\bSG\.[\w-]{16,}\.[\w-]{16,}",
    "Telegram token": r"\b\d{8,10}:AA[\w-]{33}\b",
    "DigitalOcean token": r"\bdo[opr]_v1_[a-f0-9]{64}",
    "Shopify token": r"\bshp(?:at|ca|pa|ss)_[a-fA-F0-9]{32}",
    "signed token (JWT)": r"\beyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}",
    "Groq key": r"\bgsk_[A-Za-z0-9]{40,}",
    "xAI key": r"\bxai-[A-Za-z0-9]{60,}",
    "Docker token": r"\bdckr_[op]at_[\w-]{20,}",
    "Vault token": r"\bhv[bsr]\.[\w-]{20,}",
    "Atlassian token": r"\bAT(?:AT|CT)T3[\w=-]{40,}",
    "Databricks token": r"\bdapi[a-f0-9]{32}",
    "Linear key": r"\blin_(?:api|oauth)_[A-Za-z0-9]{32,}",
    "age key": r"\bAGE-SECRET-KEY-1[A-Z0-9]{58}",
    "token in a header": r"(?i)\b(?:authorization[\"']?\s*[:=,]\s*[\"'`]?(?:bearer|basic|token)\s+"
    r"|x-api-key[\"']?\s*[:,]\s*[\"'`]?)(?=[\w.~+/=-]*\d)[\w.~+/=-]{16,}",
    # The first line alone is not a key. Text that looks for keys has it too.
    "private key": r"-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----(?:\s|\\+[nr]|[\"'+,;#*>]|//)*(?:[A-Z][\w-]*: .*\s+)*[A-Za-z0-9+/=]{40,}",
}
KINDS = {kind: re.compile(pattern) for kind, pattern in KINDS.items()}
LOGIN = re.compile(r"\b[a-z][a-z0-9+.-]*://[^\s/:@\"'<>]*:([^\s/@\"'<>]{3,})@([^\s/:\"'<>?#)]+)")
PLACEHOLDER = re.compile(r"(?i)[{$%].*|pass(?:word|wd)?|pwd|secret|token|x+|\*+|\.+")
NOWHERE = re.compile(r"(?:^|\.)(?:example(?:\.\w+)?|test|invalid|localhost)$")
VALUE = re.compile(
    r"(?i)(?:passw(?:or)?d|secret|token|api_?key|access_?key|private_?key|credentials?)\w*"
    r"[\"']?\s*(?::[^=\n\"']{0,30}=|[:=]|=>)\s*[\"'`]([^\"'`\s]{16,})[\"'`]"
)
FILES = re.compile(
    r"(?i)(?:^|/)(?:\.env(?:\.(?!example$|sample$|template$)[^/]*)?|\.netrc|\.pgpass|\.git-credentials"
    r"|id_(?:rsa|dsa|ecdsa|ed25519)|(?:service-account|credentials)[^/]*\.json"
    r"|[^/]*\.(?:pem|p12|pfx|p8|key|jks|keystore|mobileprovision))$"
)


def random(text):
    """Whether the text looks made by a machine, unlike a name or a path."""
    share = [text.count(c) / len(text) for c in set(text)]
    mixed = re.search(r"\d", text) and re.search(r"[A-Za-z]", text)
    return mixed and -sum(p * math.log2(p) for p in share) > 3.5


def findings(text):
    """What kind, where and how long. The text itself stays here, so no caller can show it."""
    # In code the letter of a \\n would pass for the first one of the key behind it.
    spaced = re.sub(r"\\[nrt](?=\w)", "  ", text)
    for kind, pattern in KINDS.items():
        for m in pattern.finditer(spaced):
            yield kind, m.start(), len(m[0])
    for m in LOGIN.finditer(text):
        if not NOWHERE.search(m[2].lower()) and not PLACEHOLDER.fullmatch(m[1]):
            yield "password in an address", m.start(1), len(m[1])
    for m in VALUE.finditer(text):
        if random(m[1]) and not re.search(r"[{}$]", m[1]):
            yield "password or token", m.start(1), len(m[1])


def readable(data):
    if data[:2] in (b"\xff\xfe", b"\xfe\xff"):
        return data.decode("utf-16", "replace")
    if b"\0" in data[:8000]:
        # One line for each piece of text in a picture, a font or a database.
        data = b"\n".join(re.findall(rb"[\x20-\x7e]{16,}", data))
    return data.decode("utf-8", "replace")


def git(*args, data=None):
    return subprocess.run(["git", *args], input=data, stdout=subprocess.PIPE, check=True).stdout


def staged():
    """The new versions of the files in the next commit."""
    fields = git("diff", "--cached", "--raw", "-z", "--no-abbrev", "--no-renames", "--diff-filter=d")
    fields = fields.decode(errors="replace").split("\0")
    for state, path in zip(fields[::2], fields[1::2]):
        _, mode, _, blob, _ = state.split()
        if mode != "160000":
            yield blob, path


def pushed(remote):
    """All that the remote does not have, also what a later commit has removed again."""
    for line in sys.stdin:
        _, new, _, old = line.split()
        if not new.strip("0"):
            continue
        known = [f"--remotes={remote}"]
        if old.strip("0") and not subprocess.run(["git", "cat-file", "-e", old], stderr=subprocess.DEVNULL).returncode:
            known.append(old)
        for row in git("rev-list", "--objects", new, "--not", *known).decode(errors="replace").splitlines():
            name, _, path = row.partition(" ")
            yield name, path


def tracked():
    for row in git("ls-files", "-s", "-z").decode(errors="replace").split("\0")[:-1]:
        state, path = row.split("\t", 1)
        mode, blob, _ = state.split()
        if mode != "160000":
            yield blob, path


def contents(objects):
    """Each object once, with its first path. Folders are left out."""
    paths = {}
    for name, path in objects:
        paths.setdefault(name, path)
    names = list(paths)
    for start in range(0, len(names), 200):
        part = names[start:start + 200]
        data = git("cat-file", "--batch", data="\n".join(part).encode() + b"\n")
        at = 0
        for name in part:
            end = data.index(b"\n", at)
            _, kind, size = data[at:end].split()
            at = end + 1 + int(size) + 1
            if kind != b"tree":
                yield name, kind.decode(), paths[name], readable(data[end + 1:at - 1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staged", action="store_true", help="only what the next commit changes")
    parser.add_argument("--pushed", metavar="REMOTE", help="what Git's pre-push hook names on its input")
    options = parser.parse_args()
    objects = staged() if options.staged else pushed(options.pushed) if options.pushed else tracked()
    found = 0
    for name, kind, path, text in contents(objects):
        place = path if kind == "blob" else f"the message of {kind} {name[:9]}"
        if kind == "blob" and FILES.search(path):
            found += 1
            print(f"{place}: a file that usually holds a key or password", file=sys.stderr)
        for what, at, length in findings(text):
            found += 1
            line = text.count("\n", 0, at) + 1
            # Logs of a public repository are public too.
            print(f"{place}:{line}: {what}, {length} characters", file=sys.stderr)
            if options.pushed and kind == "blob":
                commits = git("log", "--format=%h %s", f"--find-object={name}", "--all", "--reverse")
                print(f"    since commit {commits.decode(errors='replace').splitlines()[0]}", file=sys.stderr)
    if found:
        print(
            "\nStopped: this looks like a key or password."
            "\nIf it is real, take it out, and replace it where it was made if it was ever pushed."
            '\nIf it is made up, write it in two parts, such as concat!("AK", "IA…") in Rust.'
            "\nTaking it out in a new commit is not enough for a push. Change the commit that added it.",
            file=sys.stderr,
        )
    return bool(found)


if __name__ == "__main__":
    os.chdir(Path(__file__).resolve().parents[1])
    sys.exit(main())
