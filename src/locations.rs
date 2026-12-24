//! One language-independent convention for links in replies and tool output.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

// Recognize the same names with and without a line suffix, while keeping
// arbitrary words followed by a number (e.g. "step:42") out of file links.
// Only files have a line anchor, so justfile#L3 needs no known name.
pub(crate) fn known_extensionless_name(name: &str) -> bool {
    matches!(
        name,
        "Dockerfile" | "Makefile" | "LICENSE" | "README" | ".gitignore" | ".env"
    )
}

// Quoted paths and Markdown targets can contain spaces. Parse the same
// suffix in each case and leave workspace membership to the file opener.
fn words(mut line: &str) -> impl Iterator<Item = (&str, bool)> {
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
            return Some((path, false));
        }
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        line = rest;
        if let Some((_, target)) = word.rsplit_once("](") {
            return Some((target, true));
        }
        Some((word, false))
    })
}

// A dotted token and a number also occur in development server addresses
// and version strings. Explicit paths (./example.com, src/v1.2) stay files.
pub(crate) fn address_or_version(file: &str) -> bool {
    let first = file.split(['/', '\\']).next().unwrap_or_default();
    if first.eq_ignore_ascii_case("localhost") {
        return true;
    }
    // .env.local and .env.example are files.
    if first.starts_with('.') {
        return false;
    }
    let Some((_, suffix)) = first.rsplit_once('.') else {
        return false;
    };
    let numeric = first.strip_prefix(['v', 'V']).unwrap_or(first);
    numeric
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
        || matches!(
            suffix.to_ascii_lowercase().as_str(),
            "com"
                | "org"
                | "net"
                | "dev"
                | "io"
                | "app"
                | "ai"
                | "co"
                | "edu"
                | "gov"
                | "test"
                | "local"
                | "localhost"
                | "invalid"
                | "example"
                | "cloud"
                | "uk"
        )
}

// The editor positions the caret at the start of a line reference, including
// when Markdown names a range such as #L18-L21 or #L18C3-L21C5.
fn anchor(value: &str) -> Option<(usize, usize)> {
    let point = |s: &str| {
        let s = s.strip_prefix(['L', 'l']).unwrap_or(s);
        let (line, col) = s.split_once(['C', 'c']).unwrap_or((s, "1"));
        let pair = (line.parse::<usize>().ok()?, col.parse::<usize>().ok()?);
        (pair.0 > 0 && pair.1 > 0).then_some(pair)
    };
    if !value.starts_with(['L', 'l']) {
        return None;
    }
    if let Some((start, end)) = value.split_once('-') {
        point(end)?;
        point(start)
    } else {
        point(value)
    }
}

// path:line[:column]. Search tools put the matched text right after the last
// colon, so take the first number and ignore whatever follows.
fn numbered(word: &str) -> Option<(&str, usize, usize)> {
    word.match_indices(':').find_map(|(i, _)| {
        let mut parts = word[i + 1..].split(':').map(str::parse);
        let line = parts.next()?.ok()?;
        let column = parts.next().and_then(Result::ok).unwrap_or(1);
        Some((&word[..i], line, column))
    })
}

pub fn find(text: &str, cwd: Option<&Path>) -> Vec<Location> {
    let mut hits = vec![];
    for (token, markdown) in text.lines().flat_map(words).take(12_000) {
        let word = token
            .trim_start_matches(['(', '[', '"', '\'', '\x60'])
            .trim_end_matches([')', ']', '"', '\'', '\x60', ',', ';', '.', ':']);
        let mut anchored = false;
        let (file, line, column) = if let Some((file, suffix)) = word.rsplit_once('#')
            && let Some((line, col)) = anchor(suffix)
        {
            anchored = !file.is_empty();
            (file, line, col)
        } else if let Some(found) = numbered(word) {
            found
        } else {
            continue;
        };
        if file.len() > 1024
            || file.contains("://")
            || file.starts_with("//")
            || file.starts_with(r"\\")
            || (!anchored
                && Path::new(file).extension().is_none()
                && !known_extensionless_name(file.rsplit(['/', '\\']).next().unwrap_or_default()))
            || address_or_version(file)
            || line == 0
        {
            continue;
        }
        let mut path = if markdown && file.contains("%20") {
            PathBuf::from(file.replace("%20", " "))
        } else {
            PathBuf::from(file)
        };
        if path.is_relative()
            && let Some(base) = cwd
        {
            path = base.join(path);
        }
        let loc = Location {
            path,
            line,
            // Some tools count columns from zero.
            column: column.max(1),
        };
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
    fn server_addresses_and_versions_are_not_file_locations() {
        let text = "127.0.0.1:3000 localhost:80 example.com:8080 10.0.0.1:80:1 \
                    v1.2.3:9 example.uk/index.html:12 https://example.com/Makefile#L2 \
                    example.com/.env:1 //server/Dockerfile:3";
        assert!(find(text, None).is_empty());
        let hits = find(
            "main.rs:2 allocator.cc:217 ./example.com:12 [ref](dir/a%20b.rs#L18C3-L21C5)",
            None,
        );
        assert_eq!(hits.len(), 4);
        assert_eq!(hits[3].path, Path::new("dir/a b.rs"));
        assert_eq!((hits[3].line, hits[3].column), (18, 3));
        assert_eq!(find("solver2.f90:10", None).len(), 1);
        assert_eq!(find("`justfile#L3` step:42 #L4", None).len(), 1);
        // A host never starts with a dot, whatever the file's suffix.
        let hits = find(".env:1 .env.local:3 .env.example#L4 .env.test:5", None);
        assert_eq!(
            hits.iter().map(|h| h.line).collect::<Vec<_>>(),
            [1, 3, 4, 5]
        );
    }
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
        // Only links are encoded.
        let hits = find("'src/a%20b.rs:3'", None);
        assert_eq!(hits[0].path, Path::new("src/a%20b.rs"));
    }
    #[test]
    fn file_and_line_in_any_language() {
        let hits = find(
            "error (lib/a.rs:2:3) lib/a.rs:2:3 x.py:42: https://example.com:12 09:00 y.py:7:0:",
            None,
        );
        assert_eq!(hits.len(), 3);
        // Python tools count columns from zero.
        assert_eq!((hits[2].line, hits[2].column), (7, 1));
        assert_eq!(hits[0].offset("á\nA文b"), 4);
        assert_eq!(hits[1].line, 42);
        assert_eq!(find(r"C:\src\app.ts:6:5", None)[0].column, 5);
        // Lines count from one. Zero stands for the whole file.
        assert!(find("lib/a.rs:0", None).is_empty());
    }
    #[test]
    fn search_results_link_the_matched_line() {
        let hits = find(
            "src/lib.rs:12:pub fn run() {\nsrc/lib.rs:14:    run();\n\
             C:\\app\\main.rs:7:3:std::env::args()\napp.log:9:10:42 started",
            None,
        );
        let hits = hits
            .iter()
            .map(|h| (h.path.to_str().unwrap(), h.line, h.column))
            .collect::<Vec<_>>();
        assert_eq!(
            hits,
            [
                ("src/lib.rs", 12, 1),
                ("src/lib.rs", 14, 1),
                ("C:\\app\\main.rs", 7, 3),
                ("app.log", 9, 10),
            ]
        );
    }
}
