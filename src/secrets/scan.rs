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
const KINDS: [(&str, &str); 32] = [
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
        r#"\bnpm_[A-Za-z0-9]{36}|_authToken\s*=\s*([^\s$]{16,})|:_(?:password|auth)\s*=\s*["']?([^\s"'$<]{8,})"#,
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
    ("Groq key", r"\bgsk_[A-Za-z0-9]{40,}"),
    ("xAI key", r"\bxai-[A-Za-z0-9]{60,}"),
    ("Docker token", r"\bdckr_[op]at_[\w-]{20,}"),
    ("Vault token", r"\bhv[bsr]\.[\w-]{20,}"),
    ("Atlassian token", r"\bAT(?:AT|CT)T3[\w=-]{40,}"),
    ("Databricks token", r"\bdapi[a-f0-9]{32}"),
    ("Linear key", r"\blin_(?:api|oauth)_[A-Za-z0-9]{32,}"),
    ("age key", r"\bAGE-SECRET-KEY-1[A-Z0-9]{58}"),
    // The first line alone is not a key. Text that looks for keys has it too. The second form
    // is a whole key file in Base64, as Kubernetes has it.
    (
        PRIVATE,
        r#"-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----(?:\s|\\+[nr]|["'+,;#*>]|//)*(?:[A-Z][\w-]*: .*\s+)*([A-Za-z0-9+/=]{40,})|\b(LS0tLS1CRUdJTi(?:BQUklWQVRFIEtF|BSU0EgUFJJVkFURSBL|BFQyBQUklWQVRFIEtF|BEU0EgUFJJVkFURSBL|BPUEVOU1NIIFBSSVZBVEUgS0|BFTkNSWVBURUQgUFJJVkFURSBL)[A-Za-z0-9+/=]{20,})"#,
    ),
    (
        HEADER,
        r#"(?i)\b(?:authorization["']?\s*[:=,]\s*["'`]?(?:bearer|basic|token)\s+|x-api-key["']?\s*[:,]\s*["'`]?)([\w.~+/=-]{16,})"#,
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
const HEADER: &str = "token in a header";
const PRIVATE: &str = "private key";
/// `NAME=value` in a file for settings, where no quotes tell the value from code.
const SETTING: &str = r#"(?im)^[ \t]*(?:export[ \t]+)?(\w*(?:passw(?:or)?d|pass|pwd|secret|token|key|credentials?)(?:_base)?\d*)[ \t]*=[ \t]*["']?([^\s"'#]{6,})"#;
/// `name: value` or `name=value` alone on a line of a script, another file for settings or a
/// message. What has brackets or a dollar sign is made by the script. A very long one is encrypted.
const LINE: &str = r#"(?im)^[ \t]*(?:[->*][ \t]+)?(?:(?:export|env|arg|set)[ \t]+)?["'`]?([\w.-]*(?:passw(?:or)?d|pwd|secret|token|(?:api|access|private|secret)[_-]?key(?:_base)?|credentials?)\d*)["']?[ \t]*[:=][ \t]*["']?([^\s"'`#,;(){}\[\]<>$]{12,200})["'`]?[ \t]*(?:[ \t]#.*)?\r?$"#;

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
static LINES: LazyLock<Regex> = LazyLock::new(|| regex(LINE));
/// A line break or tab as code writes it, right before something else.
static ESCAPE: LazyLock<Regex> = LazyLock::new(|| regex(r"\\[nrt]\w"));
/// What stands for a value in an example.
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)^(?:[{$%<\[].*|(?:your|change|replace|example|sample|dummy|fake|test|insert|todo|(?:my|some|the)[_.-]).*|pass(?:word|wd)?\d*|pwd|secret|token|none|null|true|false|x+|\*+|\.+)$",
    )
});
/// A path or the name of something at Amazon, which says where a secret is. The first folder is a
/// word, because a random value can begin with a slash too.
static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"^(?:arn:[\w-]+:[\w-]+:[\w:/.@*+=,-]+|(?:~|\.\.?|[A-Za-z]:|/(?:\.?[A-Za-z][a-z_-]+\d?|v\d))[\\/][\w.@\\/-]+)$",
    )
});
/// A name that a workflow or Terraform knows.
static KNOWN: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"^(?:refs/[\w./@-]+|(?:steps|needs|jobs|secrets|inputs|vars|env|matrix|github|var|local|module|data)\.[\w.-]+)$",
    )
});
/// `public` as a word of its own in a name, unlike in `republic` or `publication`.
static PUBLIC: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?:^|[^A-Za-z])(?:public(?:[^a-z]|key|$)|PUBLIC(?:[^A-Za-z]|KEY|$))|Public(?:[^a-z]|key|$)",
    )
});
static UUID: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$"));
static NOWHERE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)(?:^|\.)(?:example(?:\.\w+)?|test|invalid|localhost)$"));

/// The names that a file for settings has. A template of one is like any other file.
fn settings(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let template = [
        "example", "sample", "template", "dist", "defaults", "schema",
    ];
    let template = name.split('.').any(|part| template.contains(&part));
    (matches!(&*name, ".env" | ".envrc") || name.starts_with(".env.") || name.ends_with(".env"))
        && !template
}

/// Scripts and settings, where a value often stands without quotes.
fn plain(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let end = name.rsplit('.').next().unwrap_or_default();
    #[rustfmt::skip]
    let ends = [
        "yml", "yaml", "ini", "cfg", "cnf", "conf", "config", "properties", "tfvars", "service",
        "sh", "bash", "zsh", "fish", "bashrc", "zshrc", "zshenv", "profile", "npmrc",
    ];
    ends.contains(&end) || name.starts_with("dockerfile") || end == "dockerfile"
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

const NAMED: &str = "a file that usually holds a key or password";

/// Whether a file with this name should stay out, whatever it holds. Of a `.env` that is not new
/// only the lines count.
fn named(path: &str, new: bool) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let ends = |ends: &[&str]| ends.iter().any(|end| name.ends_with(end));
    match &*name {
        ".env" => new,
        ".netrc" | ".pgpass" | ".git-credentials" | ".pypirc" => true,
        "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519" => true,
        // Others, such as `.env.production`, are often shared and only their lines count.
        _ if name.starts_with(".env.") => new && ends(&[".local"]),
        _ => ends(&[".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk"]),
    }
}

/// What the name of a changed file says. The text is part of it, so that another file with this
/// name is another find.
pub(crate) fn name(path: &str, new: bool, text: &[u8]) -> Vec<Find> {
    let mut finds = vec![];
    if new {
        finds = self::text(path.as_bytes());
        finds.iter_mut().for_each(|find| find.line = 1);
    }
    if named(path, new) {
        let text = Id::of(text);
        finds.push(Find {
            line: 1,
            kind: NAMED,
            id: Id::of(&[b"file\0", path.as_bytes(), b"\0", &text.0].concat()),
        });
    }
    finds
}

/// Whether a file that only got a new name is to be read as a new one.
pub(crate) fn renamed(from: &str, to: &str) -> bool {
    let reads = |path| [named(path, true), settings(path), plain(path)];
    let new = reads(from).into_iter().zip(reads(to));
    new.into_iter().any(|(old, new)| new && !old) || !text(to.as_bytes()).is_empty()
}

/// The first or last line of a private key, when nothing else is on that line.
pub(crate) fn edge(line: &[u8]) -> Option<(bool, &[u8])> {
    static EDGE: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r#"(-----(?:(BEGIN)|END) [A-Z ]*PRIVATE KEY(?: BLOCK)?-----)(?:\s|\\+[nr]|["'+,;)])*$"#,
        )
    });
    let all = EDGE.captures(line)?;
    Some((all.get(2).is_some(), all.get(1)?.as_bytes()))
}

/// The end of a line that names a secret, when the value can be on the next line. Tools that lay
/// out code break a long one there.
pub(crate) fn above(line: &[u8]) -> Option<&[u8]> {
    static ABOVE: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r#"(?i)[\w.-]*(?:(?:passw(?:or)?d|secret|token|api_?key|access_?key|private_?key|credentials?)\w*["']?\s*(?::[^=\n"']{0,30}=|[:=]|=>)|(?:authorization|x-api-key)["']?\s*[:=,])\s*$"#,
        )
    });
    // Most lines end otherwise, and one can be very long.
    let last = line.trim_ascii_end().last()?;
    let end = &line[line.len().saturating_sub(300)..];
    let name = b"=:>,".contains(last).then(|| ABOVE.find(end))?;
    Some(name?.as_bytes())
}

static DATE: LazyLock<Regex> = LazyLock::new(|| regex(r"^\d{4}-\d\d-\d\dT"));

/// Whether the text looks made by a machine, unlike a name, a path or a time.
fn random(text: &[u8]) -> bool {
    let mut counts = [0u32; 256];
    text.iter().for_each(|b| counts[usize::from(*b)] += 1);
    let share = counts.iter().filter(|n| **n > 0);
    let share = share.map(|n| f64::from(*n) / text.len() as f64);
    let bits: f64 = share.map(|p| -p * p.log2()).sum();
    // Few characters can take part in a hexadecimal number, and in a short text.
    let least = match () {
        () if DATE.is_match(text) => return false,
        () if text.iter().all(u8::is_ascii_hexdigit) => 2.5,
        () if !words(text) => 3.,
        () => 3.5,
    };
    text.iter().any(u8::is_ascii_digit) && text.iter().any(u8::is_ascii_alphabetic) && bits > least
}

/// Whether it is words and numbers only, such as `my-app-tls-2024` or `sha256`.
fn words(text: &[u8]) -> bool {
    text.split(|b| !b.is_ascii_alphanumeric()).all(|part| {
        let letters = part.iter().take_while(|b| b.is_ascii_alphabetic()).count();
        part[letters..].iter().all(u8::is_ascii_digit)
    })
}

/// Whether the value beside this name is public, or only tells where the secret is. In a file for
/// settings (`set`) any value counts, so there only a path or an `arn:` tells that.
fn harmless(name: &[u8], value: &[u8], set: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    let has = |words: &[&str]| {
        let mut words = words.iter().map(|word| word.as_bytes());
        words.any(|word| lower.windows(word.len()).any(|part| part == word))
    };
    let secret = has(&["secret", "pass", "pwd", "private"]);
    PLACE.is_match(value)
        || !set && KNOWN.is_match(value)
        || !secret && PUBLIC.is_match(name)
        || !secret && has(&["credential"]) && !has(&["token", "key"]) && UUID.is_match(value)
}

/// All of a private key from its first line on. That line alone is the same in many keys. `text`
/// ends where the next key begins, so that a file with many keys is read only once.
fn body(text: &[u8]) -> Vec<u8> {
    let inside = |b: &&u8| b.is_ascii_alphanumeric() || b"+/=\\\"',;#*> \t\r\n".contains(b);
    let all = text.iter().take_while(inside);
    all.filter(|b| !b.is_ascii_whitespace()).copied().collect()
}

/// Whether so few characters take part that it only shows the form, such as `ghp_xxxx`.
fn filler(text: &[u8]) -> bool {
    let mut seen = [false; 256];
    text.iter().for_each(|b| seen[usize::from(*b)] = true);
    seen.iter().filter(|seen| **seen).count() < 10
}

pub(crate) fn text(text: &[u8]) -> Vec<Find> {
    find(text, Some(&LINES), false)
}

/// The same for the content of a file, whose name tells more about it.
pub(crate) fn file(path: &str, text: &[u8]) -> Vec<Find> {
    let locks = locks(path);
    let lines = match () {
        () if settings(path) => Some(&*SETTINGS),
        () if plain(path) && !locks => Some(&*LINES),
        () => None,
    };
    find(text, lines, locks)
}

/// `lines` has a name and a value where no quotes are needed.
fn find(text: &[u8], lines: Option<&Regex>, locks: bool) -> Vec<Find> {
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
    let mut known = |text: &[u8], again: bool| {
        for n in ANY.matches(text) {
            let kind = KINDS[n].0;
            if again && [LOGIN, VALUE].contains(&kind) {
                continue;
            }
            for all in EACH[n].captures_iter(text) {
                let value = all.iter().skip(1).flatten().next().or(all.get(0)).unwrap();
                let bytes = value.as_bytes();
                let real = match kind {
                    LOGIN => !NOWHERE.is_match(&all[2]) && !PLACEHOLDER.is_match(bytes),
                    VALUE => {
                        let part = |b: &&u8| b.is_ascii_alphanumeric() || b"_-.".contains(b);
                        let at = all.get(0).unwrap().start();
                        let from = at - text[..at].iter().rev().take_while(part).count();
                        // A type can stand between the name and the value.
                        let name = text[from..].iter().take_while(part).count();
                        let name = &text[from..from + name];
                        !locks
                            && random(bytes)
                            && !bytes.iter().any(|b| b"{}$".contains(b))
                            && !harmless(name, bytes, false)
                    }
                    HEADER => random(bytes) && !PLACEHOLDER.is_match(bytes),
                    "AWS access key ID" => !bytes.ends_with(b"EXAMPLE") && !filler(bytes),
                    // Names of styles and branches can begin like one. Others who use the form
                    // have one long hexadecimal number.
                    "OpenAI key" => {
                        let mut parts = bytes.split(|b| !b.is_ascii_alphanumeric());
                        let number = |part: &[u8]| {
                            part.len() >= 32 && part.iter().all(u8::is_ascii_hexdigit)
                        };
                        // `sk` is also Slovak, and a file for it can have a checksum in its name.
                        let after = &text[value.end()..];
                        let file = matches!(after, [b'.', b'a'..=b'z', ..]);
                        random(bytes)
                            && (parts.any(number) && !file
                                || bytes.iter().any(u8::is_ascii_uppercase))
                    }
                    _ => !filler(bytes),
                };
                if real {
                    add(value.range(), all.get(0).unwrap().start(), kind);
                }
            }
        }
    };
    known(text, false);
    // In code the letter of a `\n` would pass for the first one of the key behind it.
    let mut at = 0;
    let mut spaced = vec![];
    while let Some(escape) = ESCAPE.find_at(text, at) {
        if spaced.is_empty() {
            spaced = text.to_vec();
        }
        at = escape.start() + 2;
        spaced[escape.start()..at].fill(b' ');
    }
    if !spaced.is_empty() {
        known(&spaced, true);
    }
    for all in lines.iter().flat_map(|lines| lines.captures_iter(text)) {
        let (name, value) = (all.get(1).unwrap(), all.get(2).unwrap());
        let bytes = value.as_bytes();
        let set = lines.is_some_and(|lines| std::ptr::eq(lines, &*SETTINGS));
        let real = set || !words(bytes) && random(bytes) && !bytes.windows(3).any(|b| b == b"://");
        if real && !harmless(name.as_bytes(), bytes, set) && !PLACEHOLDER.is_match(bytes) {
            add(value.range(), name.start(), VALUE);
        }
    }
    found.sort_by_key(|(_, start, _)| *start);
    let keys = found.iter().filter(|(.., kind)| *kind == PRIVATE);
    let mut keys: Vec<usize> = keys.map(|(range, ..)| range.start).collect();
    keys.sort_unstable();
    let (mut line, mut at) = (1, 0);
    let finds = found.into_iter().map(|(range, start, kind)| {
        line += text[at..start].iter().filter(|b| **b == b'\n').count();
        at = start;
        let id = match kind {
            PRIVATE => {
                let next = keys.get(keys.partition_point(|key| *key <= range.start));
                Id::of(&body(
                    &text[range.start..next.copied().unwrap_or(text.len())],
                ))
            }
            _ => Id::of(&text[range]),
        };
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

    /// Whoever reads only the changed lines needs as much of the line above as the whole text has.
    #[test]
    fn a_name_on_the_line_above_is_kept_for_the_value_below_it() {
        let far = "x".repeat(30);
        for (above, kind) in [
            ("  \"dbPassword\":", VALUE),
            ("  'token' =>", VALUE),
            ("api_key =", VALUE),
            ("  ACCESS_KEY:", VALUE),
            ("let privateKey:", VALUE),
            ("credentials: Map<A, B> = ", VALUE),
            ("secret:\r", VALUE),
            (&format!("token_{far}: &str ="), VALUE),
            ("  'x-api-key',", HEADER),
            ("  \"X-Api-Key\":", HEADER),
        ] {
            let value = format!("    \"{MADE_UP}\",\n");
            let name = super::above(above.as_bytes()).unwrap_or_default();
            for name in [above.as_bytes(), name] {
                let text = [name, b"\n", value.as_bytes()].concat();
                assert_eq!(shown(super::text(&text)), [format!("1 {kind}")], "{above}");
            }
        }
        // A public one is told by its whole name.
        let name = super::above(b"  app.publicToken:").unwrap_or_default();
        assert_eq!(name, b"app.publicToken:");
        for line in ["", "token", "  id:", "f(token,", "token: [", "// token: a,"] {
            assert!(super::above(line.as_bytes()).is_none(), "{line}");
        }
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
        // Others give out keys in the form of OpenAI, in small letters only.
        for start in ["sk", "sk-or-v1"] {
            let key = format!("{start}-{}", "3f9a1c7e5b2d4046".repeat(2));
            // The end of a comment reads like more of it.
            for text in ["{}", "<!--{}-->", "Use {}.", "_{}_", "'{}'.trim()"] {
                let text = text.replace("_{}", "{}").replace("{}", &key);
                assert_eq!(shown(super::text(text.as_bytes())), ["1 OpenAI key"]);
            }
            let file = format!("assets/datepicker.{key}.js");
            assert_eq!(shown(super::text(file.as_bytes())), [""; 0]);
        }
        // Only small letters can be a checksum in the name of a file.
        let key = format!("sk-{}", "3f9A1c7E5b2D4046".repeat(2));
        for text in [format!("{key}.env"), format!("Bearer {key}.trim()")] {
            assert_eq!(shown(super::text(text.as_bytes())), ["1 OpenAI key"]);
        }
        for line in [
            // In parts, because the stricter script for this repository stops on them.
            concat!("ghp", "_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"),
            concat!("sk", "-toast-container-with-many-words-1"),
            concat!("sk", "-eslint-plugin-of-the-day"),
            concat!("sk", "-button-primary-3f9a1c7e5b2d4046"),
            concat!("sk", "-cardwithaverylongnameandnodash2024"),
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
            assert_eq!(name(path, true, b"x").len(), 1, "{path}");
        }
        for path in [
            ".env.example",
            ".env.production",
            "id_rsa.pub",
            "deck.key",
            "env.ts",
        ] {
            assert_eq!(name(path, true, b"x").len(), 0, "{path}");
        }
    }

    const MADE_UP: &str = "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0Ya";

    #[test]
    fn scripts_and_settings_need_no_quotes_around_a_value() {
        let value = format!("1 {VALUE}");
        for (path, line) in [
            ("a.yml", "password: "),
            ("docker-compose.yaml", "  - API_TOKEN="),
            ("run.sh", "export API_TOKEN="),
            ("app.ini", "db_password = "),
            ("app.properties", "db.password="),
            ("Dockerfile", "ENV SECRET_KEY="),
            ("ci.yml", "\"client-secret\": "),
        ] {
            let line = format!("{line}{MADE_UP}\r\nport: 1\n");
            assert_eq!(shown(file(path, line.as_bytes())), [&*value], "{path}");
            assert_eq!(shown(file("src/a.rs", line.as_bytes())), [""; 0], "{path}");
        }
        let short = b"  POSTGRES_PASSWORD: hunter2xyzABC99 # made up";
        assert_eq!(shown(file("compose.yml", short)), [&*value]);
        assert_eq!(
            shown(file(".envrc", b"export API_TOKEN=made-up1")),
            [&*value]
        );
        for line in [
            "secretName: my-app-tls-2024-prod",
            "secret: my-app-tls-2024-prod",
            "token: ${{ secrets.DEPLOY_KEY_2 }}",
            "TOKEN=$(cat /run/token1/abc2/def3)",
            "password: your-Pa55word-Here-9x8y7z",
            "token: https://auth.company.com/v2/t0k3n9",
            "PUBLIC_TOKEN=Zq7Rk2Wm9Xc4Vb8Nj3",
            "# password: Zq7Rk2Wm9Xc4Vb8Nj3",
            "secret: arn:aws:secretsmanager:eu-north-1:123456789012:secret:db-Zq7Rk2",
            "credentials: 3f9a1c7e-5b2d-4046-9f9a-1c7e5b2d8046",
            "private_key: /etc/keys/Zq7Rk2Wm9Xc4.pem",
            "private_key: ~/keys/Zq7Rk2Wm9Xc4",
            "private-key: ./keys/Zq7Rk2Wm9Xc4",
            "token: steps.auth.outputs.token2a",
            "secret: refs/keys/Zq7Rk2Wm9Xc4",
            "private_key: C:\\keys\\Zq7Rk2Wm9Xc4.pem",
            "token: /v1/auth/Zq7Rk2Wm9Xc4",
            // In parts, because the stricter script for this repository stops on it.
            concat!("credentialsId", ": '3f9a1c7e-5b2d-4046-9f9a-1c7e5b2d8046'"),
        ] {
            assert_eq!(shown(file("a.yml", line.as_bytes())), [""; 0], "{line}");
        }
        // A password can be made like that too, and can begin with a slash.
        for line in [
            "password: 3f9a1c7e-5b2d-4046-9f9a-1c7e5b2d8046",
            "secret: /Zq7Rk2Wm9Xc4Vb8+Nj3=",
        ] {
            assert_eq!(shown(file("a.yml", line.as_bytes())), [&*value], "{line}");
        }
        // Only a whole value that looks like a path is one, and a token in one is none.
        for value in [
            "/Zq7Rk2.Wm9Xc4Vb8",
            "/Zq7Rk2/Wm9Xc4Vb8Nj3",
            "/run/secrets/x?token=Zq7Rk2Wm9Xc4",
            "/etc/Zq7Rk2Wm9Xc4+Vb8",
            "~/Zq7Rk2!Wm9Xc4Vb8",
            "steps.Zq7Rk2!Wm9Xc4Vb8",
        ] {
            let line = format!("password: {value}");
            let finds = shown(file("a.yml", line.as_bytes()));
            assert_eq!(finds, [format!("1 {VALUE}")], "{value}");
        }
        for (value, count) in [
            ("/Zq7Rk2.Wm9X", 1),
            ("data.Zq7Rk2Wm9X", 1),
            ("refs/Zq7Rk2Wm9X", 1),
            ("/etc/keys/Zq7Rk2.pem", 0),
            ("./keys/dev.pem", 0),
            (
                "arn:aws:secretsmanager:eu-north-1:123456789012:secret:db-Zq7Rk2",
                0,
            ),
        ] {
            let line = format!("DB_PASSWORD={value}");
            assert_eq!(file(".env", line.as_bytes()).len(), count, "{value}");
        }
        // It names who signed a library.
        let net = br#"<assemblyIdentity name="A" publicKeyToken="b03f5f7f11d50a3a" />"#;
        assert_eq!(shown(file("app.config", net)), [""; 0]);
        for text in ["Set it\n\nDB_PASSWORD=", "Use\n\n- `API_TOKEN="] {
            let text = format!("{text}{MADE_UP}`\n");
            assert_eq!(shown(super::text(text.as_bytes())), [format!("3 {VALUE}")]);
        }
        let npm = format!("//r.company.com/:_password={MADE_UP}");
        assert_eq!(shown(file(".npmrc", npm.as_bytes())), ["1 npm token"]);
    }

    #[test]
    fn a_name_is_public_only_when_no_part_of_it_says_otherwise() {
        const ID: &str = "3f9a1c7e-5b2d-4046-9f9a-1c7e5b2d8046";
        for (name, value, count) in [
            ("publicKeyToken", MADE_UP, 0),
            ("publickeytoken", MADE_UP, 0),
            ("nextPublicApiKey", MADE_UP, 0),
            ("NEXT_PUBLIC_API_KEY", MADE_UP, 0),
            ("site.public.token", MADE_UP, 0),
            ("publicApiSecret", MADE_UP, 1),
            ("PUBLIC_PASSWORD", MADE_UP, 1),
            ("public_private_key", MADE_UP, 1),
            ("republic_password", MADE_UP, 1),
            ("republic_token", MADE_UP, 1),
            ("REPUBLIC_TOKEN", MADE_UP, 1),
            ("publicationToken", MADE_UP, 1),
            ("PUBLICATION_TOKEN", MADE_UP, 1),
            ("credentialsId", ID, 0),
            ("deploy_credential", ID, 0),
            ("credentials_secret", ID, 1),
            ("credential_password", ID, 1),
            ("credential_token", ID, 1),
            ("credentialKey", ID, 1),
            ("client_secret", ID, 1),
        ] {
            let code = format!("{name}: \"{value}\"");
            assert_eq!(super::text(code.as_bytes()).len(), count, "{name}");
            // There the last word of the name says that it is one.
            if !name.ends_with("Id") {
                let line = format!("{name}={value}");
                assert_eq!(file(".env", line.as_bytes()).len(), count, "{name}");
            }
        }
        let typed = format!("const token: PublicToken = \"{MADE_UP}\"");
        assert_eq!(super::text(typed.as_bytes()).len(), 1);
    }

    #[test]
    fn a_key_is_found_in_the_forms_that_code_and_tools_give_it() {
        let begin = ["-----BEGIN ", "PRIVATE KEY-----"].concat();
        let body = MADE_UP.repeat(2);
        let kube = ["LS0tLS1CRUdJTiBSU0EgU", "FJJVkFURSBLRVktLS0tLQpN", &body].concat();
        let token = ["ghp_", MADE_UP, "Ab12"].concat();
        for (text, kind) in [
            (format!("# {begin}\n# {body}\n"), "private key"),
            (format!("// {begin}\n// {body}\n"), "private key"),
            (format!("\"{begin}\\n{body}\\n\""), "private key"),
            (format!("\"{begin}\\\\n{body}\\\\n\""), "private key"),
            (format!("client-key-data: {kube}"), "private key"),
            (format!("\"one\\n{token}\\ntwo\""), "GitHub token"),
            (format!("x-api-key: {MADE_UP}"), HEADER),
        ] {
            let finds = shown(super::text(text.as_bytes()));
            assert_eq!(finds, [format!("1 {kind}")], "{text}");
        }
        // Many keys begin with the same line, and the end of a line is not part of one.
        let id = |text: &str| super::text(text.as_bytes())[0].id;
        let pem = |last: &str| format!("{begin}\n{body}\n{last}\n");
        assert_ne!(id(&pem("One")), id(&pem("Two")));
        assert_eq!(id(&pem("One")), id(&pem("One").replace('\n', "\r\n")));
        assert_ne!(id(&format!("{kube}\nOne")), id(&format!("{kube}\nTwo")));
        // The next key is not part of it, or many in one file would take minutes.
        let (one, two) = (format!("{kube}One"), format!("{kube}Two"));
        let ids: Vec<Id> = super::text(format!("{one}\n{two}\n{one}").as_bytes())
            .iter()
            .map(|find| find.id)
            .collect();
        assert_eq!(ids, [id(&one), id(&two), id(&one)]);
        // However long they are, two keys are two finds.
        let long = format!("{kube}{}", MADE_UP.repeat(9000));
        assert_ne!(id(&format!("{long}One")), id(&format!("{long}Two")));
        let cert = ["LS0tLS1CRUdJTiBD", "RVJUSUZJQ0FURS0tLS0tCk1J", &body].concat();
        assert!(super::text(format!("client-certificate-data: {cert}").as_bytes()).is_empty());
    }

    #[test]
    fn hardly_a_random_value_passes_for_words() {
        let hex = b"0123456789abcdef";
        let all = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let mut seed = 88172645463325252u64;
        // One without a digit or without a letter looks like a word or a number.
        for (set, len, most) in [
            (&hex[..], 16, 30),
            (hex, 32, 5),
            (all, 16, 800),
            (all, 32, 60),
        ] {
            let mut missed = 0;
            for _ in 0..10_000 {
                let value = (0..len).map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    set[(seed >> 20) as usize % set.len()]
                });
                missed += usize::from(!random(&value.collect::<Vec<_>>()));
            }
            println!("{len} of {}: {missed} of 10000 missed", set.len());
            assert!(missed <= most, "{missed} of {len} characters");
        }
        // One in 64 of Base64 begins with a slash, and few of those look like a path.
        let base64 = [all, &b"+/"[..]].concat();
        for len in [16, 24, 40] {
            let paths = (0..10_000).filter(|_| {
                let value = (1..len).map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    base64[(seed >> 20) as usize % base64.len()]
                });
                PLACE.is_match(&std::iter::once(b'/').chain(value).collect::<Vec<_>>())
            });
            let paths = paths.count();
            println!("{len} of Base64 after a slash: {paths} of 10000 pass for a path");
            assert!(paths <= 150, "{paths} of {len} characters");
        }
        for text in [
            "2026-01-31T10:17:38.155Z",
            "token-name-v2",
            "get_user_token_v2",
            "correct-horse-42",
        ] {
            assert!(!random(text.as_bytes()), "{text}");
        }
    }

    #[test]
    fn a_file_is_known_by_its_name_and_what_it_holds() {
        let id = |path, text: &str| name(path, true, text.as_bytes())[0].id;
        assert_eq!(id("a.p12", "one"), id("a.p12", "one"));
        assert_ne!(id("a.p12", "one"), id("a.p12", "two"));
        // One that was there before is another key now. The lines of a `.env` speak for themselves.
        assert_eq!(name("a.p12", false, b"two").len(), 1);
        assert_eq!(name(".env", false, b"two").len(), 0);
        let key = ["ghp_", MADE_UP, "Ab12"].concat();
        assert_eq!(shown(name(&key, true, b"x")), ["1 GitHub token"]);
        assert!(renamed("a", ".env") && renamed("a", &key) && renamed("a.txt", "a.yml"));
        assert!(!renamed(".env", "web/.env") && !renamed("a.rs", "b.rs"));
    }
}
