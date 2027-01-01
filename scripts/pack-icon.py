"""Put the app artwork into an icon file as it is. iconutil compresses it again, and worse."""
from pathlib import Path
import sys

icon = Path(sys.argv[1])
art = {}  # by width and height
for path in (Path(__file__).resolve().parents[1] / "assets/initd.iconset").glob("*.png"):
    data = path.read_bytes()
    art[data[16:24]] = data
old, new, at = icon.read_bytes(), b"", 8
while at < len(old):
    size = int.from_bytes(old[at + 4:at + 8], "big")
    data = old[at + 8:at + size]
    if data.startswith(b"\x89PNG"):
        data = art[data[16:24]]
    new += old[at:at + 4] + (len(data) + 8).to_bytes(4, "big") + data
    at += size
icon.write_bytes(b"icns" + (len(new) + 8).to_bytes(4, "big") + new)
