use super::*;

struct Prefix {
    // All lengths are source bytes. Quoted lists indent inside the quote.
    quote: usize,
    indent: usize,
    marker: usize,
    content: usize,
    next: String,
}

fn prefix(line: &str) -> Option<Prefix> {
    let mut rest = line.trim_start_matches([' ', '\t']);
    let mut quote = 0;
    while let Some(tail) = rest.strip_prefix('>') {
        rest = tail.strip_prefix(' ').unwrap_or(tail);
        quote = line.len() - rest.len();
        rest = rest.trim_start_matches([' ', '\t']);
    }
    let indent = line.len() - rest.len();
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let mut next = line[..indent].to_owned();
    let marker = if ["- ", "* ", "+ "].iter().any(|m| rest.starts_with(m)) {
        next.push_str(&rest[..2]);
        2
    } else if (1..=9).contains(&digits)
        && (rest[digits..].starts_with(". ") || rest[digits..].starts_with(") "))
    {
        let n = rest[..digits].parse::<u64>().ok()?;
        next.push_str(&format!("{:0digits$}{}", n + 1, &rest[digits..digits + 2]));
        digits + 2
    } else if quote > 0 {
        0
    } else {
        return None;
    };
    let mut content = indent + marker;
    if marker != 0
        && ["[ ]", "[x]", "[X]"].iter().any(|tag| {
            line[content..]
                .strip_prefix(tag)
                .is_some_and(|tail| tail.is_empty() || tail.starts_with(' '))
        })
    {
        content += 3;
        content += usize::from(line[content..].starts_with(' '));
        next.push_str("[ ] ");
    }
    Some(Prefix {
        quote,
        indent,
        marker,
        content,
        next,
    })
}

fn edit(text: &str, cursor: CCursorRange, key: Key, shift: bool) -> Option<(String, CCursorRange)> {
    let r = cursor.as_sorted_char_range();
    let r = byte(text, r.start)..byte(text, r.end);
    let block = lines(text, r.clone());
    let first = text[block.clone()].split('\n').next()?;
    let p = prefix(first)?;
    // A literal list example inside a code block must stay literal.
    for (event, span) in Parser::new_ext(text, options()).into_offset_iter() {
        if matches!(
            event,
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) | Event::Rule
        ) && span.start <= block.end
            && span.end > block.start + p.indent
        {
            return None;
        }
    }
    let mut out = text.to_owned();
    if key == Key::Enter {
        if shift || !cursor.is_empty() || r.start < block.start + p.content {
            return None;
        }
        let at = if first[p.content..].trim().is_empty() {
            let keep = if p.marker > 0 {
                p.quote
            } else {
                first[..p.quote].rfind('>')?
            };
            out.replace_range(block.start + keep..block.end, "");
            block.start + keep
        } else {
            out.insert_str(r.start, &format!("\n{}", p.next));
            r.start + 1 + p.next.len()
        };
        let cursor = selection(&out, at..at);
        return Some((out, cursor));
    }

    // Items can be separated by blank lines. Other text after one ends the list.
    let mut gap = false;
    let parent = text[..block.start]
        .lines()
        .rev()
        .take_while(|line| {
            let blank = line.trim().is_empty();
            let end = gap && !blank && !line.starts_with([' ', '\t']) && prefix(line).is_none();
            gap = blank;
            !end
        })
        .filter_map(prefix)
        .find(|other| {
            other.marker > 0
                && other.quote == p.quote
                && (other.indent < p.indent || (!shift && other.indent == p.indent))
        });
    // Use the parent's marker width: a child of "10. " needs four spaces. Any
    // deeper, or without a parent, an item turns into code or plain text.
    let step = match parent {
        Some(parent) if shift => p.indent - parent.indent,
        Some(parent) => (parent.indent + parent.marker).saturating_sub(p.indent),
        None if shift => p.marker.max(2),
        None => 0,
    };
    let mut replacement = String::new();
    let mut caret = r.start;
    for (i, line) in text[block.clone()].split('\n').enumerate() {
        if i != 0 {
            replacement.push('\n');
        }
        let Some(item) = prefix(line) else {
            replacement.push_str(line);
            continue;
        };
        let (start, remove, insert) = if item.marker == 0 {
            if shift {
                let last = line[..item.quote].rfind('>')?;
                (last, item.quote - last, String::new())
            } else {
                (item.quote, 0, "> ".to_owned())
            }
        } else if shift {
            let whitespace = &line[item.quote..item.indent];
            let n = if whitespace.ends_with('\t') {
                1
            } else {
                step.min(whitespace.len() - whitespace.trim_end_matches(' ').len())
            };
            (item.indent - n, n, String::new())
        } else {
            // Spaces before a tab would disappear into its width.
            (item.indent, 0, " ".repeat(step))
        };
        replacement.push_str(&line[..start]);
        replacement.push_str(&insert);
        replacement.push_str(&line[start + remove..]);
        if cursor.is_empty() && caret >= block.start + start {
            caret = caret - remove.min(caret - block.start - start) + insert.len();
        }
    }
    let end = block.start + replacement.len();
    out.replace_range(block.clone(), &replacement);
    let cursor = selection(
        &out,
        if cursor.is_empty() {
            caret..caret
        } else {
            block.start..end
        },
    );
    Some((out, cursor))
}

pub(super) fn keyboard(
    ui: &Ui,
    text: &str,
    cursor: CCursorRange,
) -> Option<(String, CCursorRange)> {
    // A final typed character and Enter can arrive in the same frame.
    // Keep their order, and leave cursor movement, IME and clipboard events
    // to TextEdit if they precede the key.
    let (index, key, shift, typed) = ui.input(|input| {
        let mut typed = String::new();
        for (i, event) in input.events.iter().enumerate() {
            match event {
                egui::Event::Key {
                    key: key @ (Key::Tab | Key::Enter),
                    modifiers,
                    pressed: true,
                    ..
                } if modifiers.is_none() || modifiers.matches_exact(egui::Modifiers::SHIFT) => {
                    return Some((i, *key, modifiers.shift, typed));
                }
                egui::Event::Text(s) if s != "\n" && s != "\r" => typed.push_str(s),
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.command
                    || matches!(
                        key,
                        Key::Backspace
                            | Key::Delete
                            | Key::Home
                            | Key::End
                            | Key::ArrowUp
                            | Key::ArrowDown
                            | Key::ArrowLeft
                            | Key::ArrowRight
                    ) =>
                {
                    return None;
                }
                egui::Event::Cut | egui::Event::Paste(_) | egui::Event::Ime(_) => return None,
                _ => {}
            }
        }
        None
    })?;
    let change = if typed.is_empty() {
        edit(text, cursor, key, shift)?
    } else {
        let mut staged = text.to_owned();
        let range = cursor.as_sorted_char_range();
        let start = byte(text, range.start);
        staged.replace_range(start..byte(text, range.end), &typed);
        let at = start + typed.len();
        edit(&staged, selection(&staged, at..at), key, shift)?
    };
    ui.input_mut(|input| {
        let mut i = 0;
        input.events.retain(|event| {
            let consumed = i == index || (i < index && matches!(event, egui::Event::Text(_)));
            i += 1;
            !consumed
        });
    });
    if key == Key::Tab {
        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    Some(change)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn end(text: &str) -> CCursorRange {
        CCursorRange::one(CCursor::new(text.chars().count()))
    }
    #[test]
    fn continues_and_exits_lists_tasks_and_quotes() {
        for (start, next) in [
            ("- 🌲", "- "),
            ("+ hi", "+ "),
            ("09. hi", "10. "),
            ("4) task", "5) "),
            ("* [x] done", "* [ ] "),
            ("- [ ] work", "- [ ] "),
            ("> note", "> "),
            ("> - [X] note", "> - [ ] "),
            ("- a\n  - sub", "  - "),
        ] {
            let (out, cursor) = edit(start, end(start), Key::Enter, false).unwrap();
            assert_eq!(out, format!("{start}\n{next}"));
            assert_eq!(cursor, end(&out));
            let (out, _) = edit(&out, cursor, Key::Enter, false).unwrap();
            let outer = if next.starts_with("> -") { "> " } else { "" };
            assert_eq!(out, format!("{start}\n{outer}"));
        }
        let text = "- héllo";
        let (out, _) = edit(text, CCursorRange::one(CCursor::new(4)), Key::Enter, false).unwrap();
        assert_eq!(out, "- hé\n- llo");
        for text in [
            "plain",
            "- - -",
            "```md\n- example",
            "    - code",
            "~~~\n> example",
        ] {
            assert!(edit(text, end(text), Key::Enter, false).is_none());
        }
        assert!(edit(text, end(text), Key::Enter, true).is_none());
    }
    #[test]
    fn tabs_preserve_selection_and_parent_width() {
        let start = "10. parent\n- 子\n- two\nend";
        let range = selection(start, start.find('-').unwrap()..start.find("end").unwrap());
        let (nested, cursor) = edit(start, range, Key::Tab, false).unwrap();
        assert_eq!(nested, "10. parent\n    - 子\n    - two\nend");
        assert_eq!(cursor.slice_str(&nested), "    - 子\n    - two");
        let (out, _) = edit(&nested, cursor, Key::Tab, true).unwrap();
        assert_eq!(out, start);
        let (nested, cursor) = edit("> note", end("> note"), Key::Tab, false).unwrap();
        assert_eq!(nested, "> > note");
        assert_eq!(edit(&nested, cursor, Key::Tab, true).unwrap().0, "> note");
    }
    #[test]
    fn repeated_tabs_stop_one_level_below_the_item_above() {
        // Deeper indentation turns an item into code or into its parent's text.
        for (text, nested) in [
            ("- only", "- only"),
            ("10. only", "10. only"),
            ("- a\n- b", "- a\n  - b"),
            ("Intro\n\n1. a\n\n- b", "Intro\n\n1. a\n\n   - b"),
            ("- a\n\nIntro\n\n- b", "- a\n\nIntro\n\n- b"),
            ("- a\n\t- b\n\t- c", "- a\n\t- b\n\t  - c"),
        ] {
            let (mut out, mut cursor) = (text.to_owned(), end(text));
            for _ in 0..3 {
                if let Some(next) = edit(&out, cursor, Key::Tab, false) {
                    (out, cursor) = next;
                }
            }
            assert_eq!(out, nested);
            assert_eq!(cursor, end(&out));
            assert_eq!(edit(&out, cursor, Key::Tab, true).unwrap().0, text);
        }
    }
    #[test]
    fn a_tab_moves_an_item_one_level_whatever_the_items_above_it() {
        for (text, shift, moved) in [
            ("- a\n  - b\n- c", false, "- a\n  - b\n  - c"),
            ("- a\n  - b\n  - c", true, "- a\n  - b\n- c"),
            ("- a\n  - b\n    - c", true, "- a\n  - b\n  - c"),
            ("> - a\n- b", false, "> - a\n- b"),
        ] {
            let (out, cursor) = edit(text, end(text), Key::Tab, shift).unwrap();
            assert_eq!(out, moved);
            assert_eq!(cursor, end(&out));
        }
    }
}
