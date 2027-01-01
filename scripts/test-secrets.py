"""Commit and push made-up keys in a temporary repository. Each must be stopped."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SAMPLES = json.loads((ROOT / "scripts/key-samples.json").read_text(encoding="utf-8"))
SECRETS = {kind: "".join(parts) for kind, parts in SAMPLES["found"].items()}
FINE = "\n".join(SAMPLES["fine"]) + "\n"


def main():
    with tempfile.TemporaryDirectory() as temp:
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        env |= {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
        for who in ("AUTHOR", "COMMITTER"):
            env |= {f"GIT_{who}_NAME": "Test", f"GIT_{who}_EMAIL": "test@example.invalid"}
        repo, remote = Path(temp, "a repo"), Path(temp, "remote")

        def git(*args, stopped=None):
            run = subprocess.run(["git", *args], cwd=repo, env=env, text=True, capture_output=True)
            told = run.stdout + run.stderr
            if stopped is None:
                assert not run.returncode, f"{args} failed: {told}"
            else:
                assert run.returncode and stopped in told, f"{args} was not stopped for {stopped}: {told}"
                assert not any(secret in told for secret in SECRETS.values()), "The whole secret was shown"
                assert not any(f"{secret[:4]}…" in told for secret in SECRETS.values()), "The start of a secret was shown"

        def write(name, text):
            path = repo / name
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(text if isinstance(text, bytes) else text.encode())
            git("add", "-Af")

        repo.mkdir()
        git("init", "-q", "-b", "main")
        git("init", "-q", "--bare", str(remote))
        git("remote", "add", "origin", str(remote))
        git("config", "core.hooksPath", ".githooks")
        for name in ("scripts/check-secrets.py", ".githooks/pre-commit", ".githooks/pre-push"):
            (repo / name).parent.mkdir(exist_ok=True)
            shutil.copy(ROOT / name, repo / name)
        write("notes ä.md", FINE)
        git("commit", "-qm", "Start")
        git("push", "-q", "origin", "main")

        for kind, secret in SECRETS.items():
            write("src/new file.rs", f"// First line\n{secret}\n")
            git("commit", "-qm", "Add", stopped=f"src/new file.rs:2: {kind}, ")
            # Not every way to commit runs the first hook.
            git("commit", "-qnm", "Add")
            git("push", "-q", "origin", "main", stopped=f"src/new file.rs:2: {kind}, ")
            git("reset", "-q", "--hard", "origin/main")

        key = SECRETS["GitHub token"]
        for name, data in {
            "picture.png": b"\x89PNG\0\0" + key.encode() + b"\0\1",
            "windows.txt": key.encode("utf-16"),
            "text.json": f'"one\\n{key}"'.encode(),
        }.items():
            write(name, data)
            git("commit", "-qm", "Add", stopped=f"{name}:1: GitHub token")
            git("reset", "-q", "--hard")
        for name in (".env", "web/.env.local", "id_ed25519", "sign.p12"):
            write(name, "x")
            git("commit", "-qm", "Add", stopped=f"{name}: a file")
            git("reset", "-q", "--hard")
        write(".env.example", "KEY=")
        git("commit", "-qm", "Show the settings")

        # A new name or a new line counts as much as a new file.
        git("mv", "notes ä.md", ".env")
        git("commit", "-qm", "Move", stopped=".env: a file")
        git("reset", "-q", "--hard")
        write("notes ä.md", FINE + key)
        git("commit", "-qm", "Change", stopped=f"notes ä.md:{FINE.count(chr(10)) + 1}: GitHub token")
        git("reset", "-q", "--hard")

        # Only what will be committed counts, not what is still being written.
        write("draft.md", "Fine")
        (repo / "draft.md").write_text(key)
        git("commit", "-qm", "Draft")
        git("checkout", "-q", ".")

        # A later commit that takes it out leaves it in the history.
        write("draft.md", key)
        git("commit", "-qnm", "Add a key")
        write("draft.md", "Fine")
        git("commit", "-qm", "Take it out")
        git("push", "-q", "origin", "main", stopped="Add a key")
        git("push", "-q", "origin", "main:refs/heads/new", stopped="draft.md:1: GitHub token")
        git("tag", "-a", "v1", "-m", "Tag")
        git("push", "-q", "origin", "v1", stopped="draft.md:1: GitHub token")
        git("tag", "-d", "v1")
        git("reset", "-q", "--hard", "HEAD~2")
        git("commit", "-q", "--allow-empty", "-m", f"Use {key}")
        git("push", "-q", "origin", "main", stopped="the message of commit")
        git("reset", "-q", "--hard", "HEAD~1")

        # What the remote has already does not stop the next push.
        git("commit", "-q", "--allow-empty", "-m", f"Use {key}")
        git("push", "-q", "--no-verify", "origin", "main")
        write("more.md", "Fine")
        git("commit", "-qm", "More")
        git("push", "-q", "origin", "main", "main:refs/heads/other")
        git("push", "-q", "origin", ":other")
        write("more.md", "More")
        git("commit", "-qm", "By address")
        git("push", "-q", str(remote), "main")

        # What another remote has is still new to this one.
        git("init", "-q", "--bare", f"{remote}-own")
        git("remote", "add", "own", f"{remote}-own")
        git("commit", "-q", "--allow-empty", "-m", f"Use {key}")
        git("push", "-q", "--no-verify", "own", "main")
        git("push", "-q", "origin", "main", stopped="the message of commit")
        git("reset", "-q", "--hard", "HEAD~1")

        # A linked worktree uses the same hooks.
        git("worktree", "add", "-q", str(Path(temp, "linked")))
        repo = Path(temp, "linked")
        write("src/key.rs", key)
        git("commit", "-qm", "Add", stopped="src/key.rs:1: GitHub token")
    print(f"All {len(SECRETS)} kinds of keys were stopped")


if __name__ == "__main__":
    main()
