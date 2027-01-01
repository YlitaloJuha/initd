// Called through WebView::execute with JSON arguments, on macOS beside the
// page's own code. The MCP interface never accepts arbitrary JavaScript. initd cuts the text again, after it has hidden
// what an agent should not see. webview/watch.js closes the page to agents
// once a password is entered, before any of this runs.
(expected, request) => {
    try {
        if (location.href !== expected) return {error: "Page changed. Inspect it again."};
        const visible = el => {
            const rect = el.getBoundingClientRect();
            const style = getComputedStyle(el);
            return rect.width && rect.height && style.visibility === "visible" &&
                style.display !== "none" && style.opacity !== "0";
        };
        const blocked = el => el.matches("input") &&
            !["search", "text", "email", "tel", "url"].includes(el.type) ||
            /password|one-time|credit|cc-|cvv|secret|security.code|passcode|otp|card.number/i.test(
                [el.name, el.id, el.autocomplete, el.placeholder, el.getAttribute("aria-label")].join(" "));
        // What the user is asked about: the kind of control, and what the page
        // shows or says for it. A page chooses these words.
        const words = text => {
            const line = (text || "").replace(/\s+/g, " ").trim();
            return line.length > 80 ? line.slice(0, 80) + "…" : line;
        };
        // Where a click leads by itself: the address of a link or of the form
        // that it sends. The page's own code can still do something else.
        const leads = el => {
            // A form can hide its own properties behind the names of its fields.
            const read = (from, name) => Element.prototype.getAttribute.call(from, name);
            const near = el.closest("a,area,button,input,summary,label");
            const at = near?.matches("label") ? near.control : near;
            if (!at) return {to: "", sends: false};
            const full = address => {
                try { return new URL(address, at.baseURI).href; } catch { return address; }
            };
            if (at.matches("a,area")) {
                const address = read(at, "href") ?? read(at, "xlink:href");
                return {to: address === null ? "" : full(address), sends: false};
            }
            const form = at.matches("button,input") && ["submit", "image"].includes(at.type) ? at.form : null;
            if (!form) return {to: "", sends: false};
            const address = read(at, "formaction") || read(form, "action");
            return {to: address ? full(address) : location.href, sends: true};
        };
        const describe = el => {
            const pressed = "input[type=button],input[type=submit],input[type=reset],input[type=image]";
            const kind = el.matches("a[href]") ? "link" :
                el.matches("button,summary,[role=button]," + pressed) ? "button" :
                el.matches("input[type=checkbox],input[type=radio],select,option") ? "choice" :
                el.matches("input,textarea") ? "text field" : "";
            const said = [el.matches("input,textarea,select") ? "" : el.innerText, el.matches(pressed) ? el.value : "",
                el.getAttribute("aria-label"), el.getAttribute("placeholder"), el.title, el.alt,
                ...[...el.labels || []].map(label => label.innerText),
                ...[...el.querySelectorAll("img[alt],svg title")].map(inner => inner.alt || inner.textContent)];
            return {kind, label: [...new Set(said.map(words).filter(Boolean))].slice(0, 4).join(" · "),
                ...leads(el)};
        };
        const locator = el => {
            const parts = [];
            for (let node = el; node && parts.length < 24; node = node.parentElement) {
                if (node.id) {
                    const sel = "#" + CSS.escape(node.id);
                    if (document.querySelectorAll(sel).length === 1) {
                        parts.unshift(sel);
                        break;
                    }
                }
                let index = 1;
                for (let sib = node.previousElementSibling; sib; sib = sib.previousElementSibling) {
                    if (sib.localName === node.localName) index++;
                }
                parts.unshift(CSS.escape(node.localName) + ":nth-of-type(" + index + ")");
            }
            return parts.join(" > ").slice(0, 1024);
        };
        const info = el => ({
            selector: locator(el),
            tag: el.localName,
            label: (el.getAttribute("aria-label") || el.getAttribute("placeholder") ||
                    (el.matches("input,textarea") ? "" : el.innerText) || "").trim().slice(0, 400)
        });
        switch (request.action) {
            case "pick": {
                const el = document.elementFromPoint(request.x * innerWidth, request.y * innerHeight);
                if (!el) return {error:"No element at this location."};
                const r = el.getBoundingClientRect();
                return {selector:locator(el), bounds:[r.left / innerWidth, r.top / innerHeight,
                    r.right / innerWidth, r.bottom / innerHeight]};
            }
            case "inspect": {
                const controls = [];
                const nodes = document.querySelectorAll(
                    'a[href],button,input:not([type="hidden"]),textarea,select,summary,[role="button"],[role="link"]');
                for (const el of nodes) {
                    if (visible(el)) controls.push(info(el));
                    if (controls.length >= 100) break;
                }
                return {title:document.title.slice(0,1000), url:location.origin+location.pathname,
                    text:(document.body?.innerText || "").slice(0,40000), controls};
            }
            case "scroll":
                window.scrollBy({left:request.x,top:request.y,behavior:"instant"});
                return {x:scrollX, y:scrollY};
            case "look":
            // Where a click or a text will go, before the pointer moves there.
            case "aim":
            case "click":
            case "type": {
                const nodes = document.querySelectorAll(request.selector);
                if (nodes.length !== 1) return {error:"Choose a selector matching exactly one element."};
                const el = nodes[0];
                if (!visible(el) || el.matches(":disabled,[aria-disabled=true],input[type=file],input[type=password]"))
                    return {error:"Unavailable or protected control."};
                const now = describe(el);
                if (request.action === "look") {
                    // Only one question is open at a time in a tab.
                    window.initdTarget = el;
                    return now;
                }
                // The page can put something else here while the user reads. An
                // agent that needs no question names the control itself.
                if (!request.free && (window.initdTarget !== el || Object.keys(now).some(key => now[key] !== request.look?.[key])))
                    return {error:"The control changed after the user was asked about it. Inspect the page again."};
                const aims = request.action === "aim";
                const does = aims ? request.then : request.action;
                const inside = (r, x, y) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
                if (request.aimed) {
                    // The page had time while the pointer was on its way. What the
                    // user saw it go to has to be what is used now.
                    const aim = window.initdAim;
                    window.initdAim = null;
                    if (!aim || aim.el !== el || Object.keys(now).some(key => now[key] !== aim.now[key]) ||
                        !inside(el.getBoundingClientRect(), aim.x, aim.y))
                        return {error:"The control changed or moved just before it was used, so nothing was done. Inspect the page again."};
                }
                if (!aims) window.initdTarget = null;
                // One may have come up since watch.js looked. It also sees into shadow roots.
                if (Number(window.initdWatch?.()) & 17 ||
                    [...document.querySelectorAll("input[type=password]")].some(el => el.getClientRects().length))
                    return {error:"Agents cannot click or type beside a password field."};
                const aim = () => {
                    const r = el.getBoundingClientRect();
                    const x = r.left+r.width/2, y = r.top+r.height/2;
                    window.initdAim = {el, now, x, y};
                    // In WebKit these are about what is on show, also when the user has zoomed in.
                    return {label:now.label, at:[x / innerWidth, y / innerHeight]};
                };
                if (does === "click") {
                    if (el.closest("label")?.control?.matches("input[type=file],input[type=password]"))
                        return {error:"Protected control."};
                    el.scrollIntoView({block:"nearest",inline:"nearest",behavior:"instant"});
                    const r = el.getBoundingClientRect();
                    const target = document.elementFromPoint(r.left+r.width/2,r.top+r.height/2);
                    if (!target || !el.contains(target)) return {error:"Control obscured. Inspect the page again."};
                    if (typeof el.click !== "function") return {error:"Select a clickable HTML control."};
                    if (aims) return aim();
                    el.click();
                    return {clicked:true, label:now.label};
                }
                if (!el.matches("input,textarea") || el.readOnly || blocked(el))
                    return {error:"Choose an ordinary editable text field. Enter sensitive data yourself."};
                if (aims) {
                    el.scrollIntoView({block:"nearest",inline:"nearest",behavior:"instant"});
                    return aim();
                }
                el.focus();
                const proto = el.matches("textarea") ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
                Object.getOwnPropertyDescriptor(proto,"value").set.call(el,request.text);
                el.dispatchEvent(new Event("input",{bubbles:true}));
                el.dispatchEvent(new Event("change",{bubbles:true}));
                return {filled:true, label:now.label};
            }
            default: return {error:"Unsupported browser action."};
        }
    } catch (e) {
        return {error:String(e).slice(0,240)};
    }
}
