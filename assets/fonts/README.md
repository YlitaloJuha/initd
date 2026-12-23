# Desktop fonts

The application embeds these assets. Building and running initd needs no font download.

- Inter Regular and Medium are Latin faces from [@fontsource-variable/inter 5.3.0](https://www.npmjs.com/package/@fontsource-variable/inter/v/5.3.0). Both come from `files/inter-latin-wght-normal.woff2`. Use fontTools with Brotli support to instantiate `wght=400` and `wght=560` with `fontTools.varLib.instancer.instantiateVariableFont`, set the returned font’s `flavor` to `None` and save as TrueType. Retain the [Inter license](../../licenses/Inter.txt).
- Lucide.ttf is a subset of [lucide-static 0.564.0](https://www.npmjs.com/package/lucide-static/v/0.564.0). Each icon in [art.rs](../../src/ui/art.rs) maps a named glyph in `font/info.json` to its original Unicode code point. Subset `font/lucide.ttf` with fontTools using those code points. Keep the [Lucide and Feather notices](../../licenses/Lucide.txt). Lucide has a dedicated family so code and chat never use its private-use glyphs as a fallback.
- JetBrains Mono Regular is used for code. See [OFL.txt](OFL.txt).

After changing these assets regenerate the release notices with `python3 scripts/release-notices.py` and verify with `python3 scripts/release-notices.py --check`.
