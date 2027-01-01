"""Check static site links and exercise both download templates offline."""
import hashlib
from html.parser import HTMLParser
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
SITE = ROOT / "website"


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.path = path
        self.ids = set()
        self.links = []
        self.feed(path.read_text(encoding="utf-8"))
        self.close()

    def handle_starttag(self, tag, attrs):
        attributes = dict(attrs)
        for key, value in attrs:
            if key == "id":
                if value in self.ids:
                    raise SystemExit(f"Duplicate anchor in {self.path}: {value}")
                self.ids.add(value)
            if key in ("src", "href") and value:
                self.links.append(value)
            if key == "srcset" and value:
                # The site uses local assets, with optional density or width descriptors.
                self.links.extend(item.split()[0] for item in value.split(",") if item.strip())
        if tag == "meta" and attributes.get("property") == "og:image":
            self.links.append(attributes["content"])
        if tag == "img" and ("data-editor" in attributes or "data-group" in attributes):
            image = attributes["src"]
            if not image.endswith("-dark.png"):
                raise SystemExit(f"Expected a dark screenshot for the theme switch: {image}")
            self.links.append(image.removesuffix("-dark.png") + "-light.png")


def check_site(site=SITE):
    site = site.resolve()
    if not (site / "index.html").is_file():
        raise SystemExit(f"Missing landing page: {site / 'index.html'}")
    pages = {path: Page(path) for path in site.rglob("*.html")}
    sources = {path: page.links for path, page in pages.items()}
    for path in site.rglob("*.css"):
        css = path.read_text(encoding="utf-8")
        sources[path] = re.findall(r"""url\(\s*['"]?([^'")\s]+)['"]?\s*\)""", css)
    for path, links in sources.items():
        for link in links:
            url = urlsplit(link)
            if url.scheme in ("https", "mailto"):
                continue
            target = (path.parent / url.path).resolve() if url.path else path
            if target.is_dir():
                target /= "index.html"
            if url.scheme or url.netloc or site not in target.parents or not target.is_file():
                raise SystemExit(f"Invalid local link in {path}: {link}")
            if url.fragment and (target not in pages or url.fragment not in pages[target].ids):
                raise SystemExit(f"Missing anchor in {path}: {link}")


def check_downloads(folder):
    version = re.search(r'^version = "([0-9.]+)"$', (ROOT / "Cargo.toml").read_text(), re.M)[1]
    command = [sys.executable, ROOT / "scripts/prepare-downloads.py", folder]
    for platform in ("macos-universal", "windows-x64", "windows-arm64"):
        base = f"initd-{version}-{platform}"
        mac = platform.startswith("macos")
        package = folder / (base + ("-setup.zip" if mac else "-setup.exe"))
        data = platform.encode()
        package.write_bytes(data)
        checksum = folder / ((base if mac else package.name) + ".sha256")
        checksum.write_text(f"{hashlib.sha256(data).hexdigest()}  {package.name}\n")
    output = subprocess.check_output(command, text=True)
    for package in folder.glob("*-setup.*"):
        if package.suffix != ".sha256" and output.count(f"/download/v{version}/{package.name}") != 2:
            raise SystemExit(f"Missing download link for {package.name}")
    package = next(folder.glob("*.zip"))
    package.write_bytes(b"changed")
    failure = subprocess.run(command, capture_output=True, text=True)
    if not failure.returncode or "incorrect SHA-256" not in failure.stderr:
        raise SystemExit("Corrupt installer was not rejected by the checksum check")


if __name__ == "__main__":
    check_site()
    with tempfile.TemporaryDirectory() as folder:
        check_downloads(Path(folder))
