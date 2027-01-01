"""Exercise the test scripts with real Cargo runs in a disposable Git repository."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class Proof(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "a checkout"
        self.src = self.root / "src"
        self.src.mkdir(parents=True)
        scripts = self.root / "scripts"
        scripts.mkdir()
        shutil.copy(Path(__file__).with_name("prove-test.sh"), scripts)
        shutil.copy(Path(__file__).with_name("run-ignored.sh"), scripts)
        self.env = {k: v for k, v in os.environ.items()
                    if not k.startswith("GIT_") and k != "CARGO_TARGET_DIR"}
        self.env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1",
                        CARGO_NET_OFFLINE="true")
        (self.root / "Cargo.toml").write_text(
            '[package]\nname = "probe"\nversion = "1.0.0"\nedition = "2024"\n')
        (self.src / "lib.rs").write_text("pub fn total() -> u32 { 4 }\n")
        self.command("git", "init", "-q")
        self.command("cargo", "generate-lockfile")

    def command(self, *args, status=0):
        run = subprocess.run(args, cwd=self.root, env=self.env, text=True,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.assertEqual(run.returncode, status, run.stdout)
        return run.stdout

    def commit(self):
        self.command("git", "add", ".")
        self.command("git", "-c", "user.name=Tester", "-c", "user.email=t@example.invalid",
                     "commit", "-qm", "base")

    def prove(self, name, status):
        return self.command("sh", "scripts/prove-test.sh", name, status=status)

    def test_explicit_checks_need_every_requested_test(self):
        (self.src / "lib.rs").write_text("""
#[test] #[ignore] fn first() { println!("first ran"); }
#[test] #[ignore] fn second() {}
#[test] #[ignore] fn second_extra() { panic!("wrong test"); }
#[test] fn regular() {}
""")
        run = ("sh", "scripts/run-ignored.sh")
        self.assertIn("first ran", self.command(*run, "first", "second"))
        self.assertIn("2 passed", self.command(*run, "--release", "first", "second"))
        for missing in ("unknown", "sec", "regular"):
            self.assertIn("Expected 1", self.command(*run, missing, status=1))
            self.assertIn("Expected 2", self.command(*run, "first", missing, status=1))
        self.assertIn("wrong test", self.command(*run, "second_extra", status=101))
        self.command(*run, status=2)

    def test_only_a_failure_of_the_same_test_counts(self):
        self.commit()
        (self.src / "lib.rs").write_text("""
pub fn total() -> u32 { 5 }
#[cfg(test)]
mod tests {
    #[test] fn corrected() { assert_eq!(super::total(), 5); }
    #[test] fn unchanged() { assert!(super::total() > 0); }
    #[test] fn broken() { assert_eq!(super::total(), 0); }
    #[test] #[ignore] fn skipped() {}
}
""")
        self.assertIn("Proved", self.prove("corrected", 0))
        self.assertIn("Passes on", self.prove("unchanged", 1))
        self.assertIn("Fails with the change", self.prove("broken", 1))
        for name in ("absent", "skipped"):
            self.assertIn("No test ran", self.prove(name, 2))
        self.assertIn("Not proved", self.prove("tests::", 1))

    def test_unrelated_failure_with_the_same_count_is_inconclusive(self):
        (self.src / "lib.rs").write_text("mod old;\n")
        (self.src / "old.rs").write_text('#[test]\nfn example() { panic!("unrelated"); }\n')
        self.commit()
        (self.src / "lib.rs").write_text("mod new;\n")
        (self.src / "new.rs").write_text("#[test]\nfn example() {}\n")
        (self.src / "old.rs").unlink()
        output = self.prove("example", 2)
        self.assertIn("different tests", output)

    def test_changing_only_the_expectation_is_not_a_production_fix(self):
        source = self.src / "lib.rs"
        source.write_text("pub fn total() -> u32 { 4 }\n"
                          "#[test] fn example() { assert_eq!(total(), 5); }\n")
        self.commit()
        source.write_text(source.read_text().replace("total(), 5", "total(), 4"))
        self.assertIn("Passes on", self.prove("example", 1))

    def test_test_only_helpers_travel_with_the_assertions(self):
        source = self.src / "lib.rs"
        source.write_text("pub fn total() -> u32 { 4 }\n"
                          "#[cfg(test)] pub(crate) mod test_support;\n"
                          "#[test] fn example() { test_support::check(total()); }\n")
        helper = self.src / "test_support.rs"
        helper.write_text("pub fn check(n: u32) { assert_eq!(n, 5); }\n")
        self.commit()
        helper.write_text(helper.read_text().replace("n, 5", "n, 4"))
        self.assertIn("Passes on", self.prove("example", 1))

    def test_child_modules_inherit_the_test_only_boundary(self):
        (self.src / "lib.rs").write_text(
            "pub fn total() -> u32 { 4 }\n"
            "#[cfg(test)]\nmod helpers;\n"
            "#[test] fn example() { helpers::nested::check(total()); }\n")
        folder = self.src / "helpers"
        folder.mkdir()
        (folder / "mod.rs").write_text("pub mod nested;\n")
        (folder / "nested.rs").write_text("mod expected;\npub use expected::check;\n")
        child = folder / "nested"
        child.mkdir()
        helper = child / "expected.rs"
        helper.write_text("pub fn check(n: u32) { assert_eq!(n, 5); }\n")
        self.commit()
        helper.write_text(helper.read_text().replace("n, 5", "n, 4"))
        self.assertIn("Passes on", self.prove("example", 1))

    def test_only_the_test_module_uses_the_new_helper(self):
        (self.src / "lib.rs").write_text("mod pieces;\n")
        module = self.src / "pieces.rs"
        module.write_text("mod data;\n#[cfg(test)]\nmod checks;\n"
                          "#[test] fn example() { checks::check(data::total()); }\n")
        folder = self.src / "pieces"
        folder.mkdir()
        (folder / "data.rs").write_text("pub fn total() -> u32 { 4 }\n")
        checks = folder / "checks.rs"
        checks.write_text("pub fn check(n: u32) { assert_eq!(n, 4); }\n")
        self.commit()
        checks.write_text("pub fn check(n: u32) { assert_eq!(n, 5); }\n")
        (folder / "data.rs").write_text("pub fn total() -> u32 { 5 }\n")
        self.assertIn("Proved", self.prove("example", 0))

    def test_an_embedded_test_cannot_silently_run_the_old_assertion(self):
        source = self.src / "lib.rs"
        source.write_text("pub mod nested {\n"
                          "    #[test]\n"
                          "    fn example() { assert_eq!(2 + 2, 5); }\n}\n")
        self.commit()
        source.write_text(source.read_text().replace("2 + 2, 5", "2 + 2, 4"))
        self.assertIn("Could not run", self.prove("example", 2))

    def test_a_filter_with_a_passing_control_is_not_proved(self):
        self.commit()
        (self.src / "lib.rs").write_text("""
pub fn total() -> u32 { 5 }
#[cfg(test)]
mod tests {
    #[test] fn corrected() { assert_eq!(super::total(), 5); }
    #[test] fn control() { assert!(super::total() > 0); }
}
""")
        output = self.prove("tests::", 1)
        self.assertIn("Passes on", output)
        self.assertIn("tests::control", output)
        self.assertIn("Only these fail there:\n  tests::corrected", output)

    def test_a_passing_summary_cannot_mask_an_aborted_command(self):
        self.commit()
        cargo = self.root / "cargo"
        cargo.write_text("#!/bin/sh\necho 'test example ... ok'\n"
                         "echo 'test result: ok. 1 passed; 0 failed; 0 ignored'\nexit 9\n")
        cargo.chmod(0o755)
        self.env["PATH"] = str(self.root) + os.pathsep + self.env["PATH"]
        self.assertIn("run broke off", self.prove("example", 2))


if __name__ == "__main__":
    unittest.main()
