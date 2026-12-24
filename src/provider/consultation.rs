//! Only a CLI invocation counts. Never interpret a mention in prose or logs
//! as an interaction. Parsing is for display only, never for execution.
use crate::model::Provider;

pub(crate) fn invocation(target: Provider, command: &str) -> Option<String> {
    parse(target, command, 0)
}

fn parse(target: Provider, command: &str, depth: u8) -> Option<String> {
    if depth > 2
        || !command
            .to_ascii_lowercase()
            .contains(&target.name().to_ascii_lowercase())
    {
        return None;
    }
    // Keep command boundaries even when the shell omits surrounding spaces.
    // Quoted examples and prompt contents must remain one argument.
    let mut normalized = String::new();
    let mut quote = None;
    let mut heredoc = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && quote != Some('\'') {
            normalized.push(c);
            if let Some(next) = chars.next() {
                // POSIX splitting would consume the separators of an unquoted Windows path.
                if quote.is_none() && next.is_ascii_alphanumeric() {
                    normalized.push('\\');
                }
                normalized.push(next);
            }
            continue;
        }
        if quote == Some(c) {
            quote = None;
        } else if quote.is_none() {
            match c {
                '\'' | '"' => quote = Some(c),
                ';' | '\n' | '|' | '&' => {
                    if c == '\n'
                        && let Some(end) = heredoc.take()
                    {
                        // The body is input. Its lines are not commands or quotes.
                        let body = chars.as_str();
                        let mut at = 0;
                        for line in body.split_inclusive('\n') {
                            at += line.len();
                            if line.trim_start_matches('\t').trim_end() == end {
                                chars = body[at..].chars();
                                break;
                            }
                        }
                    }
                    normalized.push_str(" ; ");
                    continue;
                }
                '<' if !normalized.ends_with('<') => {
                    heredoc = chars
                        .as_str()
                        .strip_prefix('<')
                        .and_then(|s| {
                            s.trim_start_matches(['-', ' ', '\'', '"', '\\'])
                                .split(|c: char| !c.is_alphanumeric() && c != '_')
                                .next()
                        })
                        .filter(|word| !word.is_empty())
                        .or(heredoc);
                }
                _ => {}
            }
        }
        normalized.push(c);
    }
    let words = shell_words::split(&normalized).ok()?;
    let mut args = words.as_slice();
    loop {
        while args.first().is_some_and(|s| s == ";") {
            args = &args[1..];
        }
        let (program, rest) = args.split_first()?;
        let exe = program.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
        let exe = exe
            .strip_suffix(".exe")
            .or_else(|| exe.strip_suffix(".cmd"))
            .unwrap_or(&exe);
        if matches!(exe, "sh" | "zsh" | "bash" | "pwsh" | "powershell") {
            let at = rest.iter().position(|a| {
                matches!(a.to_ascii_lowercase().as_str(), "-lc" | "-c" | "-command")
            })?;
            return parse(target, rest.get(at + 1)?, depth + 1);
        }
        let end = rest.iter().position(|s| s == ";").unwrap_or(rest.len());
        let argv = &rest[..end];
        let prompt = match (target, exe) {
            (Provider::Claude, "claude") => argv
                .iter()
                .position(|s| matches!(s.as_str(), "-p" | "--print")),
            (Provider::Codex, "codex") if argv.first().is_some_and(|s| s == "exec") => Some(0),
            _ => None,
        };
        if let Some(i) = prompt {
            // Unknown options, stdin and redirects stay visible in the command.
            // Avoid guessing which argument contains the user's question.
            let mut tail = &argv[i + 1..];
            let mut question = None;
            while let Some((arg, rest)) = tail.split_first() {
                tail = match arg.as_str() {
                    "--model"
                    | "-m"
                    | "--output-format"
                    | "--effort"
                    | "--sandbox"
                    | "-s"
                    | "--output-last-message"
                    | "-o"
                    | "--cd"
                    | "-C"
                    | "--permission-mode"
                    | "--config"
                    | "-c"
                    | "--tools" => rest.get(1..).unwrap_or_default(),
                    "--json"
                    | "--skip-git-repo-check"
                    | "--ephemeral"
                    | "--full-auto"
                    | "--verbose"
                    | "--no-session-persistence" => rest,
                    "--" if question.is_none() => rest,
                    ">" | "1>" | "2>" | ">>" | "1>>" | "2>>" => break,
                    value if value.starts_with("--") && value.contains('=') => rest,
                    value
                        if !value.starts_with(['-', '<', '>', '$', '@']) && question.is_none() =>
                    {
                        question = Some(value);
                        rest
                    }
                    _ => return Some(String::new()),
                };
            }
            return Some(question.unwrap_or_default().to_owned());
        }
        args = rest.get(end + 1..)?;
    }
}

#[test]
fn cli_calls_require_an_executable_and_a_generation_mode() {
    use Provider::*;
    for (target, command) in [
        (Claude, "/bin/zsh -lc 'claude -p \"Check totals\"'"),
        (
            Claude,
            r#"/bin/zsh -lc "claude -p 'Check totals' --model haiku --output-format json --no-session-persistence --tools \"\"""#,
        ),
        (Claude, "claude.exe --print 'Check totals'"),
        (Claude, r"C:\Tools\claude.exe -p 'Check totals'"),
        (Codex, "codex exec --json 'Check totals' 2>&1; echo done"),
        (
            Codex,
            "codex exec --json 'Check totals' > result.jsonl 2>&1",
        ),
        (Codex, "cd project;codex exec 'Check totals'"),
        (Codex, "cd app && codex exec -m custom 'Check totals'"),
        (Codex, r"codex exec -C my\ project 'Check totals'"),
        (
            Codex,
            "cat > a.md <<EOF\nHi.\nEOF\ncodex exec 'Check totals'\ncat <<EOF\nDone.\nEOF",
        ),
    ] {
        assert_eq!(invocation(target, command).as_deref(), Some("Check totals"));
    }
    assert_eq!(
        invocation(Codex, "codex exec 'Is a=b?'").as_deref(),
        Some("Is a=b?")
    );
    for command in [
        "codex exec --unknown value",
        "codex exec -o answer.md -",
        "codex exec --json - <<'EOF'\nDon't guess the totals.\nEOF",
        "cat > ask.md <<-EOF\n\tDon't guess.\n\tEOF\ncodex exec - < ask.md",
    ] {
        assert_eq!(invocation(Codex, command).as_deref(), Some(""), "{command}");
    }
    for command in [
        "echo 'claude -p yes'",
        "codex --version",
        "cd project; codex",
        "claude auth status",
        "echo codex exec",
        "cat transcript.txt",
        "cat > notes.md <<'EOF'\nclaude -p 'Check totals'\ncodex exec 'Check totals'\nEOF\nls",
    ] {
        assert!(invocation(Claude, command).is_none() && invocation(Codex, command).is_none());
    }
}
