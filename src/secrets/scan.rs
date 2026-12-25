//! What a key or password looks like. `scripts/check-secrets.py` has the same kinds, and the
//! samples in `scripts/key-samples.json` test both.
use super::Id;
use regex::bytes::{Regex, RegexBuilder, RegexSet, RegexSetBuilder};
use std::{ops::Range, sync::LazyLock};

/// Something that looks like a key or password. The value itself is not in here.
#[derive(Clone, Debug)]
pub(crate) struct Find {
    /// Counted from 1.
    pub line: usize,
    pub kind: &'static str,
    pub id: Id,
}

/// Nobody reads more than this, so the search ends there.
pub(crate) const MOST: usize = 1000;

/// The value is the group, or all of it.
const KINDS: [(&str, &str); 23] = [
    (
        "AWS access key ID",
        r"\b(?:AKIA|ASIA|ABIA|ACCA)[A-Z0-9]{16}\b",
    ),
    (
        "AWS secret key",
        r#"(?i)aws.{0,20}(?:secret|session).{0,30}["'\s:=]([a-z0-9/+=]{40,})"#,
    ),
    ("Anthropic key", r"\bsk-ant-[\w-]{16,}"),
    ("OpenAI key", r"\bsk-(?:[a-z]+-)?[A-Za-z0-9_-]{20,}"),
    (
        "GitHub token",
        r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_\w{30,})",
    ),
    (
        "GitLab token",
        r"\bgl(?:pat|ptt|cbt|rt|dt|ft|soat|agent|oas)-[\w-]{16,}",
    ),
    (
        "Slack token",
        r"\bx(?:ox[abeoprs]|app)-[\w-]{10,}|hooks\.slack\.com/(?:services|workflows)/T\w+/\w+[\w/]*",
    ),
    (
        "Discord webhook",
        r"discord(?:app)?\.com/api/webhooks/\d{15,}/[\w-]{30,}",
    ),
    (
        "Google key",
        r"\bAIza[\w-]{35}|\bya29\.[\w-]{20,}|\bGOCSPX-[\w-]{20,}",
    ),
    (
        "Azure key",
        r"(?i)\b(?:AccountKey|SharedAccessKey|sig)=([a-z0-9+/%]{40,}=*)",
    ),
    (
        "Stripe key",
        r"\b(?:[rs]k_(?:live|test)|whsec)_[A-Za-z0-9+/]{16,}",
    ),
    (
        "npm token",
        r"\bnpm_[A-Za-z0-9]{36}|_authToken\s*=\s*([^\s$]{16,})",
    ),
    ("PyPI token", r"\bpypi-[\w-]{50,}"),
    ("crates.io token", r"\bcio[A-Za-z0-9]{32}\b"),
    ("Hugging Face token", r"\bhf_[A-Za-z0-9]{30,}"),
    ("SendGrid key", r"\bSG\.[\w-]{16,}\.[\w-]{16,}"),
    ("Telegram token", r"\b\d{8,10}:AA[\w-]{33}\b"),
    ("DigitalOcean token", r"\bdo[opr]_v1_[a-f0-9]{64}"),
    ("Shopify token", r"\bshp(?:at|ca|pa|ss)_[a-fA-F0-9]{32}"),
    (
        "signed token (JWT)",
        r"\beyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}",
    ),
    // The first line alone is not a key. Text that looks for keys has it too.
    (
        "private key",
        r#"-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----(?:\s|\\[nr]|["'+,])*(?:[A-Z][\w-]*: .*\s+)*([A-Za-z0-9+/=]{40,})"#,
    ),
    (
        LOGIN,
        r#"\b[a-z][a-z0-9+.-]*://[^\s/:@"'<>]*:([^\s/@"'<>]{3,})@([^\s/:"'<>?#)]+)"#,
    ),
    (
        VALUE,
        r#"(?i)(?:passw(?:or)?d|secret|token|api_?key|access_?key|private_?key|credentials?)\w*["']?\s*(?::[^=\n"']{0,30}=|[:=]|=>)\s*["'`]([^"'`\s]{16,})["'`]"#,
    ),
];
const LOGIN: &str = "password in an address";
const VALUE: &str = "password or token";
/// `NAME=value` in a file for settings, where no quotes tell the value from code.
const SETTING: &str = r#"(?im)^[ \t]*(?:export[ \t]+)?(\w*(?:passw(?:or)?d|pass|pwd|secret|token|key|credentials?)(?:_base)?\d*)[ \t]*=[ \t]*["']?([^\s"'#]{6,})"#;

fn regex(pattern: &str) -> Regex {
    let regex = RegexBuilder::new(pattern).unicode(false).build();
    regex.expect("a pattern that the tests build too")
}
/// All at once, to pass over text that has none of them.
static ANY: LazyLock<RegexSet> = LazyLock::new(|| {
    let set = RegexSetBuilder::new(KINDS.map(|(_, pattern)| pattern))
        .unicode(false)
        .build();
    set.expect("patterns that the tests build too")
});
static EACH: LazyLock<Vec<Regex>> =
    LazyLock::new(|| KINDS.map(|(_, pattern)| regex(pattern)).into());
static SETTINGS: LazyLock<Regex> = LazyLock::new(|| regex(SETTING));
/// What stands for a value in an example.
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)^(?:[{$%<\[].*|(?:your|change|replace|example|sample|dummy|fake|test|insert|todo|(?:my|some|the)[_.-]).*|pass(?:word|wd)?\d*|pwd|secret|token|none|null|true|false|x+|\*+|\.+)$",
    )
});
static NOWHERE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)(?:^|\.)(?:example(?:\.\w+)?|test|invalid|localhost)$"));

/// The names that a file for settings has. A template of one is like any other file.
fn settings(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let template = [
        "example", "sample", "template", "dist", "defaults", "schema",
    ];
    let template = name.split('.').any(|part| template.contains(&part));
    (name == ".env" || name.starts_with(".env.") || name.ends_with(".env")) && !template
}

/// Lists of checksums. Only formats that are a key everywhere count there.
fn locks(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.ends_with(".lock")
        || name.ends_with(".sum")
        || matches!(
            name,
            "package-lock.json" | "npm-shrinkwrap.json" | "pnpm-lock.yaml" | "packages.lock.json"
        )
}

/// Whether a file that is new with this name should stay out, whatever it holds.
pub(crate) fn name(path: &str) -> Option<Find> {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let ends = |ends: &[&str]| ends.iter().any(|end| name.ends_with(end));
    let keys = match &*name {
        ".env" | ".netrc" | ".pgpass" | ".git-credentials" | ".pypirc" => true,
        "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519" => true,
        // Others, such as `.env.production`, are often shared and only their lines count.
        _ if name.starts_with(".env.") => ends(&[".local"]),
        _ => ends(&[".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk"]),
    };
    keys.then(|| Find {
        line: 1,
        kind: "a file that usually holds a key or password",
        id: Id::of(&[b"file\0", path.as_bytes()].concat()),
    })
}

/// Whether the text looks made by a machine, unlike a name or a path.
fn random(text: &[u8]) -> bool {
    let mut counts = [0u32; 256];
    text.iter().for_each(|b| counts[usize::from(*b)] += 1);
    let share = counts.iter().filter(|n| **n > 0);
    let share = share.map(|n| f64::from(*n) / text.len() as f64);
    let bits: f64 = share.map(|p| -p * p.log2()).sum();
    text.iter().any(u8::is_ascii_digit) && text.iter().any(u8::is_ascii_alphabetic) && bits > 3.5
}

/// Whether so few characters take part that it only shows the form, such as `ghp_xxxx`.
fn filler(text: &[u8]) -> bool {
    let mut seen = [false; 256];
    text.iter().for_each(|b| seen[usize::from(*b)] = true);
    seen.iter().filter(|seen| **seen).count() < 10
}

pub(crate) fn text(text: &[u8]) -> Vec<Find> {
    find(text, false, false)
}

/// The same for the content of a file, whose name tells more about it.
pub(crate) fn file(path: &str, text: &[u8]) -> Vec<Find> {
    find(text, settings(path), locks(path))
}

fn find(text: &[u8], settings: bool, locks: bool) -> Vec<Find> {
    let mut found: Vec<(Range<usize>, usize, &str)> = vec![];
    let mut add = |range: Range<usize>, start, kind| {
        // One value is one find, by the first kind that knows it.
        // One more than anyone reads, so that the reader knows of it.
        if found.len() <= MOST
            && found
                .iter()
                .all(|(r, ..)| r.end <= range.start || range.end <= r.start)
        {
            found.push((range, start, kind));
        }
    };
    for n in ANY.matches(text) {
        let kind = KINDS[n].0;
        for all in EACH[n].captures_iter(text) {
            let value = all.get(1).or(all.get(0)).unwrap();
            let bytes = value.as_bytes();
            let real = match kind {
                LOGIN => !NOWHERE.is_match(&all[2]) && !PLACEHOLDER.is_match(bytes),
                VALUE => !locks && random(bytes) && !bytes.iter().any(|b| b"{}$".contains(b)),
                "AWS access key ID" => !bytes.ends_with(b"EXAMPLE") && !filler(bytes),
                // Names of styles and branches can begin like one.
                "OpenAI key" => random(bytes) && bytes.iter().any(u8::is_ascii_uppercase),
                _ => !filler(bytes),
            };
            if real {
                add(value.range(), all.get(0).unwrap().start(), kind);
            }
        }
    }
    if settings {
        for all in SETTINGS.captures_iter(text) {
            let name = all[1].to_ascii_uppercase();
            let public = name.windows(6).any(|part| part == b"PUBLIC");
            if !public && !PLACEHOLDER.is_match(&all[2]) {
                add(
                    all.get(2).unwrap().range(),
                    all.get(1).unwrap().start(),
                    VALUE,
                );
            }
        }
    }
    found.sort_by_key(|(_, start, _)| *start);
    let (mut line, mut at) = (1, 0);
    let finds = found.into_iter().map(|(range, start, kind)| {
        line += text[at..start].iter().filter(|b| **b == b'\n').count();
        at = start;
        let id = Id::of(&text[range]);
        Find { line, kind, id }
    });
    finds.collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Made-up keys by kind, and lines without one.
    pub(crate) fn samples() -> (Vec<(String, String)>, Vec<String>) {
        let file = include_str!("../../scripts/key-samples.json");
        let file: serde_json::Value = serde_json::from_str(file).unwrap();
        let text = |v: &serde_json::Value| v.as_str().unwrap().to_owned();
        let whole = |v: &serde_json::Value| v.as_array().unwrap().iter().map(text).collect();
        let found = file["found"].as_object().unwrap().iter();
        let found = found.map(|(kind, parts)| (kind.clone(), whole(parts)));
        let fine = file["fine"].as_array().unwrap().iter().map(text);
        (found.collect(), fine.collect())
    }

    fn shown(finds: Vec<Find>) -> Vec<String> {
        let row = |f: Find| format!("{} {}", f.line, f.kind);
        finds.into_iter().map(row).collect()
    }

    #[test]
    fn every_kind_is_found_once_where_it_stands_and_samples_are_not() {
        let (found, fine) = samples();
        assert_eq!(found.len(), KINDS.len());
        for (kind, key) in found {
            for end in ["\n", "\r\n"] {
                let text = format!("Ä first line{end}{key}{end}");
                assert_eq!(shown(super::text(text.as_bytes())), [format!("2 {kind}")]);
            }
        }
        for line in fine {
            assert_eq!(shown(super::text(line.as_bytes())), [""; 0], "{line}");
        }
        for line in [
            // In parts, because the stricter script for this repository stops on them.
            concat!("ghp", "_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"),
            concat!("sk", "-toast-container-with-many-words-1"),
            concat!("sk", "-eslint-plugin-of-the-day"),
            concat!("postgres://app", ":your_password@db.company.com/live"),
            "https://github.com/a/b#L1-L2 git@github.com:a/b.git ssh://git@host:22/a@b",
        ] {
            assert_eq!(shown(super::text(line.as_bytes())), [""; 0], "{line}");
        }
    }

    #[test]
    fn the_name_of_a_file_says_what_counts_there() {
        let lines = b"PORT=3000\nDB_PASSWORD=made-up1\nexport API_KEY='made up'\nNEXT_PUBLIC_KEY=made-up2\n\
            SESSION_SECRET=changeme\nTOKEN_URL=https://a.example.com\nSECRET_KEY_BASE=${OTHER}\n";
        let value = |line| format!("{line} {VALUE}");
        for name in [".env", "web/.env.production", "prod.env"] {
            assert_eq!(shown(file(name, lines)), [value(2)], "{name}");
        }
        for name in [".env.example", "run.sh", "notes.md"] {
            assert_eq!(shown(file(name, lines)), [""; 0], "{name}");
        }
        let (found, _) = samples();
        let value = &found.iter().find(|(kind, _)| kind == VALUE).unwrap().1;
        assert_eq!(file("src/a.rs", value.as_bytes()).len(), 1);
        assert_eq!(file("web/yarn.lock", value.as_bytes()).len(), 0);
        for path in [
            ".env",
            "web/.env.local",
            ".env.test.local",
            "a/id_ed25519",
            "sign.P12",
        ] {
            assert!(name(path).is_some(), "{path}");
        }
        for path in [
            ".env.example",
            ".env.production",
            "id_rsa.pub",
            "deck.key",
            "env.ts",
        ] {
            assert!(name(path).is_none(), "{path}");
        }
    }
}
