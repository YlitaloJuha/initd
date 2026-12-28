"""Verify that the offline site check rejects broken variants and links."""
from pathlib import Path
import runpy
import tempfile
import unittest

check_site = runpy.run_path(str(Path(__file__).with_name("check-publication.py")))["check_site"]


class Publication(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.site = Path(temp.name).resolve() / "website"
        (self.site / "guide").mkdir(parents=True)
        self.landing = self.site / "index.html"
        self.landing.write_text(
            """<meta property="og:image" content="share.png">
            <link rel="stylesheet" href="style.css">
            <a href="guide/#start">Guide</a>
            <picture><source srcset="one.gif 1x, two.gif 2x">
            <img data-group src="group-dark.png"></picture>
            <img data-editor src="editor-dark.png">""", encoding="utf-8"
        )
        self.guide = self.site / "guide/index.html"
        self.guide.write_text('<a id="start" href="../">Home</a>', encoding="utf-8")
        (self.site / "style.css").write_text(
            "@font-face {src: url('font.ttf')}", encoding="utf-8"
        )
        self.assets = (
            "share.png", "one.gif", "two.gif", "group-dark.png", "group-light.png",
            "editor-dark.png", "editor-light.png", "font.ttf",
        )
        for asset in self.assets:
            (self.site / asset).touch()
        check_site(self.site)

    def test_every_image_variant_and_font_is_required(self):
        for asset in self.assets:
            with self.subTest(asset=asset):
                path = self.site / asset
                path.unlink()
                with self.assertRaisesRegex(SystemExit, asset):
                    check_site(self.site)
                path.touch()

    def test_missing_and_duplicate_anchors(self):
        self.guide.write_text("<h1>Start</h1>", encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "Missing anchor"):
            check_site(self.site)
        self.guide.write_text('<h1 id="start"></h1><p id="start"></p>', encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "Duplicate.*start"):
            check_site(self.site)

    def test_a_real_file_outside_the_published_folder_is_unreachable(self):
        (self.site.parent / "notes.txt").touch()
        self.landing.write_text('<a href="../notes.txt">Notes</a>', encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "notes.txt"):
            check_site(self.site)

    def test_an_empty_site_cannot_pass(self):
        self.landing.unlink()
        self.guide.unlink()
        with self.assertRaisesRegex(SystemExit, "index.html"):
            check_site(self.site)


if __name__ == "__main__":
    unittest.main()
