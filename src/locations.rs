//! One language-independent convention for links in replies and tool output.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

// Quoted paths and Markdown targets can contain spaces. Parse the same
// suffix in each case and leave workspace membership to the file opener.
fn words(mut line: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        line = line.trim_start();
        if line.is_empty() {
            return None;
        }
        let start = line.trim_start_matches(['(', '[']);
        let quoted = match start.as_bytes().first() {
            Some(b'"' | b'\'' | 96) => Some((&start[1..], start.as_bytes()[0] as char)),
            Some(b'<') => Some((&start[1..], '>')),
            _ => None,
        };
        if let Some((body, end)) = quoted
            && let Some((path, tail)) = body.split_once(end)
        {
            line = tail;
            return Some(path);
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        line = rest;
        if let Some((_, target)) = word.rsplit_once("](") {
            return Some(target);
        }
        Some(word)
    })
}

pub fn find(text: &str, cwd: Option<&Path>) -> Vec<Location> {
    let mut hits = vec![];
    for token in text.lines().flat_map(words).take(12_000) {
        let word = token
            .trim_start_matches(['(', '[', '"', '\'', '\x60'])
            .trim_end_matches([')', ']', '"', '\'', '\x60', ',', ';', '.', ':']);
        let (file, line, column) = if let Some((file, anchor)) = word.rsplit_once("#L")
            && let Ok(line) = anchor.parse::<usize>()
        {
            (file, line, 1)
        } else {
            let Some((head, last)) = word.rsplit_once(':') else {
                continue;
            };
            let Ok(value) = last.parse::<usize>() else {
                continue;
            };
            if let Some((name, n)) = head.rsplit_once(':')
                && let Ok(n) = n.parse::<usize>()
            {
                (name, n, value)
            } else {
                (head, value, 1)
            }
        };
        if file.len() > 1024
            || file.contains("://")
            || file.starts_with("//")
            || file.starts_with(r"\\")
            || Path::new(file).extension().is_none()
            || line == 0
            || column == 0
        {
            continue;
        }
        let mut path = PathBuf::from(file);
        if path.is_relative()
            && let Some(base) = cwd
        {
            path = base.join(path);
        }
        let loc = Location { path, line, column };
        if !hits.contains(&loc) {
            hits.push(loc);
        }
        if hits.len() >= 20 {
            break;
        }
    }
    hits
}
impl Location {
    pub fn offset(&self, text: &str) -> usize {
        let mut offset = 0;
        for (i, line) in text.split_inclusive('\n').enumerate() {
            if i + 1 == self.line {
                return offset
                    + self
                        .column
                        .saturating_sub(1)
                        .min(line.trim_end_matches(['\r', '\n']).chars().count());
            }
            offset += line.chars().count();
        }
        offset
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoted_windows_paths_relative_files_and_markdown_links() {
        let hits = find(
            r#""C:\My Repo\src\app.ts:6:5" · [source](src/main.rs#L20) (./a.py:12:8) [remote](https://example.com/file.rs#L1)"#,
            None,
        );
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].path, Path::new(r"C:\My Repo\src\app.ts"));
        assert_eq!((hits[0].line, hits[0].column), (6, 5));
        assert_eq!(hits[1].path, Path::new("src/main.rs"));
        assert_eq!(hits[1].line, 20);
        assert_eq!(hits[2].path, Path::new("./a.py"));
        assert_eq!(hits[2].line, 12);
        let hits = find("See `src/with space.rs:98` here.", Some(Path::new("root")));
        assert_eq!(hits[0].path, Path::new("root/src/with space.rs"));
    }
    #[test]
    fn file_and_line_in_any_language() {
        let hits = find(
            "error (lib/a.rs:2:3) lib/a.rs:2:3 x.py:42: https://example.com:12 09:00",
            None,
        );
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].offset("á\nA文b"), 4);
        assert_eq!(hits[1].line, 42);
        assert_eq!(find(r"C:\src\app.ts:6:5", None)[0].column, 5);
    }
}
