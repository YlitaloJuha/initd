//! The pointer above a real, hidden page: what the page may do while it is on
//! its way, and that neither the page nor the user's mouse meets it.
use super::*;
use crate::ui::webview::Pointer;

/// It writes down everything that a page can hear of.
pub(super) const PAGE: &str = r#"<!doctype html><meta name=viewport content="width=device-width"><title>shop</title>
<style>body { font: 15px -apple-system, sans-serif; margin: 0; background: #fff; color: #222 }
header { background: #f3f4f6; padding: 14px 28px; font-weight: 600 } main { padding: 22px 28px }
label { display: block; margin: 12px 0 5px; color: #555 } input { font: inherit; width: 260px; padding: 7px 9px; border: 1px solid #bbb; border-radius: 6px }
button { font: inherit; margin-top: 18px; padding: 8px 18px; border: 0; border-radius: 6px; background: #2563eb; color: #fff }
#far { margin-top: 1600px }</style>
<header>Made-up shop</header><main><h2>Delivery address</h2>
<form id=form action="/save" onsubmit="event.preventDefault(); clicks++"><label for=name>Name</label><input id=name>
<label for=town>Town</label><input id=town><br><button id=save>Save address</button></form>
<a id=next href="/next">Back to the cart</a><div id=far><button id=low type=button onclick="clicks++">Low</button></div></main>
<script>
let clicks = 0;
const heard = [];
const note = e => heard.push(e.type);
for (const kind of ["mousemove", "mouseover", "mouseout", "mouseenter", "mouseleave", "mousedown", "pointermove", "pointerover",
    "pointerdown", "focus", "blur", "visibilitychange", "resize", "scroll", "wheel", "click"]) {
    window.addEventListener(kind, note, true);
    document.addEventListener(kind, note, true);
}
new MutationObserver(all => heard.push("change " + all.length)).observe(document, {subtree:true, childList:true, attributes:true, characterData:true});
const state = () => JSON.stringify([innerWidth, innerHeight, document.hidden, document.hasFocus(), document.all.length,
    Object.keys(window).length, document.elementFromPoint(150, 270)?.id]);
</script>"#;

const LONG: Duration = Duration::from_secs(20);

fn pointer(at: [f32; 2], ring: Option<f32>) -> Pointer {
    Pointer {
        at,
        ink: [217, 119, 87],
        name: "Claude",
        ring,
    }
}
fn act(action: &str, selector: &str) -> Value {
    let mut act = json!({"selector":selector, "free":true, "text":"made-up"});
    if let Some(then) = action.strip_prefix("aim ") {
        act["action"] = "aim".into();
        act["then"] = then.into();
    } else {
        act["action"] = action.into();
        act["aimed"] = true.into();
    }
    act
}

impl Lab {
    fn picture(&mut self) -> Result<image::RgbaImage> {
        self.serial += 1;
        let id = self.serial;
        self.view.screenshot(id);
        let png = self.wait("a picture", LONG, |e| match e {
            Event::Screenshot(n, png) if *n == id => Some(png.clone()),
            _ => None,
        })?;
        let png = png.map_err(anyhow::Error::msg)?;
        Ok(image::load_from_memory(&png)?.into_rgba8())
    }
    /// The page as the user would see it, without any screen.
    fn seen(&mut self) -> Result<image::RgbaImage> {
        let mut page = self.picture()?;
        let cursor = self.view.cursor.borrow();
        let Some(cursor) = &*cursor else {
            return Ok(page);
        };
        let above = image::load_from_memory(&cursor.png().context("No pointer")?)?;
        let (wide, high) = page.dimensions();
        let above = above.resize_exact(wide, high, image::imageops::FilterType::Triangle);
        image::imageops::overlay(&mut page, &above, 0, 0);
        Ok(page)
    }
}

pub(super) fn run(lab: &mut Lab) -> Result<()> {
    notices_nothing(lab)?;
    on_the_way(lab)?;
    zoomed(lab)?;
    pictures(lab)
}

fn notices_nothing(lab: &mut Lab) -> Result<()> {
    lab.open("aim")?;
    lab.view.view.setHidden(false);
    lab.rest(Duration::from_millis(200));
    // SAFETY: the window is alive and this is the main thread.
    let first = |lab: &Lab| unsafe {
        let first: *mut AnyObject = msg_send![&lab.window, firstResponder];
        first
    };
    let under = |lab: &Lab| {
        let frame = lab.view.view.frame();
        let at = NSPoint::new(
            frame.origin.x + frame.size.width / 2.,
            frame.origin.y + frame.size.height / 2.,
        );
        lab.view.parent.hitTest(at).map(|v| Retained::as_ptr(&v))
    };
    let before = (first(lab), under(lab));
    ensure!(before.1.is_some(), "no page below the mouse");
    let state = lab.page("return state()")?;
    let page = lab.picture()?;
    lab.page("heard.length = 0")?;

    let at = |n: u8| pointer([0.5, f32::from(n) / 10.], (n > 7).then_some(0.5));
    for n in 0..=10 {
        lab.view.cursor(Some(at(n)));
        ensure!((first(lab), under(lab)) == before, "it is in the way");
        lab.rest(Duration::from_millis(20));
    }
    ensure!(lab.picture()? == page, "it is in the agent's picture");
    lab.view.cursor(Some(pointer([0.5; 2], None)));
    ensure!(lab.seen()? != page, "it does not show");
    let frame = lab.view.view.frame();
    {
        let cursor = lab.view.cursor.borrow();
        let pane = cursor.as_ref().context("no pointer")?.pane();
        ensure!(pane.frame() == frame && pane.clipsToBounds());
        // SAFETY: every NSView has this.
        let told: bool = unsafe { msg_send![pane, isAccessibilityHidden] };
        ensure!(told, "VoiceOver finds it");
        let views = lab.view.parent.subviews();
        let place = |v: &NSView| views.iter().position(|other| ptr::eq(&*other, v));
        ensure!(place(pane) > place(&lab.view.view), "it is below the page");
    }
    let count = lab.view.parent.subviews().len();
    lab.view.cursor(None);
    ensure!(lab.view.parent.subviews().len() == count - 1, "it stays");
    // A page that is hidden has none.
    lab.view.view.setHidden(true);
    lab.view.cursor(Some(at(5)));
    ensure!(lab.view.parent.subviews().len() == count - 1, "hidden");
    lab.view.view.setHidden(false);
    ensure!(lab.page("return heard.join()")? == "\"\"", "the page heard");
    ensure!(lab.page("return state()")? == state, "the page knows");
    Ok(())
}

/// What a page can do while the pointer is on its way.
fn on_the_way(lab: &mut Lab) -> Result<()> {
    let cover = "document.body.insertAdjacentHTML('beforeend', '<div style=\"position:fixed;inset:0;z-index:9\">Pay</div>')";
    for (action, selector, change) in [
        ("click", "#save", "save.textContent = 'Delete everything'"),
        ("click", "#save", "save.outerHTML = save.outerHTML"),
        ("click", "#save", "form.setAttribute('action', '/delete')"),
        ("click", "#save", "form.style.marginLeft = '300px'"),
        ("click", "#save", "form.style.marginTop = '90px'"),
        ("click", "#save", cover),
        ("click", "#save", "save.disabled = true"),
        ("click", "#save", "save.style.display = 'none'"),
        ("click", "#save", "save.remove()"),
        (
            "click",
            "#save",
            "form.insertAdjacentHTML('beforeend', '<input type=password>')",
        ),
        (
            "click",
            "#save",
            "save.id = ''; next.outerHTML = '<button id=save>Save address</button>'",
        ),
        ("click", "#next", "next.href = '/elsewhere'"),
        ("click", "#low", "scrollTo(0, 0)"),
        ("type", "#name", "name.outerHTML = name.outerHTML"),
        (
            "type",
            "#name",
            "document.querySelector('label').textContent = 'Card'",
        ),
        ("type", "#name", "form.style.marginTop = '90px'"),
        (
            "type",
            "#name",
            "document.getElementById('name').readOnly = true",
        ),
        (
            "type",
            "#name",
            "form.insertAdjacentHTML('beforeend', '<input type=password>')",
        ),
    ] {
        lab.open("aim")?;
        let change = change.replace(
            "name.outerHTML",
            "document.getElementById('name').outerHTML",
        );
        let aim = lab.action(&act(&format!("aim {action}"), selector))?;
        ensure!(aim["at"].is_array(), "{selector}: {aim}");
        let untouched = "return clicks + document.getElementById('name').value";
        ensure!(lab.page(untouched)? == "\"0\"", "the aim did something");
        lab.page(&change)?;
        let answer = lab.action(&act(action, selector))?;
        ensure!(answer["error"].is_string(), "{change}: {answer}");
        ensure!(lab.page(untouched)? == "\"0\"", "{change}: it was used");
        // A second try without another aim does not work either.
        let answer = lab.action(&act(action, selector))?;
        ensure!(answer["error"].is_string(), "{change}: {answer}");
    }

    lab.open("aim")?;
    for (action, selector) in [("click", "#save"), ("type", "#name"), ("click", "#low")] {
        let aim = lab.action(&act(&format!("aim {action}"), selector))?;
        let place = lab.page(&format!(
            "const r = document.querySelector('{selector}').getBoundingClientRect(); \
             return [(r.left + r.width / 2) / innerWidth, (r.top + r.height / 2) / innerHeight]"
        ))?;
        ensure!(
            aim["at"] == serde_json::from_str::<Value>(&place)?,
            "{aim} {place}"
        );
        ensure!(
            lab.page("return typeof initdAim + typeof initdTarget")? == "\"undefinedundefined\"",
            "the page sees the aim"
        );
        // Something that belongs to the page goes on meanwhile.
        lab.page("document.title += '.'; document.getElementById('town').value += 'x'")?;
        let answer = lab.action(&act(action, selector))?;
        ensure!(
            answer["clicked"] == true || answer["filled"] == true,
            "{selector}: {answer}"
        );
    }
    let done = lab.page("return clicks + document.getElementById('name').value")?;
    ensure!(done == "\"2made-up\"", "{done}");

    // The next page knows nothing of the aim on the one before.
    lab.action(&act("aim click", "#save"))?;
    lab.open("aim?again")?;
    let answer = lab.action(&act("click", "#save"))?;
    ensure!(answer["error"].is_string() && lab.page("return clicks")? == "0");
    Ok(())
}

/// The user may have zoomed in with two fingers.
fn zoomed(lab: &mut Lab) -> Result<()> {
    lab.open("aim")?;
    let plain = lab.action(&act("aim type", "#name"))?;
    // SAFETY: the view is alive and this is the main thread.
    let zoom = |lab: &Lab, by| unsafe {
        let view = &lab.view.view;
        view.setMagnification_centeredAtPoint(by, NSPoint::new(0., 0.));
    };
    zoom(lab, 2.);
    lab.rest(Duration::from_millis(400));
    let near = lab.action(&act("aim type", "#name"))?;
    // The control may have been scrolled into view, so the page moved too.
    let now = "const v = visualViewport; return [v.scale, v.pageLeft / 600, v.pageTop / 500]";
    let now: Value = serde_json::from_str(&lab.page(now)?)?;
    ensure!(now[0] == 2, "no zoom: {now}");
    for n in 0..2 {
        let part = |from: &Value| from.as_f64().context("no place");
        let expected = 2. * (part(&plain["at"][n])? - part(&now[n + 1])?);
        let near = part(&near["at"][n])?;
        ensure!((expected - near).abs() < 0.01, "{n}: {expected} {near}");
    }
    zoom(lab, 1.);
    lab.rest(Duration::from_millis(200));
    Ok(())
}

/// Pictures for people to look at: `INITD_SHOTS=pointer:900x500`.
fn pictures(lab: &mut Lab) -> Result<()> {
    let Ok(shots) = std::env::var("INITD_SHOTS") else {
        return Ok(());
    };
    let Some((wide, high)) = shots
        .strip_prefix("pointer:")
        .and_then(|size| size.split_once('x'))
    else {
        return Ok(());
    };
    let before = lab.view.view.frame();
    let size = NSSize::new(wide.parse()?, high.parse()?);
    lab.view
        .view
        .setFrame(NSRect::new(NSPoint::new(0., 0.), size));
    std::fs::create_dir_all("build")?;
    let claude = pointer([0.; 2], None);
    let codex = |light: bool| Pointer {
        ink: if light { [28; 3] } else { [236; 3] },
        name: "Codex",
        ..claude
    };
    lab.open("aim")?;
    lab.page("document.getElementById('name').value = 'Ada Example'")?;
    let place = |lab: &mut Lab, action: &str, selector: &str| -> Result<[f32; 2]> {
        let aim = lab.action(&act(&format!("aim {action}"), selector))?;
        let part = |n: usize| aim["at"][n].as_f64().map(|n| n as f32);
        part(0)
            .zip(part(1))
            .map(<[f32; 2]>::from)
            .context("no place")
    };
    let field = place(lab, "type", "#town")?;
    let save = place(lab, "click", "#save")?;
    let way = [0, 1].map(|n| field[n] + (save[n] - field[n]) * 0.6);
    lab.seen()?.save("build/pointer-plain.png")?;
    for (name, look, at, ring) in [
        ("before", claude, field, None),
        ("on-the-way", claude, way, None),
        ("during", claude, save, Some(0.5)),
        ("after", claude, save, None),
        ("codex-dark", codex(false), field, None),
        ("codex-light", codex(true), field, None),
        ("edge", claude, [0.99, 0.5], None),
    ] {
        lab.view.cursor(Some(Pointer { at, ring, ..look }));
        lab.seen()?.save(format!("build/pointer-{name}.png"))?;
    }
    lab.view.cursor(None);
    lab.view.view.setFrame(before);
    Ok(())
}
