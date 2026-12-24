//! Plain text search, ignoring case.
use std::ops::Range;

/// Every match as bytes in the text, ignoring case.
pub fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return vec![];
    }
    let needle: String = query.chars().flat_map(char::to_lowercase).collect();
    let mut lower = String::with_capacity(text.len());
    // Letters that take more or fewer bytes in lowercase, there and in the text.
    let mut uneven = vec![(0..0, 0..0)];
    for (i, c) in text.char_indices() {
        let start = lower.len();
        lower.extend(c.to_lowercase());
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
        .map(|(i, _)| source(i).start..source(i + needle.len() - 1).end)
        .collect();
    // Two matches can share a letter that becomes several in lowercase.
    hits.dedup_by(|next, last| next.start < last.end);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_cover_whole_letters_and_never_overlap() {
        assert_eq!(matches("İİİ ẞi", "I"), [0..2, 2..4, 4..6, 10..11]);
        assert_eq!(matches("İİİ İİ", "\u{307}i"), [0..4, 7..11]);
    }
}
