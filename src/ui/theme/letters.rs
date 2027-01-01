//! Fonts of the system for letters that the others lack, as in Chinese or Arabic.
//! They are opened once such a letter shows, so that nobody else pays for them.
use super::*;
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use egui::{FontData, FontFamily, LayerId, Shape};
use std::sync::{Arc, OnceLock};

/// A language, a font file and the face in it, the families it is for, and by how many
/// ems it goes down to stand on the same line as Latin letters.
type Row = (&'static str, &'static str, u32, Vec<FontFamily>, f32);

/// The first font that has a letter draws it. Chinese, Japanese and Korean write many
/// of the same characters in ways of their own, so the reader's language comes first.
fn rows(language: &str) -> Vec<Row> {
    let text = || vec![FontFamily::Proportional, FontFamily::Monospace];
    let strong = || vec![bold()];
    // Hebrew and Arabic letters are as wide as the others here.
    let code = || vec![FontFamily::Monospace];
    let mut rows = if cfg!(windows) {
        vec![
            ("zh", "msyh.ttc", 0, text(), 0.),
            ("zh", "msyhbd.ttc", 0, strong(), 0.),
            ("zh-Hant", "msjh.ttc", 0, text(), 0.),
            ("zh-Hant", "msjhbd.ttc", 0, strong(), 0.),
            ("ja", "YuGothM.ttc", 1, text(), 0.),
            ("ja", "YuGothB.ttc", 1, strong(), 0.),
            ("ko", "malgun.ttf", 0, text(), 0.),
            ("ko", "malgunbd.ttf", 0, strong(), 0.),
            ("", "cour.ttf", 0, code(), 0.09),
            ("", "tahoma.ttf", 0, text(), 0.),
            ("", "tahomabd.ttf", 0, strong(), 0.),
            ("", "Nirmala.ttf", 0, text(), 0.),
            ("", "NirmalaB.ttf", 0, strong(), 0.),
            // What Windows 11 has instead since 2024, with the bold face second.
            ("", "Nirmala.ttc", 0, text(), 0.),
            ("", "Nirmala.ttc", 1, strong(), 0.),
        ]
    } else {
        vec![
            ("zh", "STHeiti Light.ttc", 1, text(), 0.),
            ("zh", "STHeiti Medium.ttc", 1, strong(), 0.),
            ("zh-Hant", "STHeiti Light.ttc", 0, text(), 0.),
            ("zh-Hant", "STHeiti Medium.ttc", 0, strong(), 0.),
            ("ja", "ヒラギノ角ゴシック W3.ttc", 0, text(), 0.23),
            ("ja", "ヒラギノ角ゴシック W6.ttc", 0, strong(), 0.23),
            ("ko", "AppleSDGothicNeo.ttc", 0, text(), 0.06),
            ("ko", "AppleSDGothicNeo.ttc", 6, strong(), 0.06),
            ("", "Supplemental/Courier New.ttf", 0, code(), 0.09),
            ("", "Supplemental/Tahoma.ttf", 0, text(), 0.),
            ("", "Supplemental/Tahoma Bold.ttf", 0, strong(), 0.),
            ("", "Supplemental/Arial Unicode.ttf", 0, text(), 0.),
            ("", "Supplemental/Arial Unicode.ttf", 0, strong(), 0.),
        ]
    };
    rows.sort_by_key(|row| row.0 != language);
    rows
}

/// Which of these languages the system prefers, or else simplified Chinese.
fn language(preferred: &[String]) -> &'static str {
    let own = |tag: &String| {
        let mut parts = tag.split('-');
        match parts.next()? {
            "ja" => Some("ja"),
            "ko" => Some("ko"),
            "zh" | "yue" if tag.contains("Hans") => Some("zh"),
            "zh" | "yue" if parts.any(|p| matches!(p, "Hant" | "TW" | "HK" | "MO")) => {
                Some("zh-Hant")
            }
            "zh" => Some("zh"),
            _ => None,
        }
    };
    preferred.iter().find_map(own).unwrap_or("zh")
}

#[cfg(target_os = "macos")]
fn preferred() -> Vec<String> {
    use objc2_foundation::{NSUserDefaults, ns_string};
    NSUserDefaults::standardUserDefaults()
        .stringArrayForKey(ns_string!("AppleLanguages"))
        .map_or_else(Vec::new, |all| all.iter().map(|s| s.to_string()).collect())
}
#[cfg(windows)]
fn preferred() -> Vec<String> {
    use windows_sys::Win32::Globalization::{
        GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME,
    };
    let mut shown = [0; 512];
    let (mut count, mut size) = (0, shown.len() as u32);
    // SAFETY: the system writes no more than this size, and it is that of the list.
    let done = unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, shown.as_mut_ptr(), &mut size)
    };
    let shown = if done == 0 { &[] } else { &shown[..] };
    let mut region = [0; 85];
    // SAFETY: the same with a name, which has at most 85 characters.
    unsafe { GetUserDefaultLocaleName(region.as_mut_ptr(), 85) };
    names(&[shown, &region].concat())
}
/// Names that each end with a zero.
#[cfg(any(windows, test))]
fn names(list: &[u16]) -> Vec<String> {
    let names = list.split(|c| *c == 0).filter(|name| !name.is_empty());
    names.map(String::from_utf16_lossy).collect()
}
#[cfg(not(any(target_os = "macos", windows)))]
fn preferred() -> Vec<String> {
    vec![]
}

fn fonts(language: &str) -> Vec<FontInsert> {
    let rows = rows(language).into_iter();
    rows.filter_map(|(_, name, index, families, down)| {
        let mut font = FontData::from_static(open(&folder().join(name), index)?);
        font.index = index;
        font.tweak.y_offset_factor = down;
        let last = |family| InsertFontFamily {
            family,
            priority: FontPriority::Lowest,
        };
        let families = families.into_iter().map(last).collect();
        Some(FontInsert::new(&format!("{name} {index}"), font, families))
    })
    .collect()
}

pub(super) fn folder() -> PathBuf {
    if cfg!(windows) {
        let system = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
        PathBuf::from(system).join("Fonts")
    } else {
        "/System/Library/Fonts".into()
    }
}

/// A font of the system, until initd closes. Only the parts that are used take memory,
/// and the system can take that back. Nothing may shorten the file meanwhile: macOS has
/// it on a sealed volume, and Windows allows that for no file that is open like this.
pub(super) fn open(path: &Path, index: u32) -> Option<&'static [u8]> {
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len() as usize;
    let start = map(&file, len)?;
    // The map is as long as the file, never changes and is never closed.
    let bytes = unsafe { std::slice::from_raw_parts(start, len) };
    // egui ends the program if a file does not have the face.
    let faces = match bytes.strip_prefix(b"ttcf") {
        Some(head) => u32::from_be_bytes(head.get(4..8)?.try_into().ok()?),
        None => 1,
    };
    (index < faces).then_some(bytes)
}

#[cfg(unix)]
fn map(file: &std::fs::File, len: usize) -> Option<*const u8> {
    use libc::{MAP_FAILED, MAP_PRIVATE, PROT_READ, mmap};
    let file = std::os::fd::AsRawFd::as_raw_fd(file);
    let start = unsafe { mmap(std::ptr::null_mut(), len, PROT_READ, MAP_PRIVATE, file, 0) };
    (start != MAP_FAILED).then_some(start.cast())
}
#[cfg(windows)]
fn map(file: &std::fs::File, _len: usize) -> Option<*const u8> {
    use std::{os::windows::io::AsRawHandle, ptr::null};
    use windows_sys::Win32::{Foundation::CloseHandle, System::Memory::*};
    unsafe {
        let whole = CreateFileMappingW(file.as_raw_handle(), null(), PAGE_READONLY, 0, 0, null());
        if whole.is_null() {
            return None;
        }
        let view = MapViewOfFile(whole, FILE_MAP_READ, 0, 0, 0).Value;
        // The view keeps what it needs open.
        CloseHandle(whole);
        (!view.is_null()).then_some(view.cast_const().cast())
    }
}

fn id() -> egui::Id {
    egui::Id::new("more letters")
}

/// Looks through everything that this pass has drawn, before any of it is seen.
pub(super) fn watch(ctx: &Context) {
    ctx.on_end_pass(
        "more letters",
        Arc::new(|ctx| {
            if added(ctx) {
                return;
            }
            let mut layers: Vec<_> = ctx.memory(|m| m.layer_ids().collect());
            layers.push(LayerId::background());
            let found = ctx.graphics(|g| {
                let mut lists = layers.iter().filter_map(|layer| g.get(*layer));
                lists.any(|list| list.all_entries().any(|s| shows(&s.shape)))
            });
            if found {
                add(ctx);
            }
        }),
    );
}

/// The same for a text that is drawn after that. Whether this pass is drawn again.
pub(in crate::ui) fn check(ctx: &Context, text: &str) -> bool {
    let found = missing(text) && !added(ctx);
    if found {
        add(ctx);
    }
    found
}

/// Whether the fonts are there. A text laid out before that points to letters that are no
/// longer in the same place, so an older picture cannot be painted again.
pub(in crate::ui) fn added(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<()>(id()).is_some())
}

fn add(ctx: &Context) {
    static FONTS: OnceLock<Vec<FontInsert>> = OnceLock::new();
    ctx.data_mut(|d| d.insert_temp(id(), ()));
    for font in FONTS.get_or_init(|| fonts(language(&preferred()))) {
        ctx.add_font(font.clone());
    }
    // Draw it again with them, so that nobody sees an empty box. If this pass was the
    // second one already, the next frame has the letters.
    ctx.request_discard("Letters of another script");
    ctx.request_repaint();
}

fn shows(shape: &Shape) -> bool {
    match shape {
        Shape::Text(text) => missing(text.galley.text()),
        Shape::Vec(shapes) => shapes.iter().any(shows),
        _ => false,
    }
}

/// Whether a text has letters beyond Latin, Greek and Cyrillic. Punctuation, signs, emoji
/// and the private characters of terminal prompts do not count.
fn missing(text: &str) -> bool {
    let missing = |c| {
        matches!(c, '\u{530}'..='\u{1cff}' | '\u{2e80}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}'
            | '\u{fb1d}'..='\u{fdff}' | '\u{fe30}'..='\u{fefc}' | '\u{ff00}'..='\u{ffef}'
            | '\u{20000}'..='\u{3ffff}')
    };
    !text.is_ascii() && text.chars().any(missing)
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use egui::FontId;

    const LANGUAGES: [&str; 4] = ["zh", "zh-Hant", "ja", "ko"];

    fn with(language: Option<&str>) -> Context {
        let ctx = Context::default();
        configure(&ctx);
        for font in language.map(fonts).unwrap_or_default() {
            ctx.add_font(font);
        }
        let _ = ctx.run(Default::default(), |_| {});
        ctx
    }

    fn lacking(ctx: &Context, family: FontFamily, text: impl Iterator<Item = char>) -> String {
        let font = FontId::new(14., family);
        ctx.fonts_mut(|f| text.filter(|c| !f.has_glyph(&font, *c)).collect())
    }

    #[test]
    fn every_script_has_its_letters_in_text_headings_and_code() {
        // Each of a short block, and some hundreds of a long one.
        let block = |from: u32, to: u32| {
            let step = (to - from) as usize / 200 + 1;
            (from..=to).step_by(step).filter_map(char::from_u32)
        };
        let scripts = [
            ("Greek", "άέήίόύώϊϋς", (0x3b1, 0x3c9)),
            ("Cyrillic", "ҐґЎўІі", (0x400, 0x45f)),
            ("Hebrew", "ְָּׁ", (0x5d0, 0x5ea)),
            ("Arabic", "پچژگکی،؛؟٠١٩", (0x641, 0x652)),
            ("Arabic", "", (0x621, 0x63a)),
            ("Thai", "฿", (0xe01, 0xe3a)),
            ("Devanagari", "।॥०९़ािीुूेैोौ्", (0x905, 0x939)),
            ("Hiragana", "ー々", (0x3041, 0x3094)),
            ("Katakana", "「」。、ｱﾊﾝ", (0x30a1, 0x30fa)),
            ("Hangul", "ㄱㅎㅏㅣ", (0xac00, 0xd7a3)),
            ("Han", "们説龍龙國国気氣", (0x4e00, 0x9fa5)),
            ("Full width", "，。：；！？（）￥", (0xff01, 0xff5e)),
        ];
        for language in LANGUAGES {
            let ctx = with(Some(language));
            for family in [FontFamily::Proportional, FontFamily::Monospace, bold()] {
                for (script, more, (from, to)) in scripts {
                    let all = block(from, to).chain(more.chars());
                    let missing = lacking(&ctx, family.clone(), all);
                    assert_eq!(missing, "", "{script} {family} {language}");
                }
            }
        }
    }

    #[test]
    fn full_width_signs_are_as_wide_as_the_letters_around_them() {
        for language in ["zh", "zh-Hant", "ja"] {
            let ctx = with(Some(language));
            for family in [FontFamily::Proportional, FontFamily::Monospace, bold()] {
                let font = FontId::new(100., family);
                let wide = |c| ctx.fonts_mut(|f| f.glyph_width(&font, c));
                for c in "（）！？，５Ａ".chars() {
                    assert!((wide(c) - wide('中')).abs() < 1., "{c} {font:?} {language}");
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn most_scripts_need_these_fonts() {
        let ctx = with(None);
        for family in [FontFamily::Proportional, FontFamily::Monospace, bold()] {
            let all = "Σσ Жж אב عر ไท हि かカ 한 中";
            assert_eq!(lacking(&ctx, family, all.chars()), "אבعرไทहिかカ한中");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn letters_stand_on_the_line_and_a_strong_one_differs() {
        for language in LANGUAGES {
            let ctx = with(Some(language));
            let drawn = |c: char, family| {
                let font = FontId::new(100., family);
                let line =
                    ctx.fonts_mut(|f| f.layout_no_wrap(format!("H{c}"), font, Color32::WHITE));
                let [latin, letter] = &line.rows[0].glyphs[..] else {
                    panic!("two letters");
                };
                let y = |g: &egui::epaint::text::Glyph| {
                    let top = g.pos.y + g.uv_rect.offset.y;
                    (top + g.uv_rect.size.y * 0.5, letter.advance_width)
                };
                (y(latin).0, y(letter))
            };
            // Each of these is about as high above the line as below its middle.
            for c in "中国語한".chars() {
                for family in [FontFamily::Proportional, FontFamily::Monospace, bold()] {
                    let (latin, (letter, _)) = drawn(c, family.clone());
                    let off = letter - latin;
                    assert!(off.abs() < 8., "{c} {family} {language} {off}");
                }
            }
            // Hebrew and Arabic keep the columns of code.
            let cell = ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(100.), 'x'));
            for c in "שםעש٣".chars() {
                let (_, (_, wide)) = drawn(c, FontFamily::Monospace);
                assert!((wide - cell).abs() < 0.1, "{c} {wide} {cell}");
            }
        }
        let ctx = with(Some("zh"));
        let by = |c, family| ctx.fonts_mut(|f| f.fonts.font(&family).characters()[&c][0].clone());
        for c in "中한ש".chars() {
            assert_ne!(by(c, FontFamily::Proportional), by(c, bold()), "{c}");
        }
    }

    #[test]
    fn letters_that_come_too_late_for_this_frame_are_in_the_next() {
        let ctx = with(None);
        let mut passes = 0;
        let mut show = |text: &str| {
            let out = ctx.run(Default::default(), |ctx| {
                passes += 1;
                egui::CentralPanel::default().show(ctx, |ui| {
                    // egui draws a frame twice at the most.
                    if !text.is_empty() && ctx.current_pass_index() == 0 {
                        ctx.request_discard("test");
                    } else {
                        ui.label(text);
                    }
                });
            });
            let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            (lacking(&ctx, bold(), text.chars()), delay)
        };
        for _ in 0..5 {
            show("");
        }
        assert_ne!(show("").1, Duration::ZERO);
        assert_eq!(show("中"), ("中".into(), Duration::ZERO));
        assert_eq!(show("中").0, "");
        assert_eq!(passes, 10);
    }

    #[test]
    fn the_shapes_of_the_readers_language_come_first() {
        for (preferred, own) in [
            (&["en-US", "fi-FI"][..], "zh"),
            (&[], "zh"),
            (&["en-US", "ja-JP", "zh-Hans-CN"], "ja"),
            (&["ko-KR"], "ko"),
            (&["zh-Hans-HK"], "zh"),
            (&["zh-CN"], "zh"),
            (&["zh-Hant-TW"], "zh-Hant"),
            (&["zh-TW"], "zh-Hant"),
            (&["yue-Hant-HK"], "zh-Hant"),
        ] {
            let preferred: Vec<_> = preferred.iter().map(|s| s.to_string()).collect();
            assert_eq!(language(&preferred), own, "{preferred:?}");
            assert_eq!(rows(own)[0].0, own);
        }
    }

    #[test]
    fn a_file_that_is_missing_or_has_no_such_face_is_left_out() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(open(&dir.path().join("none"), 0).is_none());
        // Each has a name of its own. Windows lets nobody write to a file that is open here.
        let file = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).map(|()| path)
        };
        assert!(open(&file("empty", b"")?, 0).is_none());
        let two = file("two", b"ttcf\0\x01\0\0\0\0\0\x02")?;
        assert!(open(&two, 1).is_some());
        assert!(open(&two, 2).is_none());
        assert!(open(&file("cut", b"ttcf\0")?, 0).is_none());
        let one = file("one", b"\0\x01\0\0 one face")?;
        assert_eq!(open(&one, 0), Some(&b"\0\x01\0\0 one face"[..]));
        assert!(open(&one, 1).is_none());
        Ok(())
    }

    #[test]
    fn the_language_of_windows_comes_before_its_region() {
        let list = "ja-JP\0en-US\0\0\0\0fi-FI\0\0".encode_utf16();
        let list = names(&list.collect::<Vec<_>>());
        assert_eq!(list, ["ja-JP", "en-US", "fi-FI"]);
        assert_eq!(language(&list), "ja");
    }

    #[test]
    fn only_letters_of_other_scripts_count() {
        for text in [
            "Plain text, naïve “quotes” – dashes… → ✓ ✗ ■│└ € № ½ ﬁ",
            "Σημαντικό Важно Tiếng Việt Ậ",
            "👍🏽 ⚠️ 1️⃣ 👩🏽‍💻 🇫🇮 🏴󠁧󠁢󠁥󠁮󠁧󠁿 ⏺ ❤️‍🔥",
            "\u{e0b0} \u{f09b} \u{feff}\u{fffd}",
        ] {
            assert!(!missing(text), "{text}");
        }
        for text in "中 か ア 한 א ع ไ ह ， ﾊ 𠮷 ა ա".split(' ') {
            assert!(missing(text), "{text}");
        }
    }
}
