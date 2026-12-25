// Called through ExecuteScript with JSON arguments. The MCP interface never
// accepts arbitrary JavaScript. webview/watch.js closes the page to agents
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
                    (el.matches("input,textarea") ? "" : el.innerText) || "").trim().slice(0, 96)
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
                return {title:document.title.slice(0,256), url:location.origin+location.pathname,
                    text:(document.body?.innerText || "").slice(0,12000), controls};
            }
            case "scroll":
                window.scrollBy({left:request.x,top:request.y,behavior:"instant"});
                return {x:scrollX, y:scrollY};
            case "click":
            case "type": {
                const nodes = document.querySelectorAll(request.selector);
                if (nodes.length !== 1) return {error:"Choose a selector matching exactly one element."};
                const el = nodes[0];
                if (!visible(el) || el.matches(":disabled,[aria-disabled=true],input[type=file],input[type=password]"))
                    return {error:"Unavailable or protected control."};
                if (request.action === "click") {
                    // One may have come up since watch.js looked.
                    if ([...document.querySelectorAll("input[type=password]")].some(el => el.getClientRects().length))
                        return {error:"Agents cannot click beside a password field."};
                    if (el.closest("label")?.control?.matches("input[type=file],input[type=password]"))
                        return {error:"Protected control."};
                    el.scrollIntoView({block:"nearest",inline:"nearest",behavior:"instant"});
                    const r = el.getBoundingClientRect();
                    const target = document.elementFromPoint(r.left+r.width/2,r.top+r.height/2);
                    if (!target || !el.contains(target)) return {error:"Control obscured. Inspect the page again."};
                    if (typeof el.click !== "function") return {error:"Select a clickable HTML control."};
                    el.click();
                    return {clicked:true};
                }
                if (!el.matches("input,textarea") || el.readOnly || blocked(el))
                    return {error:"Choose an ordinary editable text field. Enter sensitive data yourself."};
                el.focus();
                const proto = el.matches("textarea") ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
                Object.getOwnPropertyDescriptor(proto,"value").set.call(el,request.text);
                el.dispatchEvent(new Event("input",{bubbles:true}));
                el.dispatchEvent(new Event("change",{bubbles:true}));
                return {filled:true};
            }
            default: return {error:"Unsupported browser action."};
        }
    } catch (e) {
        return {error:String(e).slice(0,240)};
    }
}
