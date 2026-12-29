# Desktop fonts

The application embeds these assets. Building and running initd needs no font download.

- Inter Regular and Medium are Latin faces from [@fontsource-variable/inter 5.3.0](https://www.npmjs.com/package/@fontsource-variable/inter/v/5.3.0). Both come from `files/inter-latin-wght-normal.woff2`. Use fontTools with Brotli support to instantiate `wght=400` and `wght=560` with `fontTools.varLib.instancer.instantiateVariableFont`, set the returned font’s `flavor` to `None` and save as TrueType. Retain the [Inter license](../../licenses/Inter.txt).
- Lucide.ttf is a subset of [lucide-static 0.564.0](https://www.npmjs.com/package/lucide-static/v/0.564.0). Each icon in [art.rs](../../src/ui/art.rs) maps a named glyph in `font/info.json` to its original Unicode code point. Subset `font/lucide.ttf` with fontTools using those code points. Keep the [Lucide and Feather notices](../../licenses/Lucide.txt). Lucide has a dedicated family so code and chat never use its private-use glyphs as a fallback.
- JetBrains Mono Regular 2.304 is used for code. See [OFL.txt](OFL.txt).
- Noto Emoji 3.002 draws the emoji, in one color. It comes from [google/fonts](https://github.com/google/fonts/tree/b979dba422e445492b0eb9951ac52ee0b4d648c3/ofl/notoemoji) at commit `b979dba422e445492b0eb9951ac52ee0b4d648c3`: `ofl/notoemoji/NotoEmoji[wght].ttf`, 1,982,596 bytes, SHA-256 `de6c18832938afc99caf132b39d6a30a19bac7f2e812e28db2535b4608d27551`. It has every emoji up to Unicode 15.1. Retain the [Noto Emoji license](../../licenses/NotoEmoji.txt). See below for what initd changes in it.
- Hack, Ubuntu Light and the emoji icon font are egui's fallbacks from [epaint_default_fonts 0.33.3](https://crates.io/crates/epaint_default_fonts/0.33.3), without the characters that a bundled font before them always covers. Their licenses are in [supplements](../../licenses/supplements) and the [release notices](../../licenses/THIRD-PARTY.txt).

[subset-fonts.py](../../scripts/subset-fonts.py) writes the fallbacks and removes hinting, ligatures, kerning and alternates from every font here, as egui 0.33 reads none of them. No character that initd shows is lost. Put a new upstream file of Inter, JetBrains Mono or Lucide in this folder first, then run `python3 scripts/subset-fonts.py FONTS NOTO` with the `fonts` folder of the crate and the downloaded Noto Emoji file. Check again what egui reads before moving to a newer version.

egui draws one glyph for each character and never joins a sequence into one picture. The script therefore changes Noto Emoji so that a sequence reads well as separate parts:

- Variation selectors, skin tones and the tags of regional flags have no picture and no width. A joiner is hidden by egui.
- The letters of a flag stand close together, so 🇫🇮 reads as FI.
- The frame of a key goes around the digit before it, as in 1️⃣.
- Plain signs that no other bundled font has, such as ℹ ↩ ⏯, lose the black box around them.

The emoji icon font keeps the signs that Noto Emoji puts in a black box, such as ⏺ ⏸ ▶ ➡ ♾ ☯, as programs use them as plain signs. The script lists them. It leaves out full-width signs such as （ and ！, so that they come from the same font of the system as the Chinese or Japanese letters around them. The same input files always give the same fonts, byte for byte.

The [tests](../../src/ui/tests/emoji.rs) check this in every text font.

After changing these assets regenerate the release notices with `python3 scripts/release-notices.py` and verify with `python3 scripts/release-notices.py --check`.
