"""Verify the disposable Git workspace and its cleanup in an isolated home."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


class Fixture(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name).resolve()
        self.workspace = self.home / "sample workspace"
        self.env = {k: v for k, v in os.environ.items()
                    if not k.startswith("GIT_") and k != "INITD_FIXTURE"}
        self.env.update(HOME=str(self.home), GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")

    def fixture(self, *args, status=0):
        command = [Path(__file__).with_name("fixture.sh").resolve(), self.workspace, *args]
        result = subprocess.run(command, cwd=self.home, env=self.env, text=True, timeout=60,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.assertEqual(result.returncode, status, result.stdout)

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.workspace / "demo",
                                       env=self.env, text=True, timeout=10)

    def test_an_existing_project_is_never_replaced(self):
        self.workspace.mkdir()
        data = self.workspace / ".notes"
        data.write_text("unrelated")
        self.fixture(status=2)
        self.assertEqual(data.read_text(), "unrelated")
        self.assertEqual(list(self.workspace.iterdir()), [data])

    def test_a_link_to_another_worktree_is_not_a_sample(self):
        project = self.home / "project"
        project.mkdir()
        data = project / "demo-hotfix"
        data.write_text("unrelated")
        self.workspace.mkdir()
        (self.workspace / ".initd-fixture").write_text("initd sample workspace\n")
        (self.workspace / ".worktrees").symlink_to(project, target_is_directory=True)
        self.fixture(status=2)
        self.assertEqual(data.read_text(), "unrelated")

    def test_refresh_replaces_the_sample_but_preserves_neighbors(self):
        self.fixture()
        self.assertIn("export const VAT", self.git("diff", "--", "src/cart.ts"))
        data = self.workspace / "notes"
        data.write_text("keep")
        self.fixture("merge")
        self.assertEqual(data.read_text(), "keep")
        self.assertEqual(self.git("diff", "--", "src/cart.ts"), "")
        self.assertIn("fix/cart-tax", self.git("branch", "--list"))
        self.assertIn("hotfix/timeout", self.git("worktree", "list"))
        self.assertTrue((self.workspace / "plc-line/.git").is_dir())


if __name__ == "__main__":
    unittest.main()
