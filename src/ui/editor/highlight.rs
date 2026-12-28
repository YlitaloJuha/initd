//! Language recognition and source highlighting shared with chat snippets.
use super::*;

pub(in crate::ui) fn kind(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
    {
        "rs" => "Rust",
        "ts" | "tsx" => "TypeScript",
        "js" | "jsx" | "mjs" => "JavaScript",
        "swift" => "Swift",
        "go" => "Go",
        "py" => "Python",
        "java" => "Java",
        "c" | "h" => "C",
        "cpp" | "hpp" | "cc" => "C++",
        "cs" => "C#",
        ext if ext.eq_ignore_ascii_case("htm") || ext.eq_ignore_ascii_case("html") => "HTML",
        "css" | "scss" => "CSS",
        ext if ["md", "mdx", "markdown"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e)) =>
        {
            "Markdown"
        }
        "toml" => "TOML",
        "json" => "JSON",
        "yml" | "yaml" => "YAML",
        "sh" | "zsh" => "Shell",
        "sql" => "SQL",
        ext => language_tile(ext).map_or("Plain text", |(_, _, name)| name),
    }
}

// Lightweight lexical colours. This never runs project tools or a compiler.
const KEYWORD: Color32 = Color32::from_rgb(0xcf, 0x8e, 0x6d);
const NUMBER: Color32 = Color32::from_rgb(0x2a, 0xac, 0xb8);
const STRING: Color32 = Color32::from_rgb(0x6a, 0xab, 0x73);
const COMMENT: Color32 = Color32::from_rgb(0x7a, 0x7e, 0x85);
const FUNCTION: Color32 = Color32::from_rgb(0x56, 0xa8, 0xf5);
const TYPE: Color32 = Color32::from_rgb(0x16, 0xba, 0xac);

fn token(input: &str, lang: &str) -> (usize, Color32) {
    let c = input.chars().next().unwrap();
    let hash = matches!(lang, "Python" | "TOML" | "Shell" | "YAML");
    if input.starts_with(if hash { "#" } else { "//" })
        || (lang == "SQL" && input.starts_with("--"))
    {
        return (input.find('\n').unwrap_or(input.len()), COMMENT);
    }
    if !hash && let Some(body) = input.strip_prefix("/*") {
        return (body.find("*/").map_or(input.len(), |i| i + 4), COMMENT);
    }
    // In Rust a quote starts a lifetime unless it closes after one character.
    if c == '\''
        && lang == "Rust"
        && !input.starts_with(r"'\")
        && input.chars().nth(2) != Some('\'')
    {
        return (1, colors().fg);
    }
    if matches!(c, '"' | '\'' | '\x60') {
        let mut escape = false;
        for (i, ch) in input.char_indices().skip(1) {
            if ch == '\n' {
                break;
            }
            if !escape && ch == c {
                return (i + 1, STRING);
            }
            escape = !escape && ch == '\\';
        }
        return (1, colors().fg);
    }
    if c.is_ascii_digit() {
        return (
            input
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
                .count(),
            NUMBER,
        );
    }
    if c.is_alphabetic() || c == '_' {
        let n = input
            .find(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
            .unwrap_or(input.len());
        let word = &input[..n];
        let color = match word {
            "use" | "impl" | "pub" | "fn" | "const" | "let" | "var" | "mut" | "if" | "else"
            | "as" | "return" | "true" | "false" | "static" | "class" | "struct" | "enum"
            | "switch" | "case" | "type" | "function" | "func" | "def" | "export" | "import"
            | "while" | "loop" | "for" | "in" | "from" | "match" | "async" | "await"
            | "package" | "public" | "private" | "mod" | "trait" | "self" | "super" | "break"
            | "continue" | "null" | "nil" | "new" | "try" | "catch" | "throws" | "throw"
            | "yield" | "interface" | "where" | "ref" | "move" => KEYWORD,
            "bool" | "number" | "string" | "boolean" | "int" | "void" | "float" | "double"
            | "str" | "char" | "usize" | "i32" | "f32" | "f64" | "u8" | "u32" | "u64" | "i64" => {
                TYPE
            }
            _ if input[n..].starts_with(['(', '!']) => FUNCTION,
            _ if c.is_uppercase() && word.chars().any(|c| c.is_lowercase()) => TYPE,
            _ => colors().fg,
        };
        return (n, color);
    }
    (c.len_utf8(), colors().fg)
}

#[derive(Default)]
struct Syntax;

/// Share the editor's token colours and frame cache with fenced chat snippets.
pub(in crate::ui) fn syntax(ui: &Ui, text: &str, lang: &str, size: u8) -> LayoutJob {
    ui.memory_mut(|m| {
        m.caches
            .cache::<egui::cache::FrameCache<LayoutJob, Syntax>>()
            .get((text, lang, size, colors().light))
    })
}

impl egui::cache::ComputerMut<(&str, &str, u8, bool), LayoutJob> for Syntax {
    fn compute(&mut self, (text, lang, size, light): (&str, &str, u8, bool)) -> LayoutJob {
        let mut job = LayoutJob::default();
        let fmt = |color| TextFormat {
            font_id: FontId::monospace(size as f32),
            line_height: Some((size as f32 * 1.5).round()),
            color: if light && color != colors().fg {
                mix(color, Color32::BLACK, 0.38)
            } else {
                color
            },
            ..Default::default()
        };
        if text.is_empty() || text.len() > 256 * 1024 || lang == "Plain text" {
            job.append(text, 0., fmt(colors().fg));
            return job;
        }
        if lang == "Markdown" {
            // Keep the source byte-for-byte, including heading markers. The
            // parser distinguishes actual headings from fenced examples.
            let mut start = 0;
            for (event, range) in pulldown_cmark::Parser::new(text).into_offset_iter() {
                if matches!(
                    event,
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. })
                ) {
                    if start < range.start {
                        job.append(&text[start..range.start], 0., fmt(colors().fg));
                    }
                    job.append(&text[range.clone()], 0., fmt(FUNCTION));
                    start = range.end;
                }
            }
            if start < text.len() {
                job.append(&text[start..], 0., fmt(colors().fg));
            }
            return job;
        }
        let mut start = 0;
        let mut i = 0;
        let mut last = colors().fg;
        while i < text.len() {
            let (n, ink) = token(&text[i..], lang);
            if ink != last {
                if start < i {
                    job.append(&text[start..i], 0., fmt(last));
                }
                last = ink;
                start = i;
            }
            i += n;
        }
        job.append(&text[start..], 0., fmt(last));
        job
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::cache::ComputerMut;
    #[test]
    fn markdown_source_distinguishes_headings_without_changing_offsets() {
        let text = "# Résumé 🌲\n\n```\n# example\n```\n\n## Next\nbody";
        for light in [false, true] {
            let job = Syntax.compute((text, "Markdown", 13, light));
            assert_eq!(job.text, text);
            let ink = |word| {
                let byte = text.find(word).unwrap();
                job.sections
                    .iter()
                    .find(|s| s.byte_range.contains(&byte))
                    .unwrap()
                    .format
                    .color
            };
            assert_eq!(ink("# Résumé"), ink("## Next"));
            assert_ne!(ink("## Next"), ink("body"));
            assert_eq!(ink("# example"), ink("body"));
        }
    }

    #[test]
    fn globs_urls_and_floor_division_are_not_comments() {
        let comments = |text: &str, lang| {
            let job = Syntax.compute((text, lang, 13, false));
            job.sections
                .iter()
                .filter(|s| s.format.color == COMMENT)
                .map(|s| text[s.byte_range.clone()].to_owned())
                .collect::<String>()
        };
        for (lang, text) in [
            ("YAML", "paths:\n  - src/**\nbranches: [main]"),
            ("YAML", "url: https://example.com\nname: site"),
            ("Shell", "rm -rf build/*\necho done"),
            ("Python", "half = size // 2\nprint(half)"),
        ] {
            assert_eq!(comments(text, lang), "", "{lang}");
        }
        assert_eq!(comments("a # b\nc", "YAML"), "# b");
        assert_eq!(comments("a /* b\n*/ c // d", "Go"), "/* b\n*/// d");
    }

    #[test]
    fn rust_lifetimes_do_not_open_a_string() {
        let text = "fn first<'a>(s: &'a str, q: &'static [char; 2]) { ['x', '\\''] }";
        let job = Syntax.compute((text, "Rust", 13, false));
        let strings = job
            .sections
            .iter()
            .filter(|s| s.format.color == STRING)
            .map(|s| &text[s.byte_range.clone()])
            .collect::<Vec<_>>();
        assert_eq!(strings, ["'x'", r"'\''"]);
    }

    #[test]
    fn lexical_colours_preserve_all_offsets() {
        for text in [
            "",
            "fn foo(b: bool) { /*…*/ println!(\"hello \\\\\"world\"); }\n",
            "export const 法 = '🌘';\n// 2.4\n\t",
            "/* unterminated",
            "let x: &'a str",
        ] {
            let job = Syntax.compute((text, "Rust", 12, false));
            assert_eq!(job.text, text);
            assert_eq!(
                job.sections
                    .iter()
                    .map(|s| &text[s.byte_range.clone()])
                    .collect::<String>(),
                text
            );
        }
    }
}
