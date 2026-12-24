# Desktop fonts

The application embeds these assets. Building and running initd needs no font download.

- Inter Regular and Medium are Latin faces from [@fontsource-variable/inter 5.3.0](https://www.npmjs.com/package/@fontsource-variable/inter/v/5.3.0). Both come from `files/inter-latin-wght-normal.woff2`. Use fontTools with Brotli support to instantiate `wght=400` and `wght=560` with `fontTools.varLib.instancer.instantiateVariableFont`, set the returned font’s `flavor` to `None` and save as TrueType. Retain the [Inter license](../../licenses/Inter.txt).
- Lucide.ttf is a subset of [lucide-static 0.564.0](https://www.npmjs.com/package/lucide-static/v/0.564.0). Each icon in [art.rs](../../src/ui/art.rs) maps a named glyph in `font/info.json` to its original Unicode code point. Subset `font/lucide.ttf` with fontTools using those code points. Keep the [Lucide and Feather notices](../../licenses/Lucide.txt). Lucide has a dedicated family so code and chat never use its private-use glyphs as a fallback.
- JetBrains Mono Regular 2.304 is used for code. See [OFL.txt](OFL.txt).
- Hack, Ubuntu Light and the emoji icon font are egui's fallbacks from [epaint_default_fonts 0.33.3](https://crates.io/crates/epaint_default_fonts/0.33.3), without the characters that a bundled font before them always covers. Noto Emoji comes straight from that crate. Its licenses are in the [release notices](../../licenses/THIRD-PARTY.txt).

[subset-fonts.py](../../scripts/subset-fonts.py) writes the fallbacks and removes hinting, ligatures, kerning and alternates from every font here, as egui 0.33 reads none of them. No character is lost. Put a new upstream file in this folder first, then run `python3 scripts/subset-fonts.py FONTS` with the `fonts` folder of the crate. Check again what egui reads before moving to a newer version.

After changing these assets regenerate the release notices with `python3 scripts/release-notices.py` and verify with `python3 scripts/release-notices.py --check`.
