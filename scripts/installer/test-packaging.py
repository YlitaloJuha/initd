"""Offline release checks. Pass a macOS setup ZIP to verify both signed payloads."""
import json
import plistlib
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parents[2]
GNU = runpy.run_path(str(ROOT / "scripts/installer/windows-gnu.py"))
CREDITS = ROOT / "licenses/THIRD-PARTY.txt"


class Packaging(unittest.TestCase):
    def test_custom_cargo_path_and_fresh_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root / "dist"
            out.mkdir()
            archive = out / "initd-windows-arm64.zip"
            with zipfile.ZipFile(archive, "w") as old:
                old.writestr("obsolete.dll", b"stale")
            binary = root / "custom target/initd.exe"
            binary.parent.mkdir()
            header = bytes(60) + (64).to_bytes(4, "little") + b"PE\0\0\x64\xaa"
            binary.write_bytes(header + b"fresh")
            (root / "arm64").mkdir()
            (root / "arm64/WebView2Loader.dll").write_bytes(header + b"loader")
            rust = root / "COPYRIGHT-library.html"
            rust.write_bytes(b"std")
            meta = {"resolve": {"root": "app"}, "packages": [
                {"name": "webview2-com-sys", "manifest_path": str(root / "Cargo.toml")}]}
            msg = {"reason": "compiler-artifact", "package_id": "app",
                   "target": {"name": "initd"}, "executable": str(binary)}
            build = b"\n".join(json.dumps(m).encode() for m in [
                dict(msg, package_id="other", executable="wrong.exe"), msg])
            with patch.object(subprocess, "check_output",
                              side_effect=[json.dumps(meta), build]):
                GNU["package"](out, rust, "")
            with zipfile.ZipFile(archive) as zip_file:
                self.assertEqual(set(zip_file.namelist()), {
                    "initd.exe", "WebView2Loader.dll", "THIRD-PARTY.txt", "LICENSE.txt", rust.name})
                self.assertEqual(zip_file.read("initd.exe"), binary.read_bytes())
                self.assertEqual(zip_file.read("THIRD-PARTY.txt"), CREDITS.read_bytes())
                self.assertEqual(zip_file.read(rust.name), rust.read_bytes())
            binary.write_bytes(header[:-2] + b"\x64\x86")
            with patch.object(subprocess, "check_output", side_effect=[json.dumps(meta), build]):
                with self.assertRaisesRegex(ValueError, "ARM64"):
                    GNU["package"](out, rust, "")
            with patch.object(subprocess, "check_output", side_effect=[json.dumps(meta), b""]):
                with self.assertRaises(ValueError):
                    GNU["package"](out, rust, "")

    def test_site_license(self):
        self.assertEqual((ROOT / "LICENSE").read_bytes(), (ROOT / "website/assets/LICENSE.txt").read_bytes())

    def test_mac_resources(self):
        if not setup:
            self.skipTest("Pass a macOS setup ZIP")
        sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
        rust = Path(sysroot) / "share/doc/rust/COPYRIGHT-library.html"
        with zipfile.ZipFile(setup) as outer:
            resources = "initd Setup.app/Contents/Resources/"
            with tempfile.TemporaryDirectory() as tmp:
                subprocess.run(["aa", "extract", "-d", tmp], input=outer.read(resources + "initd.aar"), check=True)
                contents = Path(tmp) / "initd Rust.app/Contents"
                for program in (outer.read("initd Setup.app/Contents/MacOS/setup"), (contents / "MacOS/initd").read_bytes()):
                    self.assertNotIn(f"{Path.home()}/".encode(), program, "A build path names this account")
                info = plistlib.loads((contents / "Info.plist").read_bytes())
                self.assertEqual(info["NSHumanReadableCopyright"], "© 2026 Juha Ylitalo")
                self.assertEqual((contents / "Resources/Credits.html").read_bytes(),
                                 (ROOT / "scripts/Credits.html").read_bytes())
                for name, source in (("LICENSE.txt", ROOT / "LICENSE"), (CREDITS.name, CREDITS), (rust.name, rust)):
                    expected = source.read_bytes()
                    self.assertTrue(expected)
                    self.assertEqual(outer.read(resources + name), expected)
                    self.assertEqual((contents / "Resources" / name).read_bytes(), expected)


if __name__ == "__main__":
    setup = sys.argv.pop(1) if len(sys.argv) > 1 else None
    unittest.main()
