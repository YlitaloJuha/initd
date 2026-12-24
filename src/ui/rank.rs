//! One order for everything that searches files: the closest name first, then the shortest path.
use super::*;
use std::borrow::Cow;

/// The last tier in which a word of the name itself starts with the query.
pub(super) const WORD: u8 = 2;

/// A path as people see and type it, with the same separator on every system.
pub(super) fn shown(path: &Path) -> Cow<'_, str> {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/").into()
    } else {
        text
    }
}

/// The path of a file from the session folder that holds it, with the name of that folder.
pub(super) fn listed<'a>(roots: &[PathBuf], path: &'a Path) -> &'a Path {
    let mut roots = roots.iter().filter(|r| path.starts_with(r));
    let name = roots.find_map(|r| path.strip_prefix(r.parent()?).ok());
    name.unwrap_or(path)
}

/// What someone typed, in the form `rank` compares with.
pub(super) fn query(text: &str) -> String {
    shown(Path::new(text.trim())).to_lowercase()
}

/// How closely a path matches and how long it is, or `None` if it does not. Lower is better.
pub(super) fn rank(path: &str, query: &str) -> Option<(u8, usize)> {
    if query.is_empty() {
        return Some((0, 0));
    }
    let lower = path.to_lowercase();
    if !lower.contains(query) {
        return None;
    }
    let tier = if query.contains('/') {
        tier(path, &lower, query)
    } else {
        // The name comes last, so its folders only count when it does not match.
        let parts = path.rsplit('/').zip(lower.rsplit('/'));
        let mut tiers = parts.map(|(part, lower)| tier(part, lower, query));
        let name = tiers.next().flatten();
        name.or_else(|| Some(tiers.flatten().min()? + 4))
    };
    Some((tier?, path.chars().count()))
}

/// The tier of an action or a session. A slash in it does not end a folder.
pub(super) fn title(text: &str, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let text = shown(Path::new(text));
    tier(&text, &text.to_lowercase(), query)
}

fn tier(name: &str, lower: &str, query: &str) -> Option<u8> {
    let stem = lower.rsplit_once('.').map(|(stem, _)| stem);
    if lower == query || stem == Some(query) {
        return Some(0);
    } else if lower.starts_with(query) {
        return Some(1);
    } else if !lower.contains(query) {
        return None;
    }
    // Capitals start words too, as U and C do in UICart. They are gone from the lower case,
    // where letters can also be longer or shorter than in the name.
    let mut last = ' ';
    let word = name.char_indices().any(|(i, c)| {
        let apart = last.is_whitespace() || last.is_ascii_punctuation();
        let next = name[i..].chars().nth(1);
        let capital =
            c.is_uppercase() && (!last.is_uppercase() || next.is_some_and(char::is_lowercase));
        last = c;
        let mut rest = name[i..].chars().flat_map(char::to_lowercase);
        (apart || capital) && query.chars().all(|c| rest.next() == Some(c))
    });
    Some(if word { WORD } else { 3 })
}

/// The best `limit` items. Every one is compared before the list is cut.
pub(super) fn best<R: Ord, T>(items: impl Iterator<Item = (R, T)>, limit: usize) -> Vec<(R, T)> {
    let mut items: Vec<_> = items.collect();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    items.truncate(limit);
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    // The matches for a query, best first. The paths are given in the order of a folder walk.
    fn order<'a>(text: &str, paths: &[&'a str]) -> Vec<&'a str> {
        let query = query(text);
        let found = paths.iter().filter_map(|p| Some((rank(p, &query)?, *p)));
        best(found, 50).into_iter().map(|(_, path)| path).collect()
    }

    #[test]
    fn the_closest_name_leads_and_folders_come_last() {
        let best_first = [
            "app/cart",
            "app/Cart.tsx",
            "a/very/deep/folder/cart.ts",
            "cartography.md",
            "app/cart_view.rs",
            "add-cart.ts",
            "src/UICart.ts",
            "src/AddCart.ts",
            "src/old_cart.ts",
            "descartes.txt",
            "src/cart/a.rs",
            "src/cart/b.rs",
            "src/cart.old/index.ts",
            "carton/list.rs",
            "my cart/totals/sum.rs",
            "go-karts/descarted/x.rs",
        ];
        let mut walk = best_first;
        walk.reverse();
        // Files that match equally well stay in the order they were found.
        walk.swap(4, 5);
        assert_eq!(order(" CART ", &walk), best_first);
        assert_eq!(order("cart.ts", &walk)[0], "a/very/deep/folder/cart.ts");
        assert!(order("crt", &walk).is_empty());
        assert_eq!(order("", &walk), walk);
    }

    #[test]
    fn a_slash_searches_the_whole_path() {
        let walk = [
            "docs/ui/chat.md.txt",
            "gui/chat.rs",
            "src/ui/chat/queue.rs",
            "src/ui/chat.rs",
            "ui/chat.rs",
        ];
        let found = [walk[4], walk[3], walk[0], walk[2], walk[1]];
        assert_eq!(order("ui/chat", &walk), found);
        assert_eq!(order("src/ui/chat.rs", &walk), [walk[3]]);
    }

    #[test]
    fn letters_that_grow_or_shrink_in_lower_case_still_match() {
        // İ takes one more byte in lower case and the Kelvin sign two fewer.
        for name in ["İİİ-Şube.md", "KKK-Şube.md", "İiiŞube.md"] {
            assert_eq!(
                rank(name, &query("şube")),
                Some((WORD, name.chars().count()))
            );
            assert_eq!(order(name, &["other.md", name]), [name]);
        }
    }
}
