// Runs in every frame before the page's own code and notices when a password is
// entered. WebKit keeps it in a world of its own, where the page cannot reach
// it. It never passes on any text: only whether a password was here.
say => {
    const id = Math.random().toString(36).slice(2);
    const known = new WeakSet(), seen = new WeakSet();
    // A page keeps both for as long as it lives, also while Back can return to it.
    let password = false, field = false;
    const typed = ["password", "text", "email", "tel", "url", "search", "number"];
    const named = /passw|passcode|pwd/i;
    const note = el => {
        if (el.localName === "input" && el.type === "password") {
            known.add(el);
            field = true;
        }
    };
    const secret = el => {
        if (el.localName !== "input" || !typed.includes(el.type)) return false;
        note(el);
        return known.has(el) || named.test([el.name, el.id, el.autocomplete].join(" ")) ||
            !["", "none", undefined].includes(getComputedStyle(el).webkitTextSecurity);
    };
    const found = () => {
        if (!password) {
            password = true;
            say("password " + id);
        }
    };
    const changes = new MutationObserver(list => {
        arm();
        for (const change of list) {
            // Show password turns the field into an ordinary one.
            if (change.oldValue === "password") {
                known.add(change.target);
                field = true;
            }
            for (const el of change.addedNodes) if (el.nodeType === 1) fields(el);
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
        if (el.localName === "input" ? secret(el) && el.value :
            // The event of a closed shadow root names only its host.
            event.isTrusted && el.nodeType === 1 && !el.isContentEditable &&
            !["textarea", "select"].includes(el.localName) && el.ownerDocument.designMode !== "on") found();
    };
    const reach = event => {
        for (const node of event.composedPath()) if (node.nodeType === 11) follow(node);
    };
    const show = event => {
        if (event.persisted) say((password ? "password " : "clean ") + id);
    };
    const hide = () => say("gone " + id);
    // document.open() takes the listeners away. Adding one twice changes nothing.
    const arm = () => {
        for (const kind of ["input", "change"]) window.addEventListener(kind, input, true);
        for (const kind of ["focusin", "click"]) window.addEventListener(kind, reach, true);
        window.addEventListener("pageshow", show, true);
        window.addEventListener("pagehide", hide, true);
    };
    let foreign = false;
    const search = root => {
        for (const el of root.querySelectorAll("*")) {
            if (el.localName === "input") {
                if (secret(el) && el.value) found();
            } else if (el.localName === "iframe" || el.localName === "frame") {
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
    // has or had a field for one, 4 a frame that cannot be searched from here.
    Object.defineProperty(window, "initdWatch", {value: () => {
        arm();
        foreign = false;
        search(document);
        return String((password ? 1 : 0) + (field ? 2 : 0) + (foreign ? 4 : 0));
    }});
    arm();
    follow(document);
    say("clean " + id);
}
