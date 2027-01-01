//! A request can be withdrawn while the user is reading it. Keep reading
//! provider events and match every reply to the request that created it.
use super::*;
use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{
    Arc, Weak,
    atomic::{AtomicU64, Ordering},
};

#[derive(Debug)]
pub struct Choice {
    pub label: String,
    pub description: String,
    pub selected: bool,
}

#[derive(Debug)]
pub struct Question {
    pub key: String,
    pub text: String,
    pub options: Vec<Choice>,
    pub multiple: bool,
    pub freeform: bool,
    pub other: String,
}

pub type Answers = BTreeMap<String, Vec<String>>;

impl Question {
    pub fn parse(p: Provider, value: &Value) -> Option<Vec<Self>> {
        let questions = value.as_array()?;
        if questions.is_empty() || questions.len() > 16 {
            return None;
        }
        let mut keys = HashSet::new();
        questions
            .iter()
            .map(|question| {
                let text = question["question"].as_str()?;
                let key = match p {
                    Provider::Claude => text,
                    Provider::Codex => question["id"].as_str()?,
                };
                // Keys must round-trip exactly, including whitespace. There
                // is no secret-input field in the ordinary chat composer.
                if key.trim().is_empty()
                    || text.trim().is_empty()
                    || !keys.insert(key)
                    || question["isSecret"] == true
                {
                    return None;
                }
                let choices = &question["options"];
                let choices = if choices.is_null() {
                    &[][..]
                } else {
                    choices.as_array()?.as_slice()
                };
                if choices.len() > 64 {
                    return None;
                }
                let mut labels = HashSet::new();
                let options = choices
                    .iter()
                    .map(|o| {
                        let label = o["label"].as_str()?;
                        if label.trim().is_empty() || !labels.insert(label) {
                            return None;
                        }
                        Some(Choice {
                            label: label.to_owned(),
                            description: o["description"].as_str().unwrap_or("").into(),
                            selected: false,
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(Question {
                    key: key.to_owned(),
                    text: text.to_owned(),
                    multiple: p == Provider::Claude && question["multiSelect"] == true,
                    freeform: options.is_empty()
                        || p == Provider::Claude
                        || question["isOther"] == true,
                    options,
                    other: String::new(),
                })
            })
            .collect()
    }

    pub fn select(&mut self, index: usize) {
        if !self.multiple {
            self.other.clear();
            for o in &mut self.options {
                o.selected = false;
            }
        }
        self.options[index].selected = !self.options[index].selected;
    }

    pub fn answers(&self) -> Option<Vec<String>> {
        let mut answers = vec![];
        if self.freeform && !self.other.trim().is_empty() {
            answers.push(self.other.trim().to_owned());
            if !self.multiple {
                return Some(answers);
            }
        }
        for choice in &self.options {
            if choice.selected {
                answers.push(choice.label.clone());
            }
        }
        (!answers.is_empty()).then_some(answers)
    }
}

#[derive(Debug)]
pub enum Reply {
    Approve,
    ApproveRun,
    ApproveSession,
    Decline,
    DeclineWith(String),
    Answers(Answers),
}

#[derive(Debug)]
pub struct Request {
    pub id: u64,
    pub detail: String,
    // A plan to approve, in Markdown.
    pub plan: Option<String>,
    // What to do instead, where the provider passes that on.
    pub reason: Option<String>,
    pub action: &'static str,
    // What the provider would stop asking about until its process ends.
    pub covers: Option<String>,
    // Whether the answer can count for the session, and what that means.
    pub session: bool,
    pub note: Option<String>,
    // Gone once initd no longer needs the answer.
    pub(super) open: Option<Weak<()>>,
    pub questions: Vec<Question>,
    pub(super) reply: Sender<Reply>,
}

// Whether a person can check all of a text at a glance. escape_debug spells
// out anything that would not show, such as direction marks, as \u{…}.
pub(super) fn readable(text: &str) -> bool {
    text.chars().count() <= 240
        && !text
            .chars()
            .any(|c| c.is_control() || c.escape_debug().len() > 2)
}

/// The text as it is, except that what would not show is spelled out as \u{…}.
pub(crate) fn visible(text: &str, keep: &[char]) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        // escape_debug also spells out accents and vowel signs, which do show.
        let mark = ('\u{300}'..'\u{2000}').contains(&c)
            && !matches!(
                c,
                '\u{34f}' | '\u{61c}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
            );
        // Many emoji end in one of these.
        let emoji = c == '\u{fe0f}' && out.ends_with(|c| c > '\u{2000}' && c != '\u{fe0f}');
        let hidden = c.is_control() || !mark && !emoji && c.escape_debug().len() > 2;
        if hidden && !keep.contains(&c) {
            out.extend(c.escape_debug());
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) struct Asked {
    answer: Receiver<Reply>,
    _open: Arc<()>,
}
impl Asked {
    /// An error once nobody can answer any more, because the turn has ended.
    pub(crate) fn answer(&self) -> Result<Option<Reply>> {
        match self.answer.try_recv() {
            Ok(reply) => Ok(Some(reply)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => bail!("The turn has ended"),
        }
    }
}

/// One counter for every question in the app. An alert compares the numbers of
/// a chat, which can have questions from more than one place.
fn next_id() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl Request {
    /// A question that initd asks itself. It is withdrawn when the second part
    /// is dropped.
    pub(crate) fn from_initd(detail: String, note: String, session: bool) -> (Self, Asked) {
        let (reply, answer) = mpsc::channel();
        let open = Arc::new(());
        let request = Self {
            id: next_id(),
            session,
            note: Some(note),
            open: Some(Arc::downgrade(&open)),
            reply,
            ..Self::approval(detail)
        };
        (
            request,
            Asked {
                answer,
                _open: open,
            },
        )
    }

    pub(crate) fn withdrawn(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| open.strong_count() == 0)
    }

    pub(super) fn approval(detail: String) -> Self {
        Self {
            id: 0,
            detail,
            plan: None,
            reason: None,
            action: "Allow once",
            covers: None,
            session: false,
            note: None,
            open: None,
            questions: vec![],
            reply: mpsc::channel().0,
        }
    }

    #[cfg(test)]
    pub fn questionnaire(questions: Vec<Question>) -> Self {
        Self {
            id: 1,
            action: "Send answers",
            questions,
            ..Self::approval(String::new())
        }
    }

    pub fn answer(&self) -> Option<Reply> {
        if self.questions.is_empty() {
            return Some(Reply::Approve);
        }
        let answers = self
            .questions
            .iter()
            .map(|q| Some((q.key.clone(), q.answers()?)))
            .collect::<Option<Answers>>()?;
        Some(Reply::Answers(answers))
    }

    pub fn respond(self, reply: Reply) {
        let _ = self.reply.send(reply);
    }
}

struct Waiting {
    id: u64,
    native: Value,
    thread: String,
    reply: Receiver<Reply>,
    encode: Box<dyn FnOnce(Reply) -> Value>,
}

pub(super) struct Requests {
    pending: Vec<Waiting>,
    since: Instant,
    timeout: Option<Duration>,
}

impl Default for Requests {
    fn default() -> Self {
        Self {
            pending: vec![],
            since: Instant::now(),
            timeout: Some(Duration::from_secs(60)),
        }
    }
}

impl Requests {
    // The limit is silence while waiting for the model. A long shell
    // command or a person reading an approval has no such deadline.
    pub fn waiting_for_model(&mut self, waiting: bool) {
        self.since = Instant::now();
        self.timeout = waiting.then_some(Duration::from_secs(600));
    }

    pub fn ask(
        &mut self,
        events: &Events,
        key: (&str, &Value),
        mut request: Request,
        encode: impl FnOnce(Reply) -> Value + 'static,
    ) -> Result<()> {
        let (thread, native) = key;
        ensure!(
            native.as_str().is_some_and(|id| !id.trim().is_empty())
                || native.is_i64()
                || native.is_u64(),
            "Missing request ID"
        );
        if self
            .pending
            .iter()
            .any(|q| q.native == *native && q.thread == thread)
        {
            return Ok(());
        }
        ensure!(
            self.pending.len() < 32,
            "Too many pending provider requests"
        );
        let (tx, rx) = mpsc::channel();
        (request.id, request.reply) = (next_id(), tx);
        self.pending.push(Waiting {
            id: request.id,
            native: native.clone(),
            thread: thread.to_owned(),
            reply: rx,
            encode: Box::new(encode),
        });
        events.emit(Signal::Ask(request));
        Ok(())
    }

    pub fn withdraw(&mut self, events: &Events, thread: &str, native: Option<&Value>) {
        self.withdraw_matching(events, |owner, id| {
            owner == thread && native.is_none_or(|v| v == id)
        });
    }

    pub fn withdraw_matching(&mut self, events: &Events, matches: impl Fn(&str, &Value) -> bool) {
        let waiting = self.pending();
        self.pending.retain(|q| {
            if matches(&q.thread, &q.native) {
                events.emit(Signal::Withdraw(q.id));
                false
            } else {
                true
            }
        });
        if waiting && !self.pending() {
            self.since = Instant::now();
        }
    }

    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    fn check_timeout(&mut self, now: Instant) -> Result<()> {
        if !self.pending.is_empty() {
            self.since = now;
        }
        if let Some(timeout) = self.timeout {
            ensure!(
                now.duration_since(self.since) < timeout,
                "No response from the CLI for {} seconds. Check the provider before retrying.",
                timeout.as_secs()
            );
        }
        Ok(())
    }

    // Keep input, provider callbacks and cancellation on the same reader.
    // A background task can be silent until the user sends its next prompt.
    pub fn poll(&mut self, pipe: &mut Pipe, events: &Events) -> Result<Option<Value>> {
        ensure!(!events.stopped(), "Stopped");
        self.check_timeout(Instant::now())?;
        let mut i = 0;
        while i < self.pending.len() {
            let reply = match self.pending[i].reply.try_recv() {
                Ok(reply) => reply,
                Err(TryRecvError::Disconnected) => Reply::Decline,
                Err(TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
            };
            let pending = self.pending.remove(i);
            pipe.send_owned((pending.encode)(reply))?;
        }
        let frame = pipe.poll(Duration::from_millis(50))?;
        if frame.is_none() {
            events.flush();
        }
        Ok(frame)
    }

    #[cfg(all(test, unix))]
    fn next(&mut self, pipe: &mut Pipe, events: &Events) -> Result<Value> {
        loop {
            if let Some(v) = self.poll(pipe, events)? {
                return Ok(v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_and_secret_questions_never_get_a_chat_field() {
        let q = json!({"question":"Where?", "id":" pick "});
        for p in [Provider::Claude, Provider::Codex] {
            for invalid in [
                json!([q, q]),
                json!([{"id":"q","question":"Private","isSecret":true}]),
                json!([{"id":"q","question":"Which?", "options":[{"label":"A"},{"label":"A"}]}]),
                json!([]),
            ] {
                assert!(Question::parse(p, &invalid).is_none());
            }
        }
        let mut free = Question::parse(Provider::Codex, &json!([q]))
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(free.key, " pick ");
        assert!(free.answers().is_none());
        free.other = " somewhere ".into();
        assert_eq!(free.answers().unwrap(), ["somewhere"]);
    }

    #[test]
    fn a_typed_answer_is_only_sent_where_the_provider_takes_one() {
        for (p, other, multiple, typed, then_b) in [
            (Provider::Claude, Value::Null, false, &["C"][..], &["B"][..]),
            (
                Provider::Claude,
                Value::Null,
                true,
                &["C", "A"],
                &["C", "A", "B"],
            ),
            (Provider::Codex, Value::Null, false, &["A"], &["B"]),
            (Provider::Codex, json!(true), false, &["C"], &["B"]),
        ] {
            let ask = json!([{"id":"q","question":"Which?","isOther":other,"multiSelect":multiple,
                "options":[{"label":"A"},{"label":"B"}]}]);
            let mut q = Question::parse(p, &ask).unwrap().pop().unwrap();
            q.select(0);
            q.other = "C".into();
            assert_eq!(q.answers().unwrap(), typed, "{p:?}");
            q.select(1);
            assert_eq!(q.answers().unwrap(), then_b, "{p:?}");
        }
    }

    #[test]
    fn a_text_shows_what_would_be_hidden_and_leaves_the_rest_alone() {
        for plain in ["naïve cafe\u{301} ไม่ใช่ हिन्दी \"C:\\a\" ⚠\u{fe0f} 💬\n", ""]
        {
            assert_eq!(visible(plain, &['\n']), plain);
        }
        for (text, shown) in [
            ("a\tb\rc\u{1b}[2K\0", r"a\tb\rc\u{1b}[2K\0"),
            ("\u{202e}txt.exe\u{200b}", r"\u{202e}txt.exe\u{200b}"),
            // Marks that belong to a letter and still do not show.
            (
                "rm\u{fe0f} -r\u{34f}\u{200c}",
                r"rm\u{fe0f} -r\u{34f}\u{200c}",
            ),
            (
                "⚠\u{fe0f}\u{fe0f}\u{e0041}\u{e0101}",
                "⚠\u{fe0f}\\u{fe0f}\\u{e0041}\\u{e0101}",
            ),
        ] {
            assert_eq!(visible(text, &[]), shown);
        }
    }

    #[test]
    fn silence_deadlines_exclude_tools_and_pending_approvals() -> Result<()> {
        let mut requests = Requests::default();
        let start = requests.since;
        requests.check_timeout(start + Duration::from_secs(59))?;
        assert!(
            requests
                .check_timeout(start + Duration::from_secs(60))
                .is_err()
        );
        requests.waiting_for_model(false);
        requests.check_timeout(start + Duration::from_secs(3600))?;
        requests.waiting_for_model(true);
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| {}, &cancel);
        requests.ask(
            &events,
            ("child", &json!(1)),
            Request::approval("Approval".into()),
            |_| Value::Null,
        )?;
        requests.check_timeout(start + Duration::from_secs(3600))?;
        requests.withdraw(&events, "child", None);
        let resumed = requests.since;
        requests.check_timeout(resumed + Duration::from_secs(599))?;
        assert!(
            requests
                .check_timeout(resumed + Duration::from_secs(600))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn streamed_codex_reasoning_restarts_the_silence_deadline() -> Result<()> {
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| {}, &cancel);
        let mut requests = Requests::default();
        let mut stream = codex::Stream::default();
        stream.root = "root".into();
        let mut send = |method: &str, mut params: Value, requests: &mut Requests| {
            params["threadId"] = json!("root");
            params["turnId"] = json!("turn");
            stream.receive(method, &params, &events, requests)
        };
        send("turn/started", json!({"turn":{"id":"turn"}}), &mut requests)?;
        let item = json!({"item":{"type":"reasoning","id":"think"}});
        send("item/started", item, &mut requests)?;
        for method in [
            "item/reasoning/summaryTextDelta",
            "item/reasoning/textDelta",
        ] {
            // Age the previous timestamp without depending on clock resolution.
            requests.since = Instant::now() - Duration::from_secs(1);
            let deadline = requests.since + Duration::from_secs(600);
            let delta = json!({"itemId":"think","delta":"Comparing"});
            send(method, delta, &mut requests)?;
            requests.check_timeout(deadline).context(method)?;
            // Turning off timeouts would also let us pass the old deadline.
            let resumed = requests.since;
            requests
                .check_timeout(resumed + Duration::from_secs(599))
                .context(method)?;
            assert!(
                requests
                    .check_timeout(resumed + Duration::from_secs(600))
                    .is_err(),
                "{method} must leave a live deadline"
            );
        }
        Ok(())
    }

    #[test]
    fn a_codex_sleep_has_no_silence_deadline() -> Result<()> {
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| {}, &cancel);
        let mut requests = Requests::default();
        let mut stream = codex::Stream::default();
        stream.root = "root".into();
        for (method, outlasts) in [
            ("turn/started", false),
            ("item/started", true),
            ("item/completed", false),
        ] {
            let params = json!({"threadId":"root","turnId":"turn","turn":{"id":"turn"},
                "item":{"type":"sleep","id":"nap","durationMs":1_200_000}});
            stream.receive(method, &params, &events, &mut requests)?;
            let end = requests.since + Duration::from_millis(1_200_000);
            assert_eq!(requests.check_timeout(end).is_ok(), outlasts, "{method}");
        }
        Ok(())
    }

    #[test]
    fn a_finished_agent_neither_lifts_nor_holds_the_silence_deadline() -> Result<()> {
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| {}, &cancel);
        let mut requests = Requests::default();
        let mut stream = codex::Stream::default();
        stream.root = "root".into();
        let command = |id: &str| json!({"type":"commandExecution","id":id,"command":"make"});
        for (thread, method, item, unlimited) in [
            ("root", "turn/started", Value::Null, false),
            ("child", "thread/started", Value::Null, false),
            ("child", "turn/started", Value::Null, false),
            ("root", "item/started", command("build"), true),
            ("child", "item/started", command("left"), true),
            ("child", "turn/completed", Value::Null, true),
            ("root", "item/completed", command("build"), false),
        ] {
            let params = json!({"threadId":thread,"turn":{"id":thread},"item":item,
                "thread":{"id":"child","parentThreadId":"root"}});
            stream.receive(method, &params, &events, &mut requests)?;
            let end = requests.since + Duration::from_secs(600);
            let held = requests.check_timeout(end).is_ok();
            assert_eq!(held, unlimited, "{thread} {method}");
        }
        Ok(())
    }

    #[test]
    fn withdrawals_and_duplicate_ids_are_scoped_to_the_requesting_thread() -> Result<()> {
        let seen = std::cell::RefCell::new(vec![]);
        let collect = |s| seen.borrow_mut().push(s);
        let cancel = AtomicBool::new(false);
        let events = Events::new(&collect, &cancel);
        let mut requests = Requests::default();
        for thread in ["a", "a", "b"] {
            requests.ask(
                &events,
                (thread, &json!(0)),
                Request::approval("Approval".into()),
                |_| Value::Null,
            )?;
        }
        requests.withdraw(&events, "a", Some(&json!("0")));
        assert_eq!(requests.pending.len(), 2);
        requests.withdraw(&events, "a", Some(&json!(0)));
        assert_eq!(requests.pending.len(), 1);
        assert_eq!(requests.pending[0].thread, "b");
        assert!(matches!(
            seen.borrow().as_slice(),
            [Signal::Ask(first), Signal::Ask(second), Signal::Withdraw(id)]
                if first.id == *id && second.id > *id
        ));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn idle_model_times_out_but_tools_and_approvals_do_not() -> Result<()> {
        let mut pipe = Pipe::spawn(&mut process::command(Path::new("/bin/cat")))?;
        let cancel = AtomicBool::new(false);
        let answer = |s| {
            if let Signal::Ask(request) = s {
                request.respond(Reply::Decline);
            }
        };
        let events = Events::new(&answer, &cancel);
        let mut requests = Requests::default();
        requests.waiting_for_model(false);
        assert!(requests.timeout.is_none());
        requests.waiting_for_model(true);
        assert_eq!(requests.timeout, Some(Duration::from_secs(600)));
        requests.timeout = Some(Duration::from_secs(2));
        requests.since = Instant::now() - Duration::from_secs(3);
        assert!(
            requests
                .next(&mut pipe, &events)
                .unwrap_err()
                .to_string()
                .contains("No response")
        );
        requests.ask(
            &events,
            ("root", &json!("a")),
            Request::approval("Approval".into()),
            |r| json!({"declined": matches!(r, Reply::Decline)}),
        )?;
        assert_eq!(requests.next(&mut pipe, &events)?["declined"], true);
        Ok(())
    }
}
