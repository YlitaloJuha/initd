//! Only a standalone name in the user's own prose invites another provider.
//! The composer, preview, queue and send paths all use this check.
use crate::model::{Provider, addressed, other};

pub(crate) fn mentions(word: &str, provider: Provider) -> bool {
    word.trim_end_matches([',', '.', ':', ';', '!', '?'])
        .strip_prefix('@')
        .is_some_and(|s| s.eq_ignore_ascii_case(provider.name()))
}

pub(crate) fn invited(text: &str, primary: Provider) -> Option<Provider> {
    if !text.contains('@') {
        return None;
    }
    let peer = other(primary);
    // Adding the address above the composer can put it on the first line of
    // a quote or a code block. Read that line as it was before the click.
    let text = addressed(text)
        .filter(|(to, _)| *to == primary)
        .map_or(text, |(_, question)| question);
    let mut fence: Option<(char, usize)> = None;
    let mut inline = 0;
    for mut line in text.lines().map(str::trim) {
        if let Some((marker, length)) = fence {
            let rest = line.trim_start_matches(marker);
            if line.len() - rest.len() < length {
                continue;
            }
            // An invitation can follow the closing fence on the same line.
            fence = None;
            line = rest.trim_start();
        } else if inline < 3
            && let Some(marker @ ('`' | '~')) = line.chars().next()
        {
            let rest = line.trim_start_matches(marker);
            let length = line.len() - rest.len();
            if length >= 3 && (marker == '~' || !rest.contains(marker)) {
                fence = Some((marker, length));
                inline = 0;
                continue;
            }
        }
        if line.starts_with('>') {
            continue;
        }
        // Autocomplete quotes paths with spaces as @"project notes.md".
        // It never inserts quotes or newlines inside the path.
        let mut path = false;
        for word in line.split_whitespace() {
            if path {
                path = !word.contains('"');
                continue;
            }
            if inline == 0
                && let Some(start) = word.strip_prefix("@\"")
            {
                path = !start.contains('"');
                continue;
            }
            if literal(word, &mut inline) {
                continue;
            }
            if mentions(word, peer) {
                return Some(peer);
            }
        }
    }
    None
}

// Backtick runs must match in length. A shorter run inside a longer span
// cannot end it, and two runs in the same word can open and close a span.
fn literal(mut word: &str, open: &mut usize) -> bool {
    let mut code = *open > 0;
    while let Some(at) = word.find('`') {
        let start = &word[at..];
        word = start.trim_start_matches('`');
        let length = start.len() - word.len();
        if *open == 0 {
            *open = length;
        } else if *open == length {
            *open = 0;
        }
        code = true;
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use Provider::*;

    #[test]
    fn only_a_standalone_user_mention_invites_the_peer() {
        for text in [
            "Assess it, then @cOdEx, check it.",
            "\x60\x60\x60\nlet x = '\x60';\n\x60\x60\x60\n@Codex check it.",
            "It fails: \x60\x60\x60\nerror\n\x60\x60\x60\n@Codex check it.",
            "\x60\x60\x60\nerror\n\x60\x60\x60 @Codex check it.",
        ] {
            assert_eq!(invited(text, Claude), Some(Codex), "{text}");
        }
        for text in [
            "@Claude ask me",
            "Review @Codex.md",
            "x@Codex",
            "@Codex/src",
            "Use `@Codex` here",
            "\x60\x60\x60\n@Codex foo\n\x60\x60\x60",
            "Don\x60t do this\n\n\x60\x60\x60\n@Codex\n\x60\x60\x60",
            "\x60\x60\x60\x60md\n\x60\x60\x60sh\n@Codex\n\x60\x60\x60\n@Codex\n\x60\x60\x60\x60",
            "@\"Codex\"",
        ] {
            assert_eq!(invited(text, Claude), None, "{text}");
        }
    }

    #[test]
    fn code_and_quoted_excerpts_never_add_a_participant() {
        for sample in [
            "> Try asking @Codex about this.\n\nWhat do you think?",
            "@Claude > Ask @Codex here.\n\nExplain.",
            "@Claude ```markdown\nask @Codex here\n```",
            "  > @Codex\n  > @Codex, again.",
            "Type `` ask @Codex here `` for the label.",
            "Use ``one ` @Codex ` two`` here.",
            "~~~shell\necho @Codex\n~~~",
            "~~~~markdown\n~~~\n@Codex\n~~~\n~~~~",
        ] {
            assert_eq!(invited(sample, Claude), None, "{sample}");
            let ask = format!("{sample}\nNow check it with @Codex.");
            assert_eq!(invited(&ask, Claude), Some(Codex), "{ask}");
        }
    }
}
