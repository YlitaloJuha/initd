//! Only a CLI invocation counts. Never interpret a mention in prose or logs
//! as an interaction. Parsing is for display only, never for execution.
use crate::model::Provider;

// These labels also identify the notification in a saved transcript.
pub(crate) const CODEX_OUTPUT: &str = "Codex CLI output";
pub(crate) const STATUS_ONLY: &str =
    "\n\nClaude reported the command status only. No Codex transcript was returned to initd.";

pub(crate) fn invocation(target: Provider, command: &str) -> Option<String> {
    parse(target, command, 0).map(|call| call.request)
}

pub(crate) fn codex_stdout(command: &str) -> Option<String> {
    parse(Provider::Codex, command, 0)?.stdout
}

struct Call {
    request: String,
    stdout: Option<String>,
}

// Shell arguments cannot contain NUL. Keep controls distinct from quoted
// words such as ';' or '>' after shell_words has removed the quotes.
const END: &str = "\0;";
const STDOUT: &str = "\0>";
const OTHER_FD: &str = "\0fd";

fn words(command: &str) -> Option<Vec<String>> {
    if command.contains('\0') {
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
                        let mut remainder = None;
                        for line in body.split_inclusive('\n') {
                            at += line.len();
                            if line.trim_start_matches('\t').trim_end() == end {
                                remainder = Some(&body[at..]);
                                break;
                            }
                        }
                        chars = remainder?.chars();
                    }
                    normalized.push(' ');
                    normalized.push_str(END);
                    normalized.push(' ');
                    continue;
                }
                '>' => {
                    let fd = normalized.rsplit(char::is_whitespace).next()?;
                    let numbered = !fd.is_empty() && fd.bytes().all(|b| b.is_ascii_digit());
                    let stdout = !numbered || fd == "1";
                    if numbered {
                        normalized.truncate(normalized.len() - fd.len());
                    }
                    if chars.as_str().starts_with('>') {
                        chars.next();
                    }
                    let file = stdout && !chars.as_str().starts_with('&');
                    normalized.push(' ');
                    normalized.push_str(if file { STDOUT } else { OTHER_FD });
                    normalized.push(' ');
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
    shell_words::split(&normalized).ok()
}

fn parse(target: Provider, command: &str, depth: u8) -> Option<Call> {
    if depth > 2
        || !command
            .to_ascii_lowercase()
            .contains(&target.name().to_ascii_lowercase())
    {
        return None;
    }
    let tokens = words(command)?;
    for segment in tokens.split(|s| s == END) {
        let Some((program, argv)) = segment.split_first() else {
            continue;
        };
        let exe = program.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
        let exe = exe
            .strip_suffix(".exe")
            .or_else(|| exe.strip_suffix(".cmd"))
            .unwrap_or(&exe);
        if matches!(exe, "sh" | "zsh" | "bash" | "pwsh" | "powershell") {
            if let Some(at) = argv
                .iter()
                .position(|a| matches!(a.to_ascii_lowercase().as_str(), "-lc" | "-c" | "-command"))
                && let Some(nested) = argv.get(at + 1)
                && let Some(call) = parse(target, nested, depth + 1)
            {
                return Some(call);
            }
            continue;
        }
        let prompt = match (target, exe) {
            (Provider::Claude, "claude") => argv
                .iter()
                .position(|s| matches!(s.as_str(), "-p" | "--print")),
            (Provider::Codex, "codex") if argv.first().is_some_and(|s| s == "exec") => Some(0),
            _ => None,
        };
        if let Some(i) = prompt {
            let tail = &argv[i + 1..];
            let stdout = tail
                .windows(2)
                .rev()
                .find(|pair| pair[0] == STDOUT)
                .map(|pair| pair[1].clone());
            return Some(Call {
                request: question(tail).to_owned(),
                stdout,
            });
        }
    }
    None
}

fn question(mut tail: &[String]) -> &str {
    // Unknown options, stdin and redirects stay visible in the command.
    // Avoid guessing which argument contains the user's question.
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
            STDOUT | OTHER_FD => break,
            value if value.starts_with("--") && value.contains('=') => rest,
            value if !value.starts_with(['-', '<', '>', '$', '@']) && question.is_none() => {
                question = Some(value);
                rest
            }
            _ => return "",
        };
    }
    question.unwrap_or_default()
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
        (Codex, "codex exec 'Check totals'>output 2>diagnostics"),
        (Codex, "codex exec 'Check totals' 1>>output"),
        (Codex, "sh -c 'echo ok'; codex exec 'Check totals'"),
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
        "echo ';' codex exec 'not a run'",
        "cat <<EOF\ncodex exec 'not a run'",
        "sh build.sh; echo -c 'codex exec fake'",
        "cat transcript.txt",
        "cat > notes.md <<'EOF'\nclaude -p 'Check totals'\ncodex exec 'Check totals'\nEOF\nls",
    ] {
        assert!(invocation(Claude, command).is_none() && invocation(Codex, command).is_none());
    }
}
