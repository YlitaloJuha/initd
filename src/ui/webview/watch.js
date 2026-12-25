// Runs in every frame before the page's own code and notices when a password is
// entered. WebKit keeps it in a world of its own, where the page cannot reach
// it. It never passes on any text: only whether a password was here.
say => {
    const id = Math.random().toString(36).slice(2);
    // Fields that are or were for a password, and those that took the place of one.
    const known = new WeakSet(), swapped = new WeakSet(), seen = new WeakSet();
    // Which places in a parent had a password field before it was taken away.
    const taken = new WeakMap();
    // The last text the user typed into each ordinary field.
    const typed = new Map();
    // A page keeps these for as long as it lives, also while Back can return to it.
    let password = false, field = false, heard = false;
    let foreign = false, filled = false;
    const kinds = ["password", "text", "email", "tel", "url", "search", "number"];
    const named = /passw|passcode|pwd|salasana|lösenord|adgangskode|wachtwoord|contrase|mot de passe|senha|hasło|пароль|密码|密碼|パスワード|비밀번호/i;
    const about = /passwordless|reset|forgot|recover|policy|rule|hint|strength|length|expir|manager|search|filter|mail$/i;
    const other = /user|mail|login|search|phone|mobile|name|address|code|otp/i;
    const note = el => {
        if (el.localName === "input" && el.type === "password") {
            known.add(el);
            field = true;
        }
    };
    const shown = el => el.getClientRects().length > 0;
    const hints = el => [el.name, el.id, el.placeholder, el.getAttribute("aria-label"),
        ...[...el.labels ?? []].map(label => label.textContent),
        ...(el.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean)
            .map(label => el.getRootNode().getElementById?.(label)?.textContent),
        // Many ordinary fields say "new-password" to keep the browser from filling them.
        el.autocomplete === "new-password" ? "" : el.autocomplete,
    ].map(hint => (hint ?? "").trim()).filter(hint => hint && hint.length <= 80);
    // Show password can also put a plain field in place of the first one, or
    // show one that was there beside it.
    const instead = el => (swapped.has(el) || shown(el) &&
        [...el.parentNode?.children ?? []].some(beside => known.has(beside) && !shown(beside))) &&
        !hints(el).some(hint => other.test(hint));
    const secret = el => {
        if (el.localName !== "input" || !kinds.includes(el.type)) return false;
        note(el);
        if (known.has(el) || !["", "none", undefined].includes(getComputedStyle(el).webkitTextSecurity)) return true;
        return el.type === "text" &&
            (hints(el).some(hint => named.test(hint) && !about.test(hint)) && shown(el) || instead(el));
    };
    const found = () => {
        if (!password) {
            password = true;
            say("password " + id);
        }
    };
    const inputs = nodes => [...nodes].flatMap(el => el.nodeType !== 1 ? [] :
        [el, ...el.querySelectorAll("input")].filter(el => el.localName === "input" && kinds.includes(el.type)));
    const changes = new MutationObserver(list => {
        arm();
        const gone = new Map(), added = new Map();
        const collect = (into, at, nodes) => {
            const more = inputs(nodes);
            if (more.length) into.set(at, [...into.get(at) ?? [], ...more]);
        };
        for (const change of list) {
            // Show password turns the field into an ordinary one.
            if (change.oldValue === "password") {
                known.add(change.target);
                field = true;
            }
            for (const el of change.addedNodes) if (el.nodeType === 1) fields(el);
            collect(gone, change.target, change.removedNodes);
            collect(added, change.target, change.addedNodes);
        }
        for (const [at, old] of gone) {
            const places = old.map(el => known.has(el));
            if (places.includes(true)) taken.set(at, places);
        }
        for (const [at, now] of added) {
            const places = taken.get(at);
            if (!places) continue;
            taken.delete(at);
            now.forEach((el, n) => {
                if (now.length === 1 || now.length === places.length && places[n]) swapped.add(el);
            });
        }
    });
    const fields = root => {
        if (root.localName) note(root);
        for (const el of root.querySelectorAll("input[type=password]")) note(el);
    };
    const follow = root => {
        if (seen.has(root)) return;
        seen.add(root);
        changes.observe(root, {subtree: true, childList: true, attributes: true,
            attributeFilter: ["type"], attributeOldValue: true});
        fields(root);
    };
    const input = event => {
        const el = event.composedPath()[0];
        if (event.isTrusted) heard = true;
        if (el.localName === "input") {
            // Without the user's hand it is the page that fills in its own field.
            if (!event.isTrusted || !el.value) return;
            if (secret(el)) return found();
            if (!kinds.includes(el.type)) return;
            typed.delete(el);
            typed.set(el, el.value);
            if (typed.size > 50) typed.delete(typed.keys().next().value);
        } else if (event.isTrusted && el.nodeType === 1 && !el.isContentEditable &&
            // The event of a closed shadow root names only its host.
            !["textarea", "select"].includes(el.localName) && el.ownerDocument.designMode !== "on") found();
    };
    const reach = event => {
        if (event.isTrusted) heard = true;
        for (const node of event.composedPath()) if (node.nodeType === 11) follow(node);
    };
    // A page can send events of its own. They must not hide a frame.
    const show = event => {
        if (!event.isTrusted) return;
        heard = true;
        if (event.persisted) say((password ? "password " : "clean ") + id);
    };
    const hide = event => { if (event.isTrusted) say("gone " + id); };
    // document.open() takes the listeners away. Adding one twice changes nothing.
    const arm = () => {
        for (const kind of ["input", "change"]) window.addEventListener(kind, input, true);
        for (const kind of ["focusin", "click", "readystatechange"]) window.addEventListener(kind, reach, true);
        window.addEventListener("pageshow", show, true);
        window.addEventListener("pagehide", hide, true);
    };
    const search = root => {
        for (const el of root.querySelectorAll("*")) {
            if (el.localName === "input") {
                if (!el.value || !secret(el)) continue;
                // Nobody typed this: it came with the page, or its code put it there.
                // A page that may run no script sends no events, so there we cannot know.
                if (el.value === el.defaultValue || heard && ![...typed.values()].includes(el.value)) filled = true;
                else found();
            } else if (["iframe", "frame", "object", "embed"].includes(el.localName)) {
                let inside = null;
                try { inside = el.contentDocument; } catch {}
                const box = el.getBoundingClientRect();
                if (inside) search(inside);
                else if (box.width && box.height) foreign = true;
            }
            if (el.shadowRoot) {
                follow(el.shadowRoot);
                search(el.shadowRoot);
            }
        }
    };
    // Asked before an agent may do anything: 1 a password was entered, 2 the page
    // has or had a field for one, 4 a frame that cannot be searched from here,
    // 8 the page itself filled one in.
    Object.defineProperty(window, "initdWatch", {value: () => {
        arm();
        foreign = filled = false;
        search(document);
        return String((password ? 1 : 0) + (field ? 2 : 0) + (foreign ? 4 : 0) + (filled ? 8 : 0));
    }});
    arm();
    follow(document);
    say("clean " + id);
}
