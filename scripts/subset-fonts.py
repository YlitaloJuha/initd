"""Remove what initd never draws from its fonts. Needs fontTools. See assets/fonts/README.md.

egui 0.33 reads outlines, widths and the character map. It has no use for hinting, ligatures,
kerning or alternates. A fallback keeps each character that a bundled font before it may lack.
"""
from pathlib import Path
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.ttLib.scaleUpem import scale_upem
from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphCoordinates
from fontTools.varLib.instancer import instantiateVariableFont

FONTS = Path(__file__).resolve().parents[1] / "assets/fonts"
UPSTREAM, NOTO_EMOJI = map(Path, sys.argv[1:])
IGNORED = {0x534D, 0x5350, 0xE0FF, 0xEFFD, 0xF0FF, 0xF200}  # egui never draws these from its own fonts
KEYCAP = 0x20E3
FLAG_LETTERS = range(0x1F1E6, 0x1F200)
SKIN_TONES = range(0x1F3FB, 0x1F400)
VARIATIONS = range(0xFE00, 0xFE10)
TAGS = range(0xE0020, 0xE0080)
# Noto draws these in white on a black box. The icon font has the plain sign that programs mean,
# such as the bullet ⏺ and the ⏸ of Claude Code.
BOXED = set(map(ord, "⏏⏩⏪⏭⏮⏸⏹⏺▶☦☪☮☯☸♾♿⚛✝✡➡⬅⬆⬇"))
# Signs such as （ ） ！ stand in Chinese and Japanese text, whose fonts come from the system.
FULL_WIDTH = set(range(0xFF00, 0xFFF0))


def chars(path):
    return set(TTFont(path).getBestCmap())


def write(source, keep, font=None):
    options = subset.Options(hinting=False, layout_features=[], notdef_outline=True, name_IDs=["*"])
    options.drop_tables += ["GDEF", "GPOS", "GSUB", "STAT", "TTFA", "vhea", "vmtx"]
    font = font or subset.load_font(source, options)
    if source.name == "Ubuntu-Light.ttf":  # The licence asks for a new name.
        for record in font["name"].names:
            if record.nameID in (1, 4, 6):
                record.string = str(record) + ("-derivative-initd" if record.nameID == 6 else " derivative initd")
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=keep)
    subsetter.subset(font)
    font.save(FONTS / source.name)


def one_glyph_per_character(font):
    """Make the parts of a sequence readable side by side, as egui never joins them."""
    cmap, glyphs, widths = font.getBestCmap(), font["glyf"], font["hmtx"]
    # What only changes the character before it takes no space.
    hidden = "initd.hidden"
    font.setGlyphOrder(font.getGlyphOrder() + [hidden])
    glyphs[hidden], widths[hidden] = Glyph(), (0, 0)
    for table in font["cmap"].tables:
        if table.isUnicode() and table.format == 12:
            table.cmap.update(dict.fromkeys([*VARIATIONS, *SKIN_TONES, *TAGS], hidden))
    # The two letters of a flag stand together instead of an emoji's width apart.
    for letter in FLAG_LETTERS:
        glyph = glyphs[cmap[letter]]
        glyph.coordinates.translate((110 - glyph.xMin, 0))
        glyph.recalcBounds(glyphs)
        widths[cmap[letter]] = (glyph.xMax + 110, glyph.xMin)
    # The frame of a key goes around the digit before it. Both text fonts have digits of 0.6 em.
    # Only the frame's outer and inner line stay, without its shadow.
    key = glyphs[cmap[KEYCAP]]
    end = key.endPtsOfContours[1] + 1
    key.endPtsOfContours, key.numberOfContours = key.endPtsOfContours[:2], 2
    key.coordinates, key.flags = GlyphCoordinates(key.coordinates[:end]), key.flags[:end]
    key.coordinates.scale((0.85, 1.1))
    key.coordinates.translate((-1840, 60))
    key.recalcBounds(glyphs)
    widths[cmap[KEYCAP]] = (key.xMax + 60, key.xMin)
    # These are plain signs too, and no other bundled font has all of them. Their box goes.
    for sign in map(ord, "ℹ↔↕↖↗↘↙↩↪⏫⏬⏯◀⤴⤵"):
        glyph, start, contours = glyphs[cmap[sign]], 0, []
        for end in glyph.endPtsOfContours:
            contours.append((glyph.coordinates[start:end + 1], glyph.flags[start:end + 1]))
            start = end + 1
        # The box is the contour that reaches furthest.
        contours.remove(max(contours, key=lambda c: max(x for x, _ in c[0]) - min(x for x, _ in c[0])))
        glyph.coordinates = GlyphCoordinates([p for c, _ in contours for p in c])
        glyph.flags = bytearray(f for _, flags in contours for f in flags)
        glyph.endPtsOfContours, end = [], -1
        for points, _ in contours:
            end += len(points)
            glyph.endPtsOfContours.append(end)
        glyph.numberOfContours = len(contours)
        glyph.recalcBounds(glyphs)
        widths[cmap[sign]] = (widths[cmap[sign]][0], glyph.xMin)
    # A coarser grid of 512 steps to the em saves 45 KB. It moves no line by a visible amount.
    scale_upem(font, 512)
    return font


mono, inter = chars(FONTS / "JetBrainsMono-Regular.ttf"), chars(FONTS / "Inter-Regular.ttf")
fallbacks = [UPSTREAM / f"{name}.ttf" for name in ("Hack-Regular", "Ubuntu-Light", "emoji-icon-font")]
hack, ubuntu, icons = map(chars, fallbacks)
# Text falls back from Inter, code from JetBrains Mono and then Hack.
both = (mono | hack) & inter | IGNORED
noto = TTFont(NOTO_EMOJI, recalcTimestamp=False)  # The same input always gives the same file.
# Joiners are egui's own, and the private characters stand for old emoji of Japanese phones.
emoji = {c for c in noto.getBestCmap() if c > 0x20 and c != 0x200D and not 0xFE000 <= c < 0xFF000}
emoji = emoji - both - ubuntu - BOXED | {*VARIATIONS, *TAGS}
assert BOXED <= icons
write(fallbacks[0], hack - mono)
write(fallbacks[1], ubuntu - both)
write(fallbacks[2], icons - both - ubuntu - emoji - FULL_WIDTH)
write(FONTS / "NotoEmoji-Regular.ttf", emoji, one_glyph_per_character(instantiateVariableFont(noto, {"wght": 400})))
for name in ("JetBrainsMono-Regular", "Inter-Regular", "Inter-Medium", "Lucide"):
    write(FONTS / f"{name}.ttf", chars(FONTS / f"{name}.ttf"))
