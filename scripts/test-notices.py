"""Exercise the notification test app's lifecycle without signing or launching it."""
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import unittest


class NoticeApp(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name).resolve()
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
        for name in ("open", "codesign"):
            stub = root / name
            stub.write_text("#!/bin/sh\nexit 0\n")
            stub.chmod(0o755)
        self.env = dict(os.environ, HOME=str(self.home), PATH=f"{root}:/usr/bin:/bin")

    def call(self, operation, status=0):
        result = subprocess.run(["sh", self.script, operation], env=self.env, text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=10)
        self.assertEqual(result.returncode, status, result.stdout)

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
        # A build leaves its cache there, and its work too if it was stopped.
        for name in ("target/release", "work-a1b2c3/source"):
            (self.dest / name).mkdir(parents=True)
        self.call("remove")
        self.assertFalse(self.project.exists())
        self.assertFalse(self.data.exists())
        self.assertFalse(self.dest.exists())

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
