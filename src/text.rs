//! Plain text search, ignoring case.
use std::ops::Range;

/// The form that is compared. Greek has another small letter for the end of a word.
pub fn lower(text: &str) -> String {
    text.to_lowercase().replace('ς', "σ")
}

/// Whether a text has a match, much faster than finding where. `query` is in the form of `lower`.
pub fn contains(text: &str, query: &str) -> bool {
    !query.is_empty() && lower(text).contains(query)
}

/// Every match as bytes in the text, ignoring case.
pub fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    matches_up_to(text, query, usize::MAX)
}

/// Project results only show one match per line. A generated line can have millions.
pub fn first(text: &str, query: &str) -> Option<Range<usize>> {
    matches_up_to(text, query, 1).pop()
}

fn matches_up_to(text: &str, query: &str, limit: usize) -> Vec<Range<usize>> {
    if query.is_empty() {
        return vec![];
    }
    let needle = lower(query);
    let mut lower = String::with_capacity(text.len());
    // Letters that take more or fewer bytes in lowercase, there and in the text.
    let mut uneven = vec![(0..0, 0..0)];
    for (i, c) in text.char_indices() {
        let start = lower.len();
        lower.extend(c.to_lowercase().map(|c| if c == 'ς' { 'σ' } else { c }));
        if lower.len() - start != c.len_utf8() {
            uneven.push((start..lower.len(), i..i + c.len_utf8()));
        }
    }
    let source = |at: usize| {
        let n = uneven.partition_point(|(low, _)| low.start <= at);
        let (low, letter) = &uneven[n - 1];
        if at < low.end {
            letter.clone()
        } else {
            let at = at - low.end + letter.end;
            at..at + 1
        }
    };
    let mut hits: Vec<_> = lower
        .match_indices(&needle)
        .take(limit)
        .map(|(i, _)| source(i).start..source(i + needle.len() - 1).end)
        .collect();
    // Two matches can share a letter that becomes several in lowercase.
    hits.dedup_by(|next, last| next.start < last.end);
    hits
}

/// A match with the text around it on one line, from a word at most `lead` letters before it, and
/// where the match is in that line.
pub fn around(text: &str, hit: Range<usize>, lead: usize) -> (String, Range<usize>) {
    fn add(line: &mut String, text: &str) {
        for c in text.chars().filter(|c| *c != '\u{feff}') {
            if !c.is_whitespace() && !c.is_control() {
                line.push(c);
            } else if !line.ends_with(' ') && !line.is_empty() {
                line.push(' ');
            }
        }
    }
    let mut before = text[..hit.start].char_indices().rev();
    let mut from = before.nth(lead).map_or(0, |(i, c)| i + c.len_utf8());
    if from > 0
        && let Some((cut, _)) = text[from..hit.start].split_once(char::is_whitespace)
    {
        from += cut.len();
    }
    let after = text[hit.end..].char_indices().nth(200);
    let to = after.map_or(text.len(), |(i, _)| hit.end + i);
    let mut line = String::new();
    if !text[..from].trim().is_empty() {
        line.push('…');
    }
    add(&mut line, text[from..hit.start].trim_start());
    let start = line.len();
    add(&mut line, &text[hit.clone()]);
    let end = line.len();
    add(&mut line, text[hit.end..to].trim_end());
    if !text[to..].trim().is_empty() {
        line.push('…');
    }
    (line, start..end)
}

/// Characters that do not show, or that change how the text around them looks.
pub fn hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e0fff}')
        || c.is_control() && c != '\t'
}

/// A name from outside on one line, without hidden characters and at most `limit` long.
pub fn tidy(name: &str, limit: usize) -> String {
    let spaced = name.chars().map(|c| match c {
        '\n' | '\r' | '\u{2028}' | '\u{2029}' => ' ',
        c => c,
    });
    // Far more than ever shows, and a name can be megabytes long.
    let shown: String = spaced.filter(|c| !hidden(*c)).take(limit * 4).collect();
    let words = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::model::short(&words, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_cover_whole_letters_and_never_overlap() {
        assert_eq!(matches("İİİ ẞi", "I"), [0..2, 2..4, 4..6, 10..11]);
        assert_eq!(matches("İİİ İİ", "\u{307}i"), [0..4, 7..11]);
        for query in ["ΟΔΟΣ", "οδος", "οδοσ"] {
            assert_eq!(matches("ΟΔΟΣ, οδός, οδος, ΟΔΟΣΗΜΑ", query).len(), 3);
            for text in ["ΟΔΟΣ", "οδος", "ΟΔΟΣΗΜΑ"] {
                assert!(contains(text, &lower(query)), "{query} in {text}");
            }
        }
    }
    #[test]
    fn a_name_from_outside_stays_on_one_line_and_shows_what_it_is() {
        let name = "docs\u{202e}gnp.exe\r\n\tnext\u{200b} \u{1b}[31mred";
        assert_eq!(tidy(name, 80), "docsgnp.exe next [31mred");
        assert_eq!(tidy(&"ä".repeat(9_000), 12).chars().count(), 12);
        assert_eq!(tidy("\u{202e}\n", 12), "");
    }
    #[test]
    fn a_long_text_is_cut_around_the_match_and_stays_on_one_line() {
        let shown = |text: &str, query: &str| {
            let (line, hit) = around(text, matches(text, query)[0].clone(), 12);
            (line[hit].to_owned(), line)
        };
        let (hit, line) = shown("\u{feff}\t\tlet total = 0;\r\n", "TOTAL");
        assert_eq!((hit.as_str(), line.as_str()), ("total", "let total = 0;"));
        let text = format!(
            "{}\n\nThe\u{1b}[1m İzmir\nparcel{}",
            "ä".repeat(900),
            "ö".repeat(900)
        );
        let (hit, line) = shown(&text, "parcel");
        assert_eq!(hit, "parcel");
        assert!(
            line.starts_with("…İzmir parcelö") && line.ends_with("ö…"),
            "{line}"
        );
        assert!(line.chars().count() < 230);
    }
}
