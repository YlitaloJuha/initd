//! Where the name of a site begins. Under some endings, such as `co.uk` and
//! `github.io`, every name has another owner. The public suffix list knows them.
use std::sync::LazyLock;

static RULES: LazyLock<Vec<&str>> = LazyLock::new(|| {
    include_str!("../../assets/site-endings/public-suffix-list.txt")
        .lines()
        .filter(|line| !line.starts_with("//"))
        .collect()
});

fn listed(rule: &str) -> bool {
    RULES.binary_search(&rule).is_ok()
}

/// A single owner below an ending such as `*.ck`.
fn exempt(name: &str) -> bool {
    listed(&format!("!{name}"))
}

/// Whether the list has this name as an ending. A single part always is one,
/// but the list here leaves those out.
pub(super) fn is_ending(name: &str) -> bool {
    let above = name.split_once('.').map_or("", |(_, above)| above);
    !exempt(name) && (listed(name) || listed(&format!("*.{above}")))
}

/// The ending and one part before it. A name that is an ending stands for itself.
pub(super) fn site(name: &str) -> &str {
    let (mut site, mut rest) = (name, name);
    while !is_ending(rest) {
        site = rest;
        if exempt(rest) {
            break;
        }
        match rest.split_once('.') {
            Some((_, above)) if above.contains('.') => rest = above,
            _ => break,
        }
    }
    site
}

#[test]
fn the_list_can_be_searched() {
    assert!(RULES.len() > 5_000 && RULES.is_sorted());
    assert!(RULES.iter().all(|rule| rule.is_ascii() && !rule.is_empty()));
}
