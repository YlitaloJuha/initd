"""Exercise the notification test app's lifecycle without signing or launching it."""
import os
from pathlib import Path
import plistlib
import shutil
import signal
import subprocess
import tempfile
import unittest


# Cargo as the build uses it. The program only names its data folder. STOP ends the script the
# way a power cut would, so that it cannot tidy up.
CARGO = r"""#!/bin/sh
if [ -n "${STOP:-}" ]; then kill -9 $PPID; exit 1; fi
mkdir -p "$CARGO_TARGET_DIR/release"
cat > "$CARGO_TARGET_DIR/release/initd" <<'END'
#!/bin/sh
echo "$HOME/Library/Application Support/dev.initd.initd-notices-test"
END
chmod +x "$CARGO_TARGET_DIR/release/initd"
"""


class NoticeApp(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = root = Path(temp.name).resolve()
        self.home = root / "home"
        self.home.mkdir()
        self.project = self.home / "initd-notices-test"
        self.data = self.home / "Library/Application Support/dev.initd.initd-notices-test"
        self.script = root / "scripts/notices-test.sh"
        self.script.parent.mkdir()
        shutil.copy(Path(__file__).with_name(self.script.name), self.script)
        self.dest = root / "build/notices-test"
        app = self.dest / "initd Test.app/Contents"
        app.mkdir(parents=True)
        info = {"CFBundleIdentifier": "dev.initd.notices-test"}
        (app / "Info.plist").write_bytes(plistlib.dumps(info))
        # What the build takes from the last commit.
        shutil.copy(Path(__file__).with_name("rust-Info.plist"), self.script.parent)
        source = root / "commit/src"
        source.mkdir(parents=True)
        (source / "store.rs").write_text('"initd-rust"\n')
        (source / "lib.rs").write_text("")
        (source / "main.rs").write_text("fn main() {\n}\n")
        for name, text in {
            "open": "", "codesign": "", "iconutil": "", "cargo": CARGO,
            "git": f'tar -c -C "{root}/commit" src\n',
        }.items():
            stub = root / name
            stub.write_text(text if text.startswith("#!") else f"#!/bin/sh\n{text}")
            stub.chmod(0o755)
        self.env = dict(os.environ, HOME=str(self.home), PATH=f"{root}:/usr/bin:/bin")
        self.env.pop("CARGO_TARGET_DIR", None)

    def call(self, operation, status=0, **env):
        result = subprocess.run(["sh", self.script, operation], env=dict(self.env, **env),
                                text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                timeout=10)
        self.assertEqual(result.returncode, status, result.stdout)
        return result.stdout

    def entries(self):
        return sorted(p.name for p in self.dest.iterdir())

    def test_existing_project_is_left_alone(self):
        self.project.mkdir()
        file = self.project / "mine"
        file.write_text("unrelated")
        self.call("remove", status=1)
        self.assertEqual(file.read_text(), "unrelated")
        self.call("start", status=1)

    def test_own_project_can_be_reused_then_removed(self):
        self.call("start")
        (self.project / "example").write_text("created during the test")
        self.call("start")
        self.assertTrue((self.project / "example").is_file())
        self.assertTrue(self.data.is_dir())
        self.call("remove")
        self.assertFalse(self.project.exists())
        self.assertFalse(self.data.exists())
        self.assertFalse(self.dest.exists())

    def test_removal_takes_what_builds_left_behind(self):
        self.call("build")
        self.assertEqual(self.entries(), ["initd Test.app", "target"])
        # Stopped, a build leaves its work folder. The app of the build before is gone by then.
        self.call("build", status=-signal.SIGKILL, STOP="1")
        self.assertRegex(" ".join(self.entries()), "^target work-.{6}$")
        self.call("remove")
        self.assertFalse(self.dest.exists())
        # Another cache belongs to someone else.
        cache = self.root / "cache"
        self.call("build", CARGO_TARGET_DIR=str(cache))
        self.assertEqual(self.entries(), ["initd Test.app"])
        self.call("remove", CARGO_TARGET_DIR=str(cache))
        self.assertTrue((cache / "release/initd").is_file())

    def test_removal_leaves_what_no_build_made(self):
        mark = ".initd-notices-test"
        elsewhere = self.home / "elsewhere"
        elsewhere.mkdir()
        (elsewhere / mark).write_text("dev.initd.notices-test\n")
        for name in ("work-orders", "work-copied", "work-marked", "target"):
            (self.dest / name).mkdir()
            (self.dest / name / "mine").write_text("unrelated")
        (self.dest / "work-copied" / mark).write_text("another test\n")
        (self.dest / "work-marked" / mark).symlink_to(elsewhere / mark)
        (self.dest / "work-report").write_text("unrelated")
        (self.dest / "work-linked").symlink_to(elsewhere, target_is_directory=True)
        (self.dest / "work-broken").symlink_to(self.home / "nowhere")
        before = self.entries()
        # A build does not make the folder its own by using it.
        self.call("build")
        said = self.call("remove")
        before.remove("initd Test.app")
        self.assertEqual(self.entries(), before)
        for name in before:
            self.assertIn(f"{self.dest / name}\n", said)
            if (self.dest / name).is_dir() and name != "work-linked":
                self.assertEqual((self.dest / name / "mine").read_text(), "unrelated")
        self.assertEqual([p.name for p in elsewhere.iterdir()], [mark])
        shutil.rmtree(self.dest / "target")
        (self.dest / "target").symlink_to(elsewhere, target_is_directory=True)
        self.call("remove")
        self.assertTrue((self.dest / "target").is_symlink())
        self.assertEqual([p.name for p in elsewhere.iterdir()], [mark])

    def test_removal_checks_every_folder_before_deleting_anything(self):
        self.call("start")
        (self.data / ".initd-notices-test").unlink()
        self.call("remove", status=1)
        self.assertTrue(self.project.is_dir())
        self.assertTrue(self.data.is_dir())

    def test_a_link_to_another_project_is_refused(self):
        elsewhere = self.home / "other"
        elsewhere.mkdir()
        self.project.symlink_to(elsewhere, target_is_directory=True)
        self.call("start", status=1)
        self.call("remove", status=1)
        self.assertTrue(self.project.is_symlink())
        self.assertEqual(list(elsewhere.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
