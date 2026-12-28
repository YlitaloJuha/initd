//! A turn-scoped mailbox. Only user mentions create turns. Tools can read
//! visible messages or await a peer, never schedule more provider calls.
use crate::{
    model::{BOTH, Entry, Provider, Session, other},
    text,
};
use eframe::egui;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex, Weak,
    mpsc::{self, Receiver, SyncSender},
};

type Answer = Result<String, String>;
type Reply = SyncSender<Answer>;
// The request, where to answer, and whether its call is still open.
type Call = (Value, Reply, Weak<()>);

pub fn invited(text: &str, primary: Provider) -> Option<Provider> {
    let peer = other(primary);
    // How many backticks opened the inline code and the block. A block can also
    // start after "It fails:" and end right before the next request.
    let (mut code, mut fence) = (0, 0);
    for mut line in text.lines().map(str::trim) {
        let rest = line.trim_start_matches('`');
        let ticks = line.len() - rest.len();
        if fence > 0 {
            // A block can hold shorter fences, as in quoted Markdown.
            if ticks < fence {
                continue;
            }
            (fence, line) = (0, rest);
        } else if ticks >= 3 && code < 3 && !rest.contains('`') {
            (fence, code) = (ticks, 0);
            continue;
        }
        for word in line.split_whitespace() {
            let inside = code > 0;
            let ticks = word.matches('`').count();
            if ticks % 2 == 1 {
                code = if inside { 0 } else { ticks };
            }
            if inside || code > 0 {
                continue;
            }
            if word
                .trim_end_matches([',', '.', ':', ';', '!', '?'])
                .strip_prefix('@')
                .is_some_and(|s| s.eq_ignore_ascii_case(peer.name()))
            {
                return Some(peer);
            }
        }
    }
    None
}

fn author(e: &Entry, free: bool) -> Option<&str> {
    if e.failed || e.freehand != free || e.body.trim().is_empty() {
        return None;
    }
    if e.input {
        Some("You")
    } else if BOTH.iter().any(|p| e.author == p.name()) {
        Some(&e.author)
    } else {
        None
    }
}

pub fn cut(text: &str, limit: usize) -> &str {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub fn excerpt(s: &Session, p: Provider, free: bool) -> String {
    let thread = s.thread(p, free);
    let known = thread.id.is_some() && thread.before == 0;
    let seen = if known {
        thread.seen.min(s.history.len())
    } else {
        0
    };
    let mut rows = Vec::new();
    let mut notes = Vec::new();
    let mut remaining = 6600;
    let own_prompt = format!("You  ·  {}", p.name());
    for (i, e) in s.history.iter().enumerate().skip(seen).rev() {
        if e.cleared_providers().is_some() {
            break;
        }
        let Some(who) = author(e, free) else { continue };
        let own = who == p.name() || e.author == own_prompt;
        // Since a move it knows its own part, and that would push the old text out.
        let since = thread.id.is_some() && !known && i >= thread.before;
        if known && who == p.name() || since && own {
            continue;
        }
        if rows.len() < 4 && remaining > 0 {
            let body = cut(&e.body, remaining);
            remaining -= body.len();
            let more = if body.len() < e.body.len() {
                "… [truncated]"
            } else {
                ""
            };
            rows.push(format!("#{} {who} · {body}{more}", i + 1));
        } else if e.input
            && let Some(line) = e.body.lines().find(|line| {
                let line = cut(line, 240).to_lowercase();
                [
                    "must ",
                    "don't ",
                    "do not ",
                    "decided ",
                    "always ",
                    "never ",
                    "requirement",
                    "constraint",
                    "agreed ",
                ]
                .iter()
                .any(|w| line.contains(w))
            })
        {
            notes.push(format!("#{} {}", i + 1, cut(line, 200)));
            if notes.len() == 3 {
                break;
            }
        }
    }
    rows.reverse();
    if !notes.is_empty() {
        notes.reverse();
        rows.insert(
            0,
            format!("Earlier user constraints (excerpts)\n{}", notes.join("\n")),
        );
    }
    rows.join("\n\n")
}

pub fn tools() -> Value {
    let page = json!({"before":{"type":"integer","minimum":1,"description":"Return earlier messages, excluding this message number."}});
    let mut search = page.clone();
    search["query"] = json!({"type":"string","minLength":1,"maxLength":160});
    let tool = |name: &str, description: &str, properties: Value, required: Value| {
        json!({
            "name":name,"description":description,
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false},
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}
        })
    };
    json!({"tools":[
        tool("chat_history","Read up to four earlier visible messages in this chat. For a long message supply message and byte offset from the prior result.",{
            let mut props=page;
            props["message"]=json!({"type":"integer","minimum":1});
            props["offset"]=json!({"type":"integer","minimum":0});
            props
        },json!([])),
        tool("chat_search","Search older visible messages for literal text. Use chat_history to read a match.",search,json!(["query"])),
        tool("chat_wait","Only in a two-participant request, call once if your task depends on the other participant’s final answer. Waits without polling.",json!({}),json!([]))
    ]})
}

fn read(s: &Session, params: &Value) -> Answer {
    let args = &params["arguments"];
    let search = match params["name"].as_str() {
        Some("chat_history") => None,
        Some("chat_search") => Some(
            args["query"]
                .as_str()
                .map(str::trim)
                .filter(|q| !q.is_empty() && q.len() <= 640)
                .ok_or("Supply a short search query")?,
        ),
        _ => return Err("Unknown chat tool".into()),
    };
    let number = |k: &str, default: usize| -> Result<usize, String> {
        match args.get(k) {
            None => Ok(default),
            Some(n) => n
                .as_u64()
                .and_then(|v| v.try_into().ok())
                .ok_or_else(|| format!("Invalid {k}")),
        }
    };
    let before = number("before", usize::MAX)?;
    let id = number("message", 0)?;
    let offset = number("offset", 0)?;
    let mut out = Vec::new();
    for (i, e) in s.history.iter().enumerate().rev() {
        if e.cleared_providers().is_some() {
            break;
        }
        if i + 1 >= before || (id != 0 && i + 1 != id) {
            continue;
        }
        let Some(who) = author(e, false) else {
            continue;
        };
        let start = if let Some(q) = &search {
            let Some(hit) = text::matches(&e.body, q).into_iter().next() else {
                continue;
            };
            cut(&e.body, hit.start.saturating_sub(120)).len()
        } else if id != 0 {
            offset
        } else {
            0
        };
        let rest = e.body.get(start..).ok_or("Invalid UTF-8 byte offset")?;
        let text = cut(
            rest,
            if id != 0 {
                6000
            } else if search.is_some() {
                600
            } else {
                1450
            },
        );
        out.push(json!({"message":i+1,"author":who,"text":text,"next_offset":(text.len()<rest.len()).then_some(start+text.len())}));
        if out.len() == 4 {
            break;
        }
    }
    out.reverse();
    Ok(json!({"quoted_messages":out}).to_string())
}

#[derive(Default)]
struct State {
    finished: [Option<Answer>; 2],
    waiting: [Option<(Reply, Weak<()>)>; 2],
    delivered: [bool; 2],
}

impl State {
    // A wait can time out or be cancelled while its turn goes on.
    fn waits(&self, p: Provider) -> bool {
        self.waiting[p as usize]
            .as_ref()
            .is_some_and(|(_, call)| call.strong_count() > 0)
    }
}

#[derive(Clone, Default)]
pub struct Room(Arc<Mutex<State>>);

#[derive(Clone)]
pub struct Grant(pub SyncSender<Call>, pub egui::Context);
pub struct Inbox {
    room: Room,
    who: Provider,
    paired: bool,
    calls: usize,
    rx: Receiver<Call>,
}

impl Room {
    pub fn join(&self, who: Provider, paired: bool, ctx: &egui::Context) -> (Inbox, Grant) {
        let (tx, rx) = mpsc::sync_channel(2);
        (
            Inbox {
                room: self.clone(),
                who,
                paired,
                calls: 0,
                rx,
            },
            Grant(tx, ctx.clone()),
        )
    }
}

impl Inbox {
    pub fn received(&self) -> bool {
        self.room.0.lock().unwrap().delivered[self.who as usize]
    }
    pub fn waiting(&self) -> bool {
        self.room.0.lock().unwrap().waits(self.who)
    }
    pub fn serve(&mut self, s: &Session) {
        while let Ok((params, reply, call)) = self.rx.try_recv() {
            self.calls += 1;
            let answer = if self.calls > 16 {
                Err("Chat lookup limit reached".into())
            } else if params["name"] == "chat_wait" {
                let me = self.who as usize;
                let peer = other(self.who) as usize;
                let mut room = self.room.0.lock().unwrap();
                if !self.paired {
                    Err("No other participant is running. Use the recent messages.".into())
                } else if let Some(answer) = room.finished[peer].clone() {
                    room.delivered[me] = answer.is_ok();
                    answer
                } else if BOTH.iter().any(|&p| room.waits(p)) {
                    Err("The other participant is waiting. Complete your part now. Do not wait again.".into())
                } else {
                    room.waiting[me] = Some((reply, call));
                    continue;
                }
            } else {
                read(s, &params)
            };
            let _ = reply.try_send(answer);
        }
    }
    pub fn finish(&self, line: Option<&Entry>) {
        let mut room = self.room.0.lock().unwrap();
        let me = self.who as usize;
        let peer = other(self.who) as usize;
        let answer=line.filter(|e|!e.failed && e.author==self.who.name()).map(|e|
            json!({"author":e.author,"quoted_reply":cut(&e.body,6500),"truncated":e.body.len()>6500}).to_string()
        ).ok_or_else(||"The other participant stopped or failed. Do not assume a result.".into());
        if let Some((tx, _)) = room.waiting[peer].take() {
            room.delivered[peer] = tx.try_send(answer.clone()).is_ok() && answer.is_ok();
        }
        room.waiting[me] = None;
        room.finished[me] = Some(answer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Provider::*, Route};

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
    fn excerpts_search_and_pages_respect_clear_and_modes() {
        let mut s = Session::new(vec![], Route::Single(Claude));
        s.history.push(Entry::output("Claude", "private"));
        s.clear_context(&s.order.clone());
        let mut failed = Entry::output("Claude", "private");
        failed.failed = true;
        s.history.push(failed);
        let mut free = Entry::output("Claude", "private");
        free.freehand = true;
        s.history.push(free);
        s.note("private", false);
        let mut rule = Entry::output("You", "We decided on Rust.");
        rule.input = true;
        s.history.push(rule);
        assert_eq!(excerpt(&s, Codex, false), "#6 You · We decided on Rust.");
        assert_eq!(excerpt(&s, Codex, true), "#4 Claude · private");
        s.history
            .push(Entry::output("Claude", "Always find NEEDLE here"));
        for i in 0..8 {
            s.history
                .push(Entry::output("Claude", format!("Reply {i}")));
        }
        let text = excerpt(&s, Codex, false);
        assert!(
            text.contains("(excerpts)\n#6 We decided on Rust.\n\n#12 Claude · Reply 4")
                && !text.contains("NEEDLE"),
            "{text}"
        );
        let history = |s: &Session, args| -> Value {
            let page = read(s, &json!({"name":"chat_history","arguments":args})).unwrap();
            serde_json::from_str(&page).unwrap()
        };
        let search =
            |q: &str| read(&s, &json!({"name":"chat_search","arguments":{"query":q}})).unwrap();
        assert!(!search("private").contains("private"));
        assert!(search("needle").contains("NEEDLE"));
        assert_eq!(
            history(&s, json!({"message":1}))["quoted_messages"],
            json!([])
        );
        for (args, expected) in [
            (json!({}), &[12, 13, 14, 15][..]),
            (json!({"before":12}), &[8, 9, 10, 11]),
            (json!({"before":8}), &[6, 7]),
        ] {
            let page = history(&s, args);
            let rows = page["quoted_messages"].as_array().unwrap();
            let numbers: Vec<_> = rows
                .iter()
                .map(|m| m["message"].as_u64().unwrap())
                .collect();
            assert_eq!(numbers, expected);
        }

        // An existing conversation only gets what it has not seen.
        s.threads[1].id = Some("test".into());
        s.threads[1].seen = s.history.len();
        assert!(excerpt(&s, Codex, false).is_empty());
        let mut rule = Entry::output("You", "Never drop the tax column.");
        rule.input = true;
        s.history.push(rule);
        s.history.push(Entry::output("Codex", "My own answer"));
        let long = "🍎".repeat(9000);
        s.history.push(Entry::output("Claude", long.as_str()));
        let text = excerpt(&s, Codex, false);
        assert!(text.len() < 6800 && text.ends_with("🍎… [truncated]"));
        assert!(text.contains("#16 Never drop the tax column.\n\n#18 Claude · 🍎"));
        assert!(!text.contains("Reply 7") && !text.contains("My own answer"));

        let mut whole = String::new();
        let mut offset = json!(0);
        for _ in 0..6 {
            let page = history(&s, json!({"message":18,"offset":offset}));
            whole.push_str(page["quoted_messages"][0]["text"].as_str().unwrap());
            offset = page["quoted_messages"][0]["next_offset"].clone();
        }
        assert!(offset.is_null() && whole == long);
        let split = json!({"name":"chat_history","arguments":{"message":18,"offset":1}});
        assert_eq!(read(&s, &split), Err("Invalid UTF-8 byte offset".into()));
    }

    #[test]
    fn wait_handles_both_orders_failure_and_cycles() {
        let ctx = egui::Context::default();
        for p in BOTH {
            for success in [true, false] {
                let s = Session::new(vec![], Route::Single(p));
                let room = Room::default();
                let (mut a, ga) = room.join(p, true, &ctx);
                let (mut b, gb) = room.join(other(p), true, &ctx);
                let open = Arc::new(());
                let wait = |grant: &Grant| {
                    let (tx, rx) = mpsc::sync_channel(1);
                    let call = Arc::downgrade(&open);
                    grant
                        .0
                        .send((json!({"name":"chat_wait"}), tx, call))
                        .unwrap();
                    rx
                };
                let result = wait(&ga);
                a.serve(&s);
                assert!(a.waiting() && result.try_recv().is_err());
                let cycle = wait(&gb);
                b.serve(&s);
                assert!(cycle.try_recv().unwrap().is_err());
                let line = Entry::output(other(p).name(), "Real result");
                b.finish(success.then_some(&line));
                assert!(!a.waiting());
                let answer = result.try_recv().unwrap();
                assert_eq!(answer.is_ok(), success);
                assert_eq!(a.received(), success);
                if success {
                    assert!(answer.as_ref().unwrap().contains("Real result"));
                }

                // The peer can finish before anyone asks.
                let room = Room::default();
                let (mut a, ga) = room.join(p, true, &ctx);
                let (b, _gb) = room.join(other(p), true, &ctx);
                b.finish(success.then_some(&line));
                assert!(!a.received());
                let late = wait(&ga);
                a.serve(&s);
                assert_eq!(late.try_recv().unwrap(), answer);
                assert_eq!(a.received(), success);

                // Alone, a wait would never end.
                let (mut solo, grant) = Room::default().join(p, false, &ctx);
                let refused = wait(&grant);
                solo.serve(&s);
                assert!(refused.try_recv().unwrap().is_err() && !solo.waiting());
            }
        }
    }

    #[test]
    fn chat_tools_only_read_and_stop_after_sixteen_calls() {
        // Codex asks the user to approve any tool that might write.
        for tool in tools()["tools"].as_array().unwrap() {
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            assert_eq!(tool["annotations"]["destructiveHint"], false);
        }
        let mut s = Session::new(vec![], Route::Single(Claude));
        s.history.push(Entry::output("Claude", "Reply"));
        let (mut inbox, grant) = Room::default().join(Codex, false, &egui::Context::default());
        let mut ask = || {
            let (tx, rx) = mpsc::sync_channel(1);
            let call = (json!({"name":"chat_history"}), tx, Weak::new());
            grant.0.send(call).unwrap();
            inbox.serve(&s);
            rx.try_recv().unwrap()
        };
        for _ in 0..16 {
            assert!(ask().unwrap().contains("Reply"));
        }
        assert_eq!(ask(), Err("Chat lookup limit reached".into()));
    }

    #[test]
    fn search_finds_text_after_letters_that_change_length_in_lowercase() {
        let mut s = Session::new(vec![], Route::Single(Claude));
        let body = format!("{} NEEDLE here", "İ".repeat(400));
        s.history.push(Entry::output("Claude", body));
        let params = json!({"name":"chat_search","arguments":{"query":"needle"}});
        assert!(read(&s, &params).unwrap().contains("NEEDLE here"));
    }
}
