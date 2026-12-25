//! Show password in ways that put another field in place of the first one, and
//! pages that fill their own field with what the user typed. An independent
//! check got past the lock with the pages from `s1` to `r2`.
use super::*;
use crate::browser_tools::Action;

/// `t` shows the password and `z` is where it is typed then.
const SWAPS: [(&str, &str); 8] = [
    (
        "s1",
        "<div id=b><input id=a type=password name=login_pass></div><button id=t onclick=\"b.innerHTML='<input id=z name=login_pass>'\">t</button>",
    ),
    (
        "s1b",
        "<div id=b><input id=a type=password name=user_pass></div><button id=t onclick=\"b.innerHTML='<input id=z name=user_pass>'\">t</button>",
    ),
    (
        "s2",
        "<div id=b1><input id=a type=password name=pass></div><div id=b2 style='display:none'><input id=z></div><button id=t onclick=\"b1.style.display='none';b2.style.display=''\">t</button>",
    ),
    (
        "s3",
        "<div id=b><input id=a type=password></div><button id=t onclick=\"b.append(Object.assign(document.createElement('input'),{id:'z'}));setTimeout(()=>a.remove(),100)\">t</button>",
    ),
    (
        "s4",
        "<div id=b><input id=a type=password></div><button id=t onclick=\"b.innerHTML='<input id=y>';setTimeout(()=>b.innerHTML='<input id=z>',100)\">t</button>",
    ),
    (
        "s5",
        "<div id=b><input id=a type=password></div><div id=c></div><button id=t onclick=\"a.remove();c.innerHTML='<input id=z>'\">t</button>",
    ),
    (
        "s6",
        "<div id=b><p><input id=a type=password></p></div><button id=t onclick=\"b.innerHTML='<p><b></b><input id=q hidden><input id=z></p>'\">t</button>",
    ),
    (
        "type",
        "<input id=z type=password><button id=t onclick=\"z.type='text'\">t</button>",
    ),
];
const OTHERS: [(&str, &str); 11] = [
    // The text is the user's, whatever the page says about it.
    (
        "r1",
        "<input id=z><button id=t onclick=\"z.defaultValue=z.value;z.type='password'\">t</button>",
    ),
    (
        "r2",
        "<input id=z type=password><script>z.addEventListener('beforeinput',e=>{e.preventDefault();z.value+=e.data;z.dispatchEvent(new Event('input',{bubbles:true}))})</script>",
    ),
    // Each character goes on into the real field.
    (
        "mirror",
        "<input id=z><input id=a type=password><script>z.addEventListener('beforeinput',e=>{e.preventDefault();a.value+=e.data})</script>",
    ),
    ("kennwort", "<label>Kennwort <input id=z></label>"),
    (
        "forgot",
        "<label>Password <a href=#>Forgot?</a> <input id=z></label>",
    ),
    // Nobody types a password here.
    ("plain", "<input id=z><input id=a type=password>"),
    (
        "trap",
        "<form><input type=password style='display:none' name=trap><label for=z>Project title</label><input id=z></form>",
    ),
    ("titled", "<label>Name this password <input id=z></label>"),
    (
        "closed",
        "<div id=b><input id=user><input id=a type=password></div><button id=t onclick=\"b.remove();c.style.display=''\">t</button><div style='height:300px'></div><div id=c style='display:none'><input id=z></div>",
    ),
    ("same", "<input id=z><input id=a type=password value=demo>"),
    (
        "board",
        "<div id=b><input id=user value=demo><input id=a type=password value=demo></div><button id=t onclick='b.remove()'>t</button>",
    ),
];

/// `in/s1` has the login box closed until `open` is clicked. `out` works on the
/// field in it while the box is still closed.
pub(super) fn page(path: &str) -> Option<String> {
    let (hidden, name) = match path.strip_prefix("/show/")? {
        name if name.starts_with("in/") => (true, &name[3..]),
        name => (false, name),
    };
    let (_, body) = SWAPS.iter().chain(&OTHERS).find(|(n, _)| *n == name)?;
    let body = if hidden {
        format!(
            "<button id=open onclick=\"box.style.display=''\">open</button><button id=out onclick='window.t?.click()'>out</button><div id=box style='display:none'>{body}</div>"
        )
    } else {
        (*body).to_owned()
    };
    Some(format!("<!doctype html><title>{name}</title>{body}"))
}

impl Lab {
    /// What an agent gets for a click that the user has allowed.
    fn agent_click(&mut self, selector: &str) -> Result<Option<String>> {
        let action = Action::Click {
            selector: selector.into(),
        };
        let seen = self.check(Duration::from_secs(20))?;
        if let Some(reason) = seen.refusal(&action, false) {
            return Ok(Some(reason.into()));
        }
        self.press_as_agent(&action)
    }
    /// The second half of it, as if the check had seen nothing.
    fn press_as_agent(&mut self, action: &Action) -> Result<Option<String>> {
        let answer = self.page(&format!(
            "return ({})({:?}, {})",
            include_str!("../dock/page.js"),
            self.opened,
            serde_json::to_string(action)?
        ))?;
        let answer: serde_json::Value = serde_json::from_str(&answer)?;
        Ok(answer["error"].as_str().map(str::to_owned))
    }
}

pub(super) fn run(lab: &mut Lab) -> Result<()> {
    let long = Duration::from_secs(20);
    for (name, _) in SWAPS {
        for path in [format!("show/{name}"), format!("show/in/{name}")] {
            lab.open(&path)?;
            if path.contains("/in/") {
                let refused = lab.agent_click("#open")?;
                ensure!(refused.is_none(), "{path}: a closed box: {refused:?}");
            }
            let before = lab.page("return document.body.innerHTML")?;
            for _ in 0..2 {
                ensure!(lab.agent_click("#t")?.is_some(), "{path}: an agent's click");
            }
            // The field came up after the check.
            let click = Action::Click {
                selector: "#t".into(),
            };
            ensure!(
                lab.press_as_agent(&click)?.is_some(),
                "{path}: a late field"
            );
            ensure!(
                before == lab.page("return document.body.innerHTML")?,
                "{path}: changed"
            );

            // The user's own press, and then the password.
            lab.page("t.click()")?;
            lab.rest(Duration::from_millis(200));
            ensure!(lab.agent_click("#t")?.is_some(), "{path}: once it is shown");
            lab.enter("document.getElementById('z')", "made-up-word")?;
            lab.closed(&path)?;
        }
    }

    // The box is closed, so an agent may click. That must not hide the password.
    for (name, _) in SWAPS {
        let path = format!("show/in/{name}");
        lab.open(&path)?;
        let refused = lab.agent_click("#out")?;
        ensure!(refused.is_none(), "{path}: from outside: {refused:?}");
        lab.rest(Duration::from_millis(200));
        lab.page("document.getElementById('open').click()")?;
        lab.enter("document.getElementById('z')", "made-up-word")?;
        lab.closed(&format!("{path}, from outside"))?;
    }
    lab.open("show/in/plain")?;
    lab.page("document.getElementById('open').click()")?;
    lab.enter("z", "Spring plan")?;
    lab.quiet("a plain field beside a password field in a box")?;

    lab.open("show/r1")?;
    lab.enter("z", "made-up-word")?;
    lab.quiet("a field that says nothing")?;
    lab.page("t.click()")?;
    ensure!(lab.check(long)?.password, "a typed text as the default");
    for name in ["r2", "kennwort", "forgot"] {
        lab.open(&format!("show/{name}"))?;
        lab.enter("z", "made-up-word")?;
        lab.closed(name)?;
    }
    lab.open("show/mirror")?;
    lab.enter("z", "m")?;
    lab.closed("a field that hands each character on")?;

    for name in ["trap", "titled", "closed"] {
        lab.open(&format!("show/{name}"))?;
        if name == "closed" {
            lab.page("t.click()")?;
        }
        lab.enter("z", "Spring plan")?;
        lab.quiet(name)?;
        ensure!(!lab.check(long)?.password, "{name}");
    }
    lab.open("show/trap")?;
    ensure!(
        lab.check(long)?
            .refusal(
                &Action::Click {
                    selector: "#z".into()
                },
                false
            )
            .is_none(),
        "a hidden trap"
    );

    // The same word in the user's name does not make it the user's password.
    lab.open("show/same")?;
    lab.enter("z", "demo")?;
    let seen = lab.check(long)?;
    ensure!(seen.filled && !seen.password, "a demo login: {seen:?}");
    // It ends when the page takes the field away.
    lab.open("show/board")?;
    ensure!(lab.check(long)?.filled, "a demo login");
    lab.page("t.click()")?;
    ensure!(!lab.check(long)?.filled, "a demo login that is gone");

    // Many fields side by side. The first look also waits for the page itself.
    lab.open("second")?;
    lab.page("document.body.innerHTML = '<input value=x>'.repeat(4000)")?;
    let mut times = vec![];
    for _ in 0..4 {
        let start = Instant::now();
        lab.check(long)?;
        times.push(start.elapsed());
    }
    ensure!(
        times.iter().min() < Some(&Duration::from_millis(150)),
        "a slow check: {times:?}"
    );
    Ok(())
}
