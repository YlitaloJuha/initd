"""Remove what initd never draws from its fonts. Needs fontTools. See assets/fonts/README.md.

egui 0.33 reads outlines, widths and the character map. It has no use for hinting, ligatures,
kerning or alternates. A fallback keeps each character that a bundled font before it may lack.
"""
from pathlib import Path
import sys

from fontTools import subset
from fontTools.ttLib import TTFont

FONTS = Path(__file__).resolve().parents[1] / "assets/fonts"
UPSTREAM = Path(sys.argv[1])
IGNORED = {0x534D, 0x5350, 0xE0FF, 0xEFFD, 0xF0FF, 0xF200}  # egui never draws these from its own fonts


def chars(path):
    return set(TTFont(path).getBestCmap())


def write(source, keep):
    options = subset.Options(hinting=False, layout_features=[], notdef_outline=True, name_IDs=["*"])
    options.drop_tables += ["GDEF", "GPOS", "GSUB", "STAT", "TTFA"]
    font = subset.load_font(source, options)
    if source.name == "Ubuntu-Light.ttf":  # The licence asks for a new name.
        for record in font["name"].names:
            if record.nameID in (1, 4, 6):
                record.string = str(record) + ("-derivative-initd" if record.nameID == 6 else " derivative initd")
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=keep)
    subsetter.subset(font)
    font.save(FONTS / source.name)


mono, inter = chars(FONTS / "JetBrainsMono-Regular.ttf"), chars(FONTS / "Inter-Regular.ttf")
fallbacks = [UPSTREAM / f"{name}.ttf" for name in ("Hack-Regular", "Ubuntu-Light", "emoji-icon-font")]
hack, ubuntu, emoji = map(chars, fallbacks)
# Text falls back from Inter, code from JetBrains Mono and then Hack.
both = (mono | hack) & inter | IGNORED
write(fallbacks[0], hack - mono)
write(fallbacks[1], ubuntu - both)
write(fallbacks[2], emoji - both - ubuntu - chars(UPSTREAM / "NotoEmoji-Regular.ttf"))
for name in ("JetBrainsMono-Regular", "Inter-Regular", "Inter-Medium", "Lucide"):
    write(FONTS / f"{name}.ttf", chars(FONTS / f"{name}.ttf"))
