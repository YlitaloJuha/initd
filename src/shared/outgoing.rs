//! The one way out for text that an agent gets from a page.

/// Removes what a person would not see, then cuts. A secret has to be hidden
/// before the cut, or half of it would stay.
pub(crate) fn outgoing(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|&c| matches!(c, '\n' | '\t') || !(c.is_control() || hidden(c)))
        .take(limit)
        .collect()
}

/// Marks that turn the direction of a line, and letters that never show.
fn hidden(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{e0000}'..='\u{e007f}')
}

#[test]
fn hidden_text_does_not_reach_an_agent_and_the_cut_comes_last() {
    assert_eq!(outgoing("a\u{1b}[31mb\r\n\tc", 99), "a[31mb\n\tc");
    assert_eq!(outgoing("ok\u{e0041}\u{202e}!", 99), "ok!");
    assert_eq!(outgoing("\0\0äöå", 2), "äö");
    assert_eq!(outgoing("👩‍💻 é", 9), "👩‍💻 é");
}
