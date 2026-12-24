//! Live Markdown layout. TextEdit always owns the original Markdown, including
//! newlines, escapes, link destinations and syntax we don't render specially.
mod lists;
use super::*;
use egui::text::{CCursor, CCursorRange};
use std::ops::Range;

pub(super) fn byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(i, _)| i)
}

fn lines(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = if text[range.clone()].ends_with('\n') {
        range.end - 1
    } else {
        range.end
            + text[range.end..]
                .find('\n')
                .unwrap_or(text.len() - range.end)
    };
    start..end
}

pub(in crate::ui::editor) fn layout(
    ui: &Ui,
    text: &str,
    active: Option<CCursorRange>,
) -> LayoutJob {
    let reveal = active.map(|cursor| {
        let r = cursor.as_sorted_char_range();
        let r = lines(text, byte(text, r.start)..byte(text, r.end));
        (r.start, r.end)
    });
    ui.memory_mut(|m| {
        m.caches
            .cache::<egui::cache::FrameCache<LayoutJob, Live>>()
            .get((text, reveal, colors().light))
    })
}

#[derive(Default)]
struct Live;

type LayoutKey<'a> = (&'a str, Option<(usize, usize)>, bool);

impl egui::cache::ComputerMut<LayoutKey<'_>, LayoutJob> for Live {
    fn compute(&mut self, (text, reveal, _): LayoutKey<'_>) -> LayoutJob {
        let mut job = LayoutJob::default();
        let mut style = Style::default();
        let mut linked = false;
        let mut code = false;
        let mut pos = 0;
        // Only fold delimiters identified by the parser. Keep one zero-width
        // glyph per hidden character so selection, IME and undo use source
        // offsets, even for multibyte text. Never put these in the buffer.
        let mut emit = |end: usize, fmt: TextFormat, marker: bool| {
            if end <= pos {
                return;
            }
            let part = &text[pos..end];
            let visible = reveal.is_some_and(|(a, b)| pos <= b && end > a);
            if marker && !visible && !part.contains('\n') {
                job.append(&"\u{2060}".repeat(part.chars().count()), 0., fmt);
            } else {
                job.append(part, 0., fmt);
            }
            pos = end;
        };
        for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
            let raw = &text[range.clone()];
            let start = range.start;
            let end = range.end;
            let format = style.format(code, linked, false);
            let marker = TextFormat {
                color: colors().faint,
                underline: Stroke::NONE,
                strikethrough: Stroke::NONE,
                ..format.clone()
            };
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    emit(start, format, false);
                    style.heading = level as usize;
                    let prefix = raw.len() - raw.trim_start_matches('#').len();
                    if prefix > 0 {
                        let space = usize::from(raw[prefix..].starts_with(' '));
                        emit(start + prefix + space, marker, true);
                    }
                }
                Event::End(TagEnd::Heading(_)) => {
                    emit(end, format, false);
                    style.heading = 0;
                }
                Event::Start(Tag::BlockQuote(_)) => style.quote += 1,
                Event::End(TagEnd::BlockQuote(_)) => style.quote -= 1,
                Event::Start(Tag::CodeBlock(_)) => {
                    emit(start, format, false);
                    code = true;
                }
                Event::End(TagEnd::CodeBlock) => {
                    emit(end, format, false);
                    code = false;
                }
                Event::Start(Tag::Strong | Tag::Emphasis | Tag::Strikethrough) => {
                    emit(start, format, false);
                    let width = match event {
                        Event::Start(Tag::Strong) => {
                            style.strong += 1;
                            2
                        }
                        Event::Start(Tag::Emphasis) => {
                            style.italic += 1;
                            1
                        }
                        _ => {
                            style.strike += 1;
                            if raw.starts_with("~~") { 2 } else { 1 }
                        }
                    };
                    emit(start + width, marker, true);
                }
                Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => {
                    emit(end, marker, true);
                    match event {
                        Event::End(TagEnd::Strong) => style.strong -= 1,
                        Event::End(TagEnd::Emphasis) => style.italic -= 1,
                        _ => style.strike -= 1,
                    }
                }
                Event::Start(Tag::Link { .. }) => {
                    emit(start, format, false);
                    linked = true;
                    if raw.starts_with('[') {
                        emit(start + 1, marker, true);
                    }
                }
                Event::End(TagEnd::Link) => {
                    emit(end, marker, raw.starts_with('['));
                    linked = false;
                }
                Event::Code(_) => {
                    let ticks = raw.len() - raw.trim_start_matches('`').len();
                    emit(start, format, false);
                    emit(start + ticks, marker.clone(), true);
                    emit(end - ticks, style.format(true, linked, false), false);
                    emit(end, marker, true);
                }
                Event::Text(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::TaskListMarker(_) => {
                    emit(start, marker, false);
                    emit(end, format, false);
                }
                _ => {}
            }
        }
        let base = style.format(false, false, false);
        emit(text.len(), base.clone(), false);
        if text.is_empty() {
            job.append("", 0., base);
        }
        job
    }
}

#[derive(Clone, Copy)]
enum Action {
    Inline(&'static str, &'static str),
    Prefix(&'static str),
    Link,
}

const BOLD: Action = Action::Inline("**", "bold");
const ITALIC: Action = Action::Inline("*", "italic");

fn selection(text: &str, range: Range<usize>) -> CCursorRange {
    let a = text[..range.start].chars().count();
    let b = a + text[range].chars().count();
    CCursorRange::two(CCursor::new(a), CCursor::new(b))
}

fn prefix_lines(text: &mut String, r: Range<usize>, prefix: &str) -> CCursorRange {
    let block = lines(text, r.clone());
    let original = &text[block.clone()];
    // The marker this button replaces, and whether it is the button's own.
    let marker = |rest: &str| -> Option<(bool, usize)> {
        if prefix == "> " {
            // An empty line in a quote often has no space after its marker.
            let body = rest.strip_prefix('>')?;
            return Some((true, 1 + usize::from(body.starts_with(' '))));
        }
        if prefix.starts_with('#') {
            let hashes = rest.len() - rest.trim_start_matches('#').len();
            let heading = (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ');
            return heading.then(|| (rest.starts_with(prefix), hashes + 1));
        }
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (kind, len) = if rest.starts_with(['-', '*', '+']) && rest[1..].starts_with(' ') {
            let mut boxes = ["[ ] ", "[x] ", "[X] "].iter();
            if boxes.any(|b| rest[2..].starts_with(b)) {
                ("- [ ] ", 6)
            } else {
                ("- ", 2)
            }
        } else if (1..=9).contains(&digits)
            && (rest[digits..].starts_with(". ") || rest[digits..].starts_with(") "))
        {
            ("1. ", digits + 2)
        } else {
            return None;
        };
        Some((kind == prefix, len))
    };
    let own = |rest: &str| marker(rest).is_some_and(|(own, _)| own);
    // Blank lines separate items and paragraphs. Only a quote runs through them.
    let blank = |line: &str| line.trim().is_empty();
    let skip = !original.split('\n').all(blank);
    let remove = skip
        && original
            .split('\n')
            .filter(|line| !blank(line))
            .all(|line| own(line.trim_start_matches([' ', '\t'])));
    let mut replacement = String::new();
    let mut caret = r.start;
    let mut number = 0;
    for (i, line) in original.split('\n').enumerate() {
        if i > 0 {
            replacement.push('\n');
        }
        if skip && blank(line) && (remove || prefix != "> ") {
            replacement.push_str(line);
            continue;
        }
        number += 1;
        let rest = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - rest.len();
        replacement.push_str(&line[..indent]);
        if !remove && prefix == "- [ ] " && own(rest) {
            // Leave task state intact in a mixed selection.
            replacement.push_str(rest);
            continue;
        }
        let old = marker(rest).map_or(0, |(_, len)| len);
        if !remove {
            if prefix == "1. " {
                replacement.push_str(&format!("{number}. "));
            } else {
                replacement.push_str(prefix);
            }
        }
        if r.is_empty() {
            caret = block.start
                + replacement.len()
                + (r.start - block.start).saturating_sub(indent + old);
        }
        replacement.push_str(&rest[old..]);
    }
    let end = block.start + replacement.len();
    text.replace_range(block.clone(), &replacement);
    selection(
        text,
        if r.is_empty() {
            caret..caret
        } else {
            block.start..end
        },
    )
}

// A selection can include both delimiters or just the formatted text.
// Check the parsed span so two unrelated runs never lose their outer marks.
fn unmark(text: &str, range: &Range<usize>, mark: &str) -> Option<(Range<usize>, usize)> {
    for (event, span) in Parser::new_ext(text, options()).into_offset_iter() {
        if span.start > range.start || span.end < range.end {
            continue;
        }
        let raw = &text[span.clone()];
        // In ***text*** the italic markers surround the strong markers.
        if matches!(event, Event::Start(Tag::Emphasis))
            && raw.starts_with("***")
            && raw.ends_with("***")
        {
            if mark == "*" && *range == (span.start + 3..span.end - 3) {
                return Some((range.start - 1..range.end + 1, 1));
            }
            if mark == "**" && *range == (span.start + 2..span.end - 2) {
                return Some((span, 2));
            }
        }
        let width = match (event, mark) {
            (Event::Start(Tag::Strong), "**") => 2,
            (Event::Start(Tag::Emphasis), "*") => 1,
            (Event::Start(Tag::Strikethrough), "~~") => {
                if raw.starts_with("~~") {
                    2
                } else {
                    1
                }
            }
            (Event::Code(_), "`") => {
                let ticks = raw.len() - raw.trim_start_matches('`').len();
                let body = &raw[ticks..raw.len() - ticks];
                let padded = body.starts_with(' ') && body.ends_with(' ');
                ticks + usize::from(padded && !body.trim().is_empty())
            }
            _ => continue,
        };
        if *range == span || *range == (span.start + width..span.end - width) {
            return Some((span, width));
        }
    }
    None
}

fn apply(text: &mut String, cursor: CCursorRange, action: Action) -> CCursorRange {
    let r = cursor.as_sorted_char_range();
    let mut r = byte(text, r.start)..byte(text, r.end);
    if let Action::Prefix(prefix) = action {
        return prefix_lines(text, r, prefix);
    }

    let selected = &text[r.clone()];
    if !selected.trim().is_empty() {
        r.start += selected.len() - selected.trim_start().len();
        r.end -= selected.len() - selected.trim_end().len();
    }
    let selected = &text[r.clone()];
    let (replacement, inner) = match action {
        Action::Inline(mark, placeholder) => {
            if let Some((span, width)) = unmark(text, &r, mark) {
                let body = &text[span.start + width..span.end - width];
                r = span;
                (body.to_owned(), 0..body.len())
            } else {
                let body = if selected.is_empty() {
                    placeholder
                } else {
                    selected
                };
                let (delimiter, pad) = if mark == "`" {
                    let longest = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                    let edge = body.starts_with('`') || body.ends_with('`');
                    ("`".repeat(longest + 1), if edge { " " } else { "" })
                } else {
                    (mark.to_owned(), "")
                };
                let n = delimiter.len() + pad.len();
                (
                    format!("{delimiter}{pad}{body}{pad}{delimiter}"),
                    n..n + body.len(),
                )
            }
        }
        Action::Link => {
            let label = if selected.is_empty() {
                "link"
            } else {
                selected
            };
            let start = label.len() + 3;
            (format!("[{label}](https://)"), start..start + 8)
        }
        Action::Prefix(_) => unreachable!(),
    };
    text.replace_range(r.clone(), &replacement);
    selection(text, r.start + inner.start..r.start + inner.end)
}

pub(in crate::ui::editor) fn toolbar(
    ui: &mut Ui,
    id: egui::Id,
    body: &mut Cow<'_, str>,
    keys: bool,
    open_table: &mut Option<Result<Table>>,
) -> (Option<CCursorRange>, bool) {
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let cursor = state.cursor.char_range();
    let focused = ui.memory(|m| m.has_focus(id));
    let mut action = None;
    if focused && keys {
        for (key, command) in [(Key::B, BOLD), (Key::I, ITALIC)] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                action = Some(command);
            }
        }
    }
    Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            let compact = ui.available_width() < 445.;
            ui.spacing_mut().button_padding = vec2(5., 2.);
            ui.spacing_mut().item_spacing = vec2(3., 2.);
            ui.horizontal_wrapped(|ui| {
                let mut button = |ui: &mut Ui, label: RichText, hint: &str, command| {
                    let response = ui.add(Button::new(label.size(13.)).min_size(vec2(24., 24.)));
                    art::field_name(&response, hint);
                    if response.on_hover_text(hint).clicked() {
                        action = Some(command);
                    }
                };
                button(
                    ui,
                    RichText::new("B").family(bold()),
                    &format!("Bold · {}", shortcut("B")),
                    BOLD,
                );
                button(
                    ui,
                    RichText::new("I").italics(),
                    &format!("Italic · {}", shortcut("I")),
                    ITALIC,
                );
                button(
                    ui,
                    RichText::new("S").strikethrough(),
                    "Strikethrough",
                    Action::Inline("~~", "text"),
                );
                button(
                    ui,
                    RichText::new("<>").monospace(),
                    "Inline code",
                    Action::Inline("`", "code"),
                );
                button(ui, RichText::new("Link"), "Insert link", Action::Link);
                if ui
                    .button("Table")
                    .on_hover_text(
                        "Edit the table at the cursor or insert a new table below this line",
                    )
                    .clicked()
                {
                    let caret = cursor.map_or(body.len(), |r| byte(body, r.primary.index));
                    *open_table = Some(Table::at(body, caret));
                }
                if compact {
                    ui.end_row();
                } else {
                    ui.separator();
                }
                for (name, hint, prefix) in [
                    ("H1", "Heading 1", "# "),
                    ("H2", "Heading 2", "## "),
                    ("H3", "Heading 3", "### "),
                    ("• List", "Bullet list", "- "),
                    ("1. List", "Numbered list", "1. "),
                    ("Tasks", "Task list", "- [ ] "),
                    ("Quote", "Block quote", "> "),
                ] {
                    button(ui, RichText::new(name), hint, Action::Prefix(prefix));
                }
            });
        });
    ui.separator();
    let before = cursor.unwrap_or_else(|| CCursorRange::one(CCursor::new(body.chars().count())));
    let change = if focused && keys && action.is_none() {
        lists::keyboard(ui, body, before)
    } else {
        None
    };
    if action.is_some() || change.is_some() {
        let mut undo = state.undoer();
        undo.add_undo(&(before, body.to_string()));
        let after = if let Some(command) = action {
            apply(body.to_mut(), before, command)
        } else {
            let (text, after) = change.unwrap();
            *body = Cow::Owned(text);
            after
        };
        undo.add_undo(&(after, body.to_string()));
        state.set_undoer(undo);
        state.cursor.set_char_range(Some(after));
        state.store(ui.ctx(), id);
        (Some(after), true)
    } else {
        (cursor.filter(|_| focused), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::cache::ComputerMut;

    #[test]
    fn layout_keeps_source_character_offsets_and_reveals_active_line() {
        let first = "# Hélène 🌲\n";
        let second = "**bold** and *italic* [link](https://例.test) ~~old~~ `code`";
        let source = format!("{first}{second}\n\n```\n**literal**\n```");
        let job = Live.compute((&source, Some((0, first.len() - 1)), false));
        assert_eq!(job.text.chars().count(), source.chars().count());
        assert_eq!(
            job.text.replace('\u{2060}', ""),
            format!("{first}bold and italic link old code\n\n```\n**literal**\n```")
        );
        let style = |target: &str| {
            &job.sections
                .iter()
                .find(|s| &job.text[s.byte_range.clone()] == target)
                .unwrap()
                .format
        };
        assert_eq!(style("Hélène 🌲").font_id.size, 26.);
        assert_eq!(style("bold").font_id.family, bold());
        assert!(style("italic").italics);
        assert!(style("link").underline.width > 0.);
        assert!(style("old").strikethrough.width > 0.);
        assert_eq!(style("code").font_id, FontId::monospace(13.));
        let job = Live.compute((&source, Some((first.len(), source.len())), false));
        assert!(job.text.contains(second));
        assert!(!job.text.contains('#'));
    }

    #[test]
    fn tasks_keep_indents_and_completed_items_in_a_mixed_selection() {
        let mut text = "- Tea\n  Milk 🌱\n- [x] Coffee".to_owned();
        let cursor = selection(&text, 0..text.len());
        let action = Action::Prefix("- [ ] ");
        let cursor = apply(&mut text, cursor, action);
        assert_eq!(text, "- [ ] Tea\n  - [ ] Milk 🌱\n- [x] Coffee");
        apply(&mut text, cursor, action);
        assert_eq!(text, "Tea\n  Milk 🌱\nCoffee");
    }

    #[test]
    fn block_actions_skip_blank_lines_and_never_double_a_marker() {
        for (before, prefix, after) in [
            ("- Tea\n\n- Milk", "- ", "Tea\n\nMilk"),
            ("- Tea\nMilk", "- ", "- Tea\n- Milk"),
            ("Tea\n\nMilk", "1. ", "1. Tea\n\n2. Milk"),
            ("1. Tea\nMilk", "1. ", "1. Tea\n2. Milk"),
            ("# Tea\n\nMilk", "# ", "# Tea\n\n# Milk"),
            ("> Tea\nMilk", "> ", "> Tea\n> Milk"),
            ("Tea\n\nMilk", "> ", "> Tea\n> \n> Milk"),
            ("> Tea\n>\n> Milk", "> ", "Tea\n\nMilk"),
        ] {
            let mut text = before.to_owned();
            let cursor = selection(&text, 0..text.len());
            apply(&mut text, cursor, Action::Prefix(prefix));
            assert_eq!(text, after, "{prefix:?} on {before:?}");
        }
    }

    #[test]
    fn list_buttons_convert_any_list_marker_instead_of_nesting_it() {
        for (before, prefix, after) in [
            ("* Tea\n+ Milk", "- ", "Tea\nMilk"),
            ("1) Tea\n2) Milk", "1. ", "Tea\nMilk"),
            ("- Tea\n- Milk", "1. ", "1. Tea\n2. Milk"),
            ("1. Tea\n2. Milk", "- ", "- Tea\n- Milk"),
            ("* Tea\n* [x] Milk", "- [ ] ", "- [ ] Tea\n* [x] Milk"),
            ("- [ ] Tea\n- [x] Milk", "- ", "- Tea\n- Milk"),
        ] {
            let mut text = before.to_owned();
            let cursor = selection(&text, 0..text.len());
            apply(&mut text, cursor, Action::Prefix(prefix));
            assert_eq!(text, after, "{prefix:?} on {before:?}");
        }
    }

    #[test]
    fn inline_actions_keep_selection_across_unicode_and_nested_marks() {
        let mut text = String::from("a 🌲語 z");
        let cursor = selection(&text, 2..text.len() - 2);
        let cursor = apply(&mut text, cursor, BOLD);
        assert_eq!(text, "a **🌲語** z");
        let cursor = apply(&mut text, cursor, ITALIC);
        assert_eq!(text, "a ***🌲語*** z");
        let cursor = apply(&mut text, cursor, ITALIC);
        let cursor = apply(&mut text, cursor, BOLD);
        assert_eq!(text, "a 🌲語 z");
        let cursor = apply(&mut text, cursor, Action::Link);
        assert_eq!(text, "a [🌲語](https://) z");
        assert_eq!(cursor.slice_str(&text), "https://");
    }

    #[test]
    fn inline_actions_respect_existing_markdown() {
        let mut text = "__été__".to_owned();
        let cursor = selection(&text, 2..text.len() - 2);
        apply(&mut text, cursor, BOLD);
        assert_eq!(text, "été");
        let mut text = "*note*".to_owned();
        let cursor = selection(&text, 0..text.len());
        let cursor = apply(&mut text, cursor, BOLD);
        assert_eq!(text, "***note***");
        apply(&mut text, cursor, BOLD);
        assert_eq!(text, "*note*");
        let text = "**one** and **two**";
        assert!(unmark(text, &(0..text.len()), "**").is_none());
        let mut text = "a`b".to_owned();
        let cursor = selection(&text, 0..text.len());
        let code = Action::Inline("`", "code");
        let cursor = apply(&mut text, cursor, code);
        assert_eq!(text, "``a`b``");
        apply(&mut text, cursor, code);
        assert_eq!(text, "a`b");
        // Without the spaces the inner backtick joins the closing delimiter.
        let mut text = "run `cargo test`".to_owned();
        let cursor = selection(&text, 0..text.len());
        let cursor = apply(&mut text, cursor, code);
        assert_eq!(text, "`` run `cargo test` ``");
        apply(&mut text, cursor, code);
        assert_eq!(text, "run `cargo test`");
    }

    #[test]
    fn block_actions_preserve_indentation_and_exclude_next_line() {
        let mut text = "  hi\n  🌲\nuntouched".to_owned();
        let cursor = selection(&text, 0..text.find("untouched").unwrap());
        let cursor = apply(&mut text, cursor, Action::Prefix("- "));
        assert_eq!(text, "  - hi\n  - 🌲\nuntouched");
        let cursor = apply(&mut text, cursor, Action::Prefix("- "));
        assert_eq!(text, "  hi\n  🌲\nuntouched");
        let cursor = apply(&mut text, cursor, Action::Prefix("1. "));
        assert_eq!(text, "  1. hi\n  2. 🌲\nuntouched");
        let cursor = apply(&mut text, cursor, Action::Prefix("1. "));
        let cursor = apply(&mut text, cursor, Action::Prefix("# "));
        apply(&mut text, cursor, Action::Prefix("## "));
        assert_eq!(text, "  ## hi\n  ## 🌲\nuntouched");
        let mut empty = String::new();
        let cursor = apply(&mut empty, CCursorRange::default(), Action::Prefix("> "));
        assert_eq!(cursor.single().unwrap().index, 2);
    }
}
