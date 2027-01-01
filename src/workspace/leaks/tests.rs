use super::*;
use crate::{model::normalise, workspace::fixture_git};
use anyhow::Context;
use std::path::PathBuf;

struct Shop {
    _temp: tempfile::TempDir,
    root: PathBuf,
}
impl Shop {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let root = normalise(temp.path())?.join("shop");
        fs::create_dir(&root)?;
        let shop = Self { _temp: temp, root };
        shop.git(&["init", "-q", "-b", "main"])?;
        for (key, value) in [
            ("user.name", "Mira Chen"),
            ("user.email", "mira@example.invalid"),
            ("commit.gpgSign", "false"),
            ("core.autocrlf", "false"),
            // Settings of the person that change how Git shows a commit.
            ("diff.noprefix", "true"),
            ("diff.mnemonicPrefix", "true"),
            ("diff.interHunkContext", "9"),
            ("diff.suppressBlankEmpty", "true"),
            ("log.follow", "true"),
            ("log.showRoot", "false"),
            ("log.diffMerges", "off"),
            ("color.ui", "always"),
        ] {
            shop.git(&["config", key, value])?;
        }
        Ok(shop)
    }
    fn git(&self, args: &[&str]) -> Result<String> {
        fixture_git(&self.root, args)
    }
    fn write(&self, name: &str, text: impl AsRef<[u8]>) -> Result<()> {
        let file = self.root.join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        Ok(fs::write(file, text)?)
    }
    fn commit(&self, subject: &str) -> Result<String> {
        self.git(&["add", "-A"])?;
        self.git(&["commit", "-q", "--allow-empty", "-m", subject])?;
        self.git(&["rev-parse", "HEAD"])
    }
    fn check(&self, range: &str) -> Result<Report> {
        let ids = self.git(&["rev-list", range])?;
        let ids: Vec<_> = ids.lines().map(str::to_owned).collect();
        commits(&self.root, &ids, &Fine::default(), &false.into())
    }
    fn found(&self, range: &str) -> Result<Vec<String>> {
        let report = self.check(range)?;
        assert_eq!(report.unread, [""; 0]);
        Ok(rows(&report))
    }
}
fn rows(report: &Report) -> Vec<String> {
    let row = |leak: &Leak| format!("{} {}", leak.place(), leak.kind);
    report.leaks.iter().map(row).collect()
}
fn key(end: &str) -> String {
    ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb", end].concat()
}

#[test]
fn a_key_is_found_in_the_commit_that_added_it_also_when_it_is_gone_again() -> Result<()> {
    let shop = Shop::new()?;
    assert!(commits(&shop.root, &[], &Fine::default(), &false.into())?.clear());
    shop.write("src/a.rs", format!("one\ntwo\n{}\n", key("01")))?;
    let first = shop.commit("Start")?;
    shop.write("src/a.rs", "one\ntwo\n")?;
    shop.commit("Take it out")?;
    shop.write("src/a.rs", format!("one\n// {}\ntwo\n", key("01")))?;
    shop.commit("Again")?;
    shop.commit(&format!("Use\n\n{}", key("02")))?;
    let report = shop.check("HEAD")?;
    let found = ["src/a.rs:3 GitHub token", "message, line 3 GitHub token"];
    assert_eq!(rows(&report), found);
    assert_eq!(report.leaks[0].commit, first);
    // What the server has already is not looked at, nor lines that only stand near a change.
    assert_eq!(shop.found("HEAD~2..HEAD~1")?, ["src/a.rs:2 GitHub token"]);
    shop.write("src/a.rs", format!("ONE\n// {}\nTWO\n", key("01")))?;
    shop.commit("Around it")?;
    shop.git(&["mv", "src/a.rs", "src/b.rs"])?;
    shop.commit("Move")?;
    assert_eq!(shop.found("HEAD~2..HEAD")?, [""; 0]);
    Ok(())
}

#[test]
fn no_line_passes_for_another_file_and_no_name_or_encoding_hides_one() -> Result<()> {
    let shop = Shop::new()?;
    shop.write("base", "x")?;
    shop.commit("Start")?;
    let odd = format!(
        "+++ b/other\n@@ -1 +1 @@\ndiff --git a/x b/x\n\n\0\n--- /dev/null\r\n{}",
        key("03")
    );
    shop.write("list.txt", &odd)?;
    shop.write("ä name.txt", key("04"))?;
    let wide: Vec<u8> = key("05").bytes().flat_map(|b| [b, 0]).collect();
    shop.write("wide.txt", [&b"\xff\xfe"[..], &wide].concat())?;
    shop.write(
        "picture.png",
        [b"\x89PNG\0\0\xff ", key("06").as_bytes()].concat(),
    )?;
    shop.write(".env", "PORT=3000\n")?;
    shop.write("web/.env.production", "PORT=3000\nDB_PASSWORD=made-up1\n")?;
    shop.write(".gitattributes", "*.txt -diff\n*.png binary\n")?;
    let mut found = vec![
        ".env:1 a file that usually holds a key or password",
        "list.txt:7 GitHub token",
        "picture.png:1 GitHub token",
        "web/.env.production:2 password or token",
        "wide.txt:1 GitHub token",
        "ä name.txt:1 GitHub token",
    ];
    if cfg!(unix) {
        shop.write("say \"hi\"\n\u{202e}\\", key("07"))?;
        found.insert(3, "say \"hi\"\\n\\u{202e}\\:1 GitHub token");
    }
    shop.commit("All kinds")?;
    let mut rows = shop.found("HEAD")?;
    rows.sort();
    found.sort();
    assert_eq!(rows, found);
    // The name of a file counts once, when it is new.
    shop.write(".env", "PORT=4000\n")?;
    shop.commit("Port")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
    Ok(())
}

#[test]
fn a_merge_has_only_what_was_added_in_it() -> Result<()> {
    let shop = Shop::new()?;
    shop.write("a", "1\n2\n3\n")?;
    shop.commit("Start")?;
    shop.git(&["switch", "-qc", "side"])?;
    shop.write("a", format!("side {}\n2\n3\n", key("08")))?;
    shop.commit("Side")?;
    shop.git(&["switch", "-q", "main"])?;
    shop.write("a", format!("main {}\n2\n3\n", key("09")))?;
    shop.commit("Main")?;
    let _ = shop.git(&["merge", "-q", "side"]);
    let both = format!("main {}\nside {}\n2\n{}\n", key("09"), key("08"), key("10"));
    shop.write("a", both)?;
    shop.commit("Merge")?;
    assert_eq!(shop.git(&["rev-list", "--count", "HEAD"])?, "4");
    let merge = [shop.git(&["rev-parse", "HEAD"])?];
    let report = commits(&shop.root, &merge, &Fine::default(), &false.into())?;
    assert_eq!(rows(&report), ["a:4 GitHub token"]);
    assert_eq!(shop.found("HEAD")?.len(), 3);

    // One side makes a file longer, and the merge drops that again.
    let lines = |first: &str, n| -> String {
        let rest = (2..n).map(|n| format!("{n}\n"));
        format!("{first}\n{}", rest.collect::<String>())
    };
    shop.write("b", lines("1", 20))?;
    shop.commit("Long")?;
    shop.git(&["switch", "-qc", "other"])?;
    shop.write("b", lines("side", 20))?;
    shop.commit("Side")?;
    shop.git(&["switch", "-q", "main"])?;
    shop.write("b", lines("main", 25))?;
    shop.commit("Main")?;
    let _ = shop.git(&["merge", "-q", "other"]);
    shop.write("b", lines(&key("14"), 20))?;
    shop.commit("Merge")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, ["b:1 GitHub token"]);
    Ok(())
}

#[test]
fn a_new_private_key_between_the_same_two_lines_is_found() -> Result<()> {
    let shop = Shop::new()?;
    let begin = ["-----BEGIN OPENSSH ", "PRIVATE KEY-----"].concat();
    let end = begin.replace("BEGIN", "END");
    let body = |start: &str| format!("{start}Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaZq7Rk2Wm9Xc4Vb8N\n");
    // The first and last line of such a file are the same in every key.
    let file = |key: &str| {
        let (same, last) = (body("b3BlbnNzaC1r"), "BAgMEBQ==");
        format!("{begin}\n{same}{key}{last}\n{end}\nafter\n")
    };
    shop.write("deploy.key", file(&body("One")))?;
    shop.commit("Key")?;
    shop.write("deploy.key", file(&(body("Two") + &body("More"))))?;
    shop.commit("New key")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, ["deploy.key:1 private key"]);
    // What is no secret about one key says nothing about the other.
    let ids = |range| anyhow::Ok(shop.check(range)?.leaks.remove(0).id);
    let two = ids("HEAD~1..HEAD")?;
    assert_ne!(ids("HEAD~1")?, two);
    shop.git(&["switch", "-qc", "side", "HEAD~1"])?;
    let more = file(&(body("Two") + &body("More"))) + "2\n3\n4\n5\n6\n7\nend\n";
    shop.write("deploy.key", more)?;
    shop.commit("New key and more below")?;
    assert_eq!(ids("HEAD~1..HEAD")?, two);
    shop.git(&["switch", "-q", "main"])?;
    // A change beside a key is none in it.
    let checksum = body("Sum");
    let text = file(&(body("Two") + &body("More"))).replace("after\n", &checksum);
    shop.write("deploy.key", format!("before\n{text}"))?;
    shop.commit("Around it")?;
    let line = format!("key = \"{begin}\\n{}\"\n", body("One").trim());
    shop.write("a.toml", format!("{line}port = 1\n"))?;
    shop.commit("In one line")?;
    shop.write("a.toml", format!("{line}port = 2\n{checksum}"))?;
    shop.commit("Port")?;
    assert_eq!(shop.found("HEAD~3..HEAD~2")?, [""; 0]);
    assert_eq!(shop.found("HEAD~2..HEAD~1")?, ["a.toml:1 private key"]);
    assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
    Ok(())
}

#[test]
fn another_openssh_key_is_another_find() -> Result<()> {
    // Made up, but every OpenSSH key of one type begins with the same line.
    let head = ["-----BEGIN OPENSSH ", "PRIVATE KEY-----"].concat();
    let same = "b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW";
    let file = |key: &str| {
        format!(
            "{head}\n{same}\n{key}Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0Ya\n{}\n",
            head.replace("BEGIN", "END")
        )
    };
    let shop = Shop::new()?;
    shop.write("sample.key", file("One"))?;
    shop.commit("Sample")?;
    let profile = tempfile::tempdir()?;
    Fine::add(profile.path(), shop.check("HEAD")?.leaks[0].id)?;
    shop.write("prod.key", file("Two"))?;
    let ids = [shop.commit("Real")?];
    let report = commits(&shop.root, &ids, &Fine::load(profile.path()), &false.into())?;
    assert_eq!(rows(&report), ["prod.key:1 private key"]);
    Ok(())
}

#[test]
fn keys_in_programs_and_in_wide_text_are_found() -> Result<()> {
    let shop = Shop::new()?;
    let aws = ["ASIA", "QWERTYUIOPASDFGH"].concat();
    let (token, aws) = (key("31"), aws.as_bytes());
    let program = [b"\x7fELF\0\0name\0", token.as_bytes(), b"\0next\n\0"].concat();
    shop.write("program", [&program, aws, b"\0n\0"].concat())?;
    let wide = |big: bool, size: usize| -> Vec<u8> {
        let text = format!("\u{feff}{}\r\nx {}", key("32"), key("33"));
        let one = |c: char| {
            let mut one = (c as u32).to_le_bytes()[..size].to_vec();
            if big {
                one.reverse();
            }
            one
        };
        text.chars().flat_map(one).collect()
    };
    for (name, big, size) in [
        ("a16", false, 2),
        ("b16", true, 2),
        ("c32", false, 4),
        ("d32", true, 4),
    ] {
        shop.write(name, wide(big, size))?;
    }
    let texts = ["title", "x", &key("36"), "end"].map(|text| {
        let text = format!("{text}\0");
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes
    });
    shop.write("windows", texts.concat())?;
    shop.commit("Binary")?;
    let two = |name| [1, 2].map(|line| format!("{name}:{line} GitHub token"));
    let mut found = ["a16", "b16", "c32", "d32"].map(two).concat();
    found.push("program:1 GitHub token".into());
    found.push("program:2 AWS access key ID".into());
    found.push("windows:1 GitHub token".into());
    assert_eq!(shop.found("HEAD")?, found);
    Ok(())
}

#[test]
fn a_merged_picture_is_named_and_hides_no_later_commit() -> Result<()> {
    let shop = Shop::new()?;
    let picture = |n: &str| [b"\x89PNG\0\0", n.as_bytes(), &[0; 50]].concat();
    shop.write("a b.png", picture("1"))?;
    shop.commit("Start")?;
    shop.git(&["switch", "-qc", "side"])?;
    shop.write("a b.png", picture("2"))?;
    shop.commit("Side")?;
    shop.git(&["switch", "-q", "main"])?;
    shop.write("a b.png", picture("3"))?;
    shop.commit("Main")?;
    let _ = shop.git(&["merge", "-q", "side"]);
    shop.write("a b.png", picture("4"))?;
    shop.write("also", key("34"))?;
    let merge = shop.commit("Merge")?;
    shop.write("later", key("35"))?;
    shop.commit("Later")?;
    let report = shop.check("HEAD~2..HEAD")?;
    assert_eq!(
        rows(&report),
        ["also:1 GitHub token", "later:1 GitHub token"]
    );
    let commit = &merge[..7];
    let what = format!("Commit {commit}: Git does not show what this merge changes in a b.png.");
    assert_eq!(report.unread, [what]);
    Ok(())
}

#[test]
fn a_file_with_a_new_name_or_a_new_key_counts_like_a_new_file() -> Result<()> {
    const FILE: &str = "a file that usually holds a key or password";
    let shop = Shop::new()?;
    shop.write("conf ä", "PORT=1\nDB_PASSWORD=made-up1\n")?;
    shop.write("plain", "x\ny\n")?;
    shop.write("a.p12", [1, 0, 2, 3])?;
    shop.commit("Start")?;
    shop.git(&["mv", "conf ä", ".env"])?;
    shop.git(&["mv", "plain", "id_rsa"])?;
    shop.commit("Move")?;
    let moved = [
        ".env:2 password or token".to_owned(),
        format!(".env:1 {FILE}"),
        format!("id_rsa:1 {FILE}"),
    ];
    assert_eq!(shop.found("HEAD~1..HEAD")?, moved);
    // One file alone too, whatever Git is set to follow.
    shop.git(&["mv", "id_rsa", "id_ed25519"])?;
    shop.git(&["mv", "a.p12", "b"])?;
    shop.commit("Another name")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
    shop.git(&["mv", "b", "a.p12"])?;
    shop.commit("Back")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, [format!("a.p12:1 {FILE}")]);
    // From one folder to another it is the same file.
    shop.write("web/x", "1\n")?;
    shop.git(&["mv", ".env", "web/.env"])?;
    shop.commit("Folder")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
    let first = shop.check("HEAD~4")?.leaks.remove(0).id;
    shop.write("a.p12", [1, 0, 9, 9])?;
    shop.commit("New key")?;
    let report = shop.check("HEAD~1..HEAD")?;
    assert_eq!(rows(&report), [format!("a.p12:1 {FILE}")]);
    // What was no secret about the old one says nothing about this one.
    assert_ne!(report.leaks[0].id, first);
    Ok(())
}

#[test]
fn a_file_that_only_a_merge_moved_counts_like_a_new_file() -> Result<()> {
    let shop = Shop::new()?;
    shop.write("conf", "PORT=1\nDB_PASSWORD=made-up1\n")?;
    shop.write("a", "1\n")?;
    shop.commit("Start")?;
    shop.git(&["switch", "-qc", "side"])?;
    shop.write("b", "1\n")?;
    shop.git(&["mv", "a", "id_rsa"])?;
    shop.commit("Side")?;
    shop.git(&["switch", "-q", "main"])?;
    shop.write("c", "1\n")?;
    shop.commit("Main")?;
    shop.git(&["merge", "-q", "--no-commit", "--no-ff", "side"])?;
    shop.git(&["mv", "conf", ".env"])?;
    shop.commit("Merge")?;
    // What a side moved is found in its own commit.
    let merge = [shop.git(&["rev-parse", "HEAD"])?];
    let report = commits(&shop.root, &merge, &Fine::default(), &false.into())?;
    let found = [
        ".env:2 password or token",
        ".env:1 a file that usually holds a key or password",
    ];
    assert_eq!(
        (rows(&report), report.unread.len()),
        (found.map(str::to_owned).into(), 0)
    );
    Ok(())
}

#[test]
fn a_move_in_a_merge_of_many_is_found_whatever_the_name_or_the_text_says() -> Result<()> {
    let shop = Shop::new()?;
    for name in ["conf", "other"] {
        shop.write(name, format!("PORT=1\nDB_PASSWORD=made-up-{name}\n"))?;
    }
    shop.write("a", "1\n")?;
    shop.commit("Start")?;
    for side in ["one", "two"] {
        shop.git(&["switch", "-qc", side, "main"])?;
        shop.write(side, "1\n")?;
        shop.commit(side)?;
    }
    shop.git(&["switch", "-q", "main"])?;
    shop.git(&["merge", "-q", "--no-commit", "--no-ff", "one", "two"])?;
    shop.git(&["mv", "conf", ".env"])?;
    let odd = if cfg!(unix) {
        "x\ty\n::1 \"ä/.env"
    } else {
        "x ä/.env"
    };
    fs::create_dir(shop.root.join(odd).parent().unwrap())?;
    shop.git(&["mv", "other", odd])?;
    // Such a row in a text is only text.
    let row = "::100644 100644 100644 1111111 2222222 3333333 RR\ta\ta\tb/.env";
    shop.write("a", format!("{row}\n1\n{row}\n{}\n", key("61")))?;
    shop.commit(&format!("Merge\n\n{row}\n{}\n{row}", key("62")))?;
    assert_eq!(
        shop.git(&["log", "-1", "--format=%p"])?.split(' ').count(),
        3
    );
    let odd = visible(odd, &[]);
    let mut found = [
        "message, line 4 GitHub token".to_owned(),
        "a:4 GitHub token".into(),
        ".env:2 password or token".into(),
        ".env:1 a file that usually holds a key or password".into(),
        format!("{odd}:2 password or token"),
        format!("{odd}:1 a file that usually holds a key or password"),
    ];
    let mut rows = shop.found("HEAD~1..HEAD")?;
    found.sort();
    rows.sort();
    assert_eq!(rows, found);
    Ok(())
}

/// The server can have that change already, and nobody added it in the merge.
#[test]
fn a_change_in_a_file_that_the_other_side_moved_is_not_new_in_the_merge() -> Result<()> {
    for (from, to, found) in [
        ("app.yml", "web/app.yml", ""),
        (".env", "web/.env", ""),
        ("a.p12", "b.p12", ""),
        // Nobody looked for a value without quotes under the earlier name.
        ("conf", ".env", ".env:9 password or token"),
    ] {
        let shop = Shop::new()?;
        let lines: String = (1..9).map(|n| format!("{n}\n")).collect();
        shop.write(from, &lines)?;
        shop.commit("Start")?;
        shop.git(&["switch", "-qc", "side"])?;
        fs::create_dir(shop.root.join("web"))?;
        shop.git(&["mv", from, to])?;
        shop.commit("Move")?;
        shop.git(&["switch", "-q", "main"])?;
        shop.write(from, lines + "DB_PASSWORD=Zq7Rk2Wm9Xc4Vb8N\n")?;
        shop.commit("Change")?;
        for (into, other) in [("side", "main"), ("main", "side")] {
            shop.git(&["switch", "-q", into])?;
            shop.git(&["merge", "-q", "--no-ff", "--no-edit", other])?;
            let merge = [shop.git(&["rev-parse", "HEAD"])?];
            let report = commits(&shop.root, &merge, &Fine::default(), &false.into())?;
            assert_eq!(rows(&report).join(", "), found, "{to} in {into}");
            shop.git(&["reset", "-q", "--hard", "HEAD~1"])?;
        }
    }
    Ok(())
}

/// Its text was there before, so the server can have it already.
#[test]
fn a_file_that_moved_and_changed_at_once_has_only_its_new_lines() -> Result<()> {
    const FILE: &str = "a file that usually holds a key or password";
    let shop = Shop::new()?;
    let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
    let old = |n: &str| format!("{lines}DB_PASSWORD=\"Zq7Rk2Wm9Xc4Vb{n}\"\n");
    for name in ["app.yml", "conf"] {
        shop.write(name, old("01"))?;
    }
    shop.write("a.p12", [vec![7; 200], vec![1]].concat())?;
    shop.commit("Start")?;
    shop.git(&["switch", "-qc", "side"])?;
    fs::create_dir(shop.root.join("web"))?;
    shop.git(&["mv", "app.yml", "web/app.yml"])?;
    shop.write("web/app.yml", old("01").replace("line 1\n", "first\n"))?;
    shop.commit("Move and change")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);

    // What the other side of a merge added is not new in it either.
    shop.git(&["switch", "-q", "main"])?;
    shop.write("app.yml", old("01") + &key("71"))?;
    shop.commit("Change")?;
    shop.git(&["merge", "-q", "--no-ff", "--no-edit", "side"])?;
    let merge = [shop.git(&["rev-parse", "HEAD"])?];
    let report = commits(&shop.root, &merge, &Fine::default(), &false.into())?;
    assert_eq!((rows(&report), report.unread), (vec![], vec![]));

    // New lines count, and so does a name that says more than the earlier one.
    shop.git(&["mv", "web/app.yml", "b.yml"])?;
    shop.write("b.yml", old("02") + &key("71"))?;
    shop.git(&["mv", "conf", ".env"])?;
    shop.write(".env", old("01") + "PORT=1\n")?;
    shop.git(&["mv", "a.p12", "b.p12"])?;
    shop.write("b.p12", [vec![7; 200], vec![2]].concat())?;
    shop.commit(&format!("Again\n\n{}", key("72")))?;
    shop.write("last", key("73"))?;
    shop.commit("Last")?;
    let mut found = shop.found("HEAD~2..HEAD")?;
    // The commits stay in order.
    assert_eq!(found.pop().as_deref(), Some("last:1 GitHub token"));
    // A key in several messages is one thing to look at.
    shop.write("last", key("74"))?;
    shop.commit(&format!("Same\n\n{}", key("72")))?;
    assert_eq!(shop.found("HEAD~3..HEAD")?.len(), found.len() + 2);
    found.sort();
    let new = [
        format!(".env:1 {FILE}"),
        ".env:30 password or token".into(),
        format!("b.p12:1 {FILE}"),
        "b.yml:30 password or token".into(),
        "message, line 3 GitHub token".into(),
    ];
    assert_eq!(found, new);
    Ok(())
}

/// Such a merge has files that are neither on the disk nor in the clone.
#[test]
fn a_merge_in_a_clone_with_a_part_of_the_files_is_read() -> Result<()> {
    let shop = Shop::new()?;
    shop.git(&["config", "uploadpack.allowFilter", "true"])?;
    let lines = |name: &str| -> String { (1..30).map(|n| format!("{name} {n}\n")).collect() };
    shop.write("in/a", lines("a"))?;
    shop.write("out/old", lines("old"))?;
    shop.commit("Start")?;
    let above = shop.root.parent().unwrap();
    let from = format!("file://{}", shop.root.display());
    let clone = [
        "clone",
        "-q",
        "--filter=blob:none",
        "--sparse",
        &from,
        "part",
    ];
    fixture_git(above, &clone)?;
    let part = Shop {
        root: above.join("part"),
        ..Shop::new()?
    };
    part.git(&["sparse-checkout", "set", "in"])?;
    part.git(&["switch", "-qc", "topic"])?;
    part.write("in/a", lines("a") + "mine\n")?;
    part.commit("Mine")?;
    shop.git(&["mv", "out/old", "out/new"])?;
    shop.write("out/new", lines("old") + "more\n")?;
    shop.commit("Theirs")?;
    part.git(&["fetch", "-q"])?;
    for file in ["", "in/b"] {
        part.git(&["merge", "-q", "--no-ff", "--no-commit", "origin/main"])?;
        if !file.is_empty() {
            part.write(file, key("74"))?;
        }
        part.git(&["add", "in"])?;
        part.git(&["commit", "-qm", "Merge"])?;
        // Only a find makes Git compare files, and it stays when one is not here.
        let found = if file.is_empty() {
            vec![]
        } else {
            vec!["in/b:1 GitHub token"]
        };
        assert_eq!(part.found("origin/main..HEAD")?, found);
        part.git(&["reset", "-q", "--hard", "HEAD~1"])?;
    }
    Ok(())
}

#[test]
fn a_copy_or_a_file_with_little_of_an_earlier_one_is_new() -> Result<()> {
    let shop = Shop::new()?;
    let lines = |name: &str| -> String { (1..30).map(|n| format!("{name} {n}\n")).collect() };
    let key = key("83");
    for file in ["copied", "gone"] {
        shop.write(file, format!("{}{key}\n", lines(file)))?;
    }
    shop.commit("Start")?;
    shop.write("copied", format!("{}{key}\nmore\n", lines("copied")))?;
    shop.write("copy", format!("{}{key}\nother\n", lines("copied")))?;
    shop.git(&["rm", "-q", "gone"])?;
    shop.write("other", format!("{}{key}\n", lines("other")))?;
    shop.commit("Copy and write")?;
    let found = ["copy:30 GitHub token", "other:30 GitHub token"];
    assert_eq!(shop.found("HEAD~1..HEAD")?, found);
    Ok(())
}

#[test]
fn a_find_stays_when_git_does_not_show_it_beside_the_earlier_file() -> Result<()> {
    let shop = Shop::new()?;
    let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
    shop.commit("Start")?;
    shop.git(&["switch", "-qc", "side"])?;
    shop.write("old", format!("{lines}\0\n"))?;
    shop.commit("Side")?;
    shop.git(&["switch", "-q", "main"])?;
    shop.commit("Main")?;
    shop.git(&["merge", "-q", "--no-ff", "--no-commit", "side"])?;
    shop.git(&["mv", "-f", "old", "new"])?;
    shop.write("new", format!("{lines}{}\n", key("82")))?;
    shop.commit("Merge")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, ["new:30 GitHub token"]);
    Ok(())
}

/// The first name of it says nothing, and the second one is an earlier name too.
#[test]
fn a_file_that_moved_twice_is_read_under_its_last_name() -> Result<()> {
    let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
    for more in ["", "more\n"] {
        let shop = Shop::new()?;
        shop.write("list.txt", lines.clone() + "one\ntwo\n")?;
        shop.commit("Start")?;
        let text = lines.clone() + "DB_PASS=hunter22\n" + &key("81") + "\n";
        for (from, to) in [("list.txt", "app.conf"), ("app.conf", ".env")] {
            let more = if to == ".env" { more } else { "" };
            shop.git(&["mv", from, to])?;
            shop.write(to, text.clone() + more)?;
            shop.commit(to)?;
        }
        let mut found = shop.found("HEAD~2..HEAD")?;
        found.sort();
        let new = [
            ".env:1 a file that usually holds a key or password",
            ".env:30 password or token",
            ".env:31 GitHub token",
            "app.conf:31 GitHub token",
        ];
        assert_eq!(found, new, "{more:?}");
    }
    Ok(())
}

/// Nothing says it in the first name, and in the last commit it only comes back.
#[test]
fn a_password_in_a_file_that_moved_away_and_back_is_found_where_it_came_first() -> Result<()> {
    let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
    let text = lines + "password: Zq7Rk2Wm9Xc4Vb8N\n";
    for back in ["", "more\n"] {
        let shop = Shop::new()?;
        shop.commit("Start")?;
        shop.write("notes.txt", &text)?;
        shop.commit("Notes")?;
        let mut ids = vec![];
        for (from, to) in [
            ("notes.txt", "a.yml"),
            ("a.yml", "b.yml"),
            ("b.yml", "a.yml"),
        ] {
            shop.git(&["mv", from, to])?;
            let more = if ids.len() == 2 { back } else { "" };
            shop.write(to, text.clone() + more)?;
            ids.push(shop.commit(to)?);
        }
        let report = shop.check("HEAD~4..HEAD")?;
        assert_eq!(rows(&report), ["a.yml:30 password or token"], "{back:?}");
        assert_eq!(report.leaks[0].commit, ids[0], "{back:?}");
    }
    Ok(())
}

/// Tools that lay out code put a long value on a line of its own.
#[test]
fn a_new_value_below_the_same_name_is_found() -> Result<()> {
    let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
    let text = |value: &str| {
        format!(
            "{lines}export const sessionSecret: string =\n  \"{value}\";\nh.set(\n  \
             'Authorization',\n  'Bearer {value}');\nconst id =\n  \"{value}x\";\n"
        )
    };
    let shop = Shop::new()?;
    shop.write("a.ts", text("process.env.SECRET"))?;
    shop.commit("Start")?;
    let new = "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0Ya";
    for name in ["a.ts", "b.ts"] {
        fs::remove_file(shop.root.join("a.ts"))?;
        shop.write(name, text(new))?;
        shop.commit("Value")?;
        let found = ["30 password or token", "33 token in a header"];
        let found = found.map(|row| format!("{name}:{row}"));
        // One value is one thing to look at.
        assert_eq!(shop.found("HEAD~1..HEAD")?, found[..1]);
        shop.write(name, text(new).replacen(new, "process.env.SECRET", 1))?;
        shop.git(&["commit", "-qam", "Value", "--amend"])?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, found[1..]);
        shop.git(&["reset", "-q", "--hard", "HEAD~1"])?;
    }
    // Only what is right below the name belongs to it.
    shop.write("a.ts", "token:\n  a,\n  old,\nsecret:\n  old,\n")?;
    shop.commit("Names")?;
    let far = format!("token:\n  a,\n  \"{new}\",\nsecret:\n  // {new}x\n  \"{new}\",\n");
    shop.write("a.ts", far)?;
    shop.commit("Further down")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
    // The name is in another file.
    shop.write("a.ts", "first\nconst token =\n")?;
    shop.commit("Name")?;
    shop.write("a.ts", "other\nconst token =\n")?;
    shop.write("b.ts", format!("\"{new}\"\n"))?;
    shop.commit("Another file")?;
    assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
    Ok(())
}

#[test]
fn a_long_list_ends_and_what_is_no_secret_is_left_out() -> Result<()> {
    let shop = Shop::new()?;
    let all: String = (0..1200).map(|n| key(&format!("{n}\n"))).collect();
    shop.write("a", &all)?;
    shop.commit("Many")?;
    shop.write("b", &all)?;
    shop.commit("More")?;
    let report = shop.check("HEAD")?;
    assert!(report.leaks.len() == scan::MOST && report.more);
    // Nobody has seen the rest, so it counts as seen for the same files only.
    assert!(!report.clone().except(&report).more);
    let mut other = report.clone();
    other.tree = "another".into();
    assert!(other.except(&report).more);
    // They were there before, but a new one can come after so many.
    shop.git(&["mv", "a", "z"])?;
    shop.write("z", format!("{all}more\n"))?;
    shop.commit("Move")?;
    shop.write("last", key("last"))?;
    shop.commit("Last")?;
    let report = shop.check("HEAD~2..HEAD")?;
    assert!(report.leaks.len() == scan::MOST && report.more);
    shop.git(&["reset", "-q", "--hard", "HEAD~3"])?;
    shop.write("c", key("11"))?;
    let head = [shop.commit("One")?];
    let profile = tempfile::tempdir()?;
    let check = || {
        let fine = Fine::load(profile.path());
        commits(&shop.root, &head, &fine, &false.into())
    };
    Fine::add(profile.path(), check()?.leaks[0].id)?;
    assert!(check()?.clear());
    let stopped = commits(&shop.root, &head, &Fine::default(), &true.into());
    assert_eq!(stopped.unwrap_err().to_string(), "Stopped.");
    Ok(())
}

/// Nothing is downloaded, and what is missing is never called checked.
#[test]
fn files_that_a_partial_clone_does_not_have_are_named() -> Result<()> {
    let shop = Shop::new()?;
    shop.git(&["config", "uploadpack.allowFilter", "true"])?;
    shop.write("a", "1\n")?;
    shop.commit("Start")?;
    shop.write("far.txt", key("12"))?;
    let far = shop.commit("Not here")?;
    shop.git(&["rm", "-q", "far.txt"])?;
    shop.commit("Gone")?;
    let above = shop.root.parent().unwrap();
    let from = format!("file://{}", shop.root.display());
    for (filter, name) in [("blob:none", "part"), ("tree:0", "less")] {
        let filter = format!("--filter={filter}");
        fixture_git(above, &["clone", "-q", &filter, &from, name])?;
    }
    let part = Shop {
        root: above.join("part"),
        ..Shop::new()?
    };
    for (key, value) in [
        ("user.name", "Mira"),
        ("user.email", "mira@example.invalid"),
    ] {
        part.git(&["config", key, value])?;
    }
    part.write("b", key("13"))?;
    part.commit("Here")?;
    let report = part.check("HEAD")?;
    assert_eq!(rows(&report), ["b:1 GitHub token"]);
    assert_eq!(
        report.unread[0],
        format!("Commit {}: far.txt is not in this clone.", &far[..7])
    );
    // Without the lists of files nobody can tell.
    let less = Shop {
        root: above.join("less"),
        ..Shop::new()?
    };
    let report = less.check("HEAD")?;
    assert!(report.unread[0].starts_with("Not all of 3 commits could be read."));
    // Git also wants a file that a commit removes.
    assert_eq!(part.check("HEAD")?.unread.len(), 3);
    for (dir, blob) in [
        (&part.root, "HEAD~2:far.txt"),
        (&less.root, "HEAD~1:far.txt"),
    ] {
        let there = std::process::Command::new("git")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .current_dir(dir)
            .args(["cat-file", "-e", blob])
            .output()?;
        assert!(!there.status.success(), "it was downloaded");
    }
    Ok(())
}

/// INITD_CHECK names a repository, and INITD_RANGE what to read of it.
#[test]
#[ignore = "reads a repository of your choice"]
fn chosen_repository() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("INITD_CHECK").context("INITD_CHECK")?);
    let range = std::env::var("INITD_RANGE").unwrap_or("HEAD".into());
    let mut git = history::git(&root)?;
    let ids = process::output(git.args(["rev-list", &range]), 60, 256 * 1024 * 1024)?;
    let ids: Vec<_> = std::str::from_utf8(&ids)?
        .lines()
        .map(str::to_owned)
        .collect();
    let start = Instant::now();
    let report = commits(&root, &ids, &Fine::default(), &false.into())?;
    println!("{} commits in {:?}", ids.len(), start.elapsed());
    for leak in &report.leaks {
        println!("{} {} {}", &leak.commit[..9], leak.place(), leak.kind);
    }
    println!("{} finds, more: {}", report.leaks.len(), report.more);
    println!("{}", report.unread.join("\n"));
    Ok(())
}
