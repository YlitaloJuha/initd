"""Commit and push made-up keys in a temporary repository. Each must be stopped."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
# In parts, so that this file passes the check itself.
MIX = "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0Ya"
HEX = "3f9a1c7e5b2d8046" * 4
SECRETS = {
    "AWS access key ID": "ASIA" + "QWERTYUIOPASDFGH",
    "AWS secret key": 'aws_secret_access_key = "' + MIX + 'Kq3Wz8Pm"',
    "Anthropic key": "sk-ant-" + "api03-" + MIX,
    "OpenAI key": "sk-" + "proj-" + MIX,
    "GitHub token": "ghp_" + MIX + "Ab12",
    "GitLab token": "glpat-" + MIX[:20],
    "Slack token": "xoxb-" + "123456789012-" + MIX,
    "Discord webhook": "https://discord.com/api/" + "webhooks/123456789012345678/" + MIX,
    "Google key": "AIza" + MIX + "abc",
    "Azure key": "AccountKey=" + MIX * 2,
    "Stripe key": "sk_live_" + MIX,
    "npm token": "npm_" + MIX + "Ab12",
    "PyPI token": "pypi-" + MIX * 2,
    "crates.io token": "cio" + MIX,
    "Hugging Face token": "hf_" + MIX,
    "SendGrid key": "SG." + MIX[:22] + "." + MIX,
    "Telegram token": "1234567890:" + "AA" + MIX + "a",
    "DigitalOcean token": "dop_v1_" + HEX,
    "Shopify token": "shpat_" + HEX[:32],
    "signed token (JWT)": "eyJ" + MIX + ".eyJ" + MIX + "." + MIX,
    "private key": "-----BEGIN OPENSSH " + "PRIVATE KEY-----\n" + MIX * 2 + "\n",
    "password in an address": "postgres://admin:" + "hunter2@db.company.com/live",
    "password or token": 'let api_key: &str = "' + MIX + '";',
}
FINE = """
AKIAIOSFODNN7EXAMPLE is the sample of AWS. ghp_abc and sk-proj-fakekey are too short.
-----BEGIN RSA PRIVATE KEY----- alone holds nothing.
https://user:pass@host/a and https://me:hunter2@example.com and https://me:${TOKEN}@git.company.com
password = "correct horse battery staple"; token = "token-name-in-the-settings"; secret: "${{secrets.DEPLOY_KEY_2}}"
51f802dde1f5c8b0567696fe2fb85b74d1159c7c sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=
"""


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

        # A linked worktree uses the same hooks.
        git("worktree", "add", "-q", str(Path(temp, "linked")))
        repo = Path(temp, "linked")
        write("src/key.rs", key)
        git("commit", "-qm", "Add", stopped="src/key.rs:1: GitHub token")
    print(f"All {len(SECRETS)} kinds of keys were stopped")


if __name__ == "__main__":
    main()
