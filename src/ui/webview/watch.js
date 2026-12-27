// Runs in every frame before the page's own code and notices when a password is
// entered. WebKit keeps it in a world of its own, where the page cannot reach
// it. It never passes on any text: only whether a password was here.
say => {
    const id = Math.random().toString(36).slice(2);
    // Fields that are or were for a password.
    const known = new WeakSet(), held = new Set(), seen = new WeakSet();
    // What such a field held when the page brought it, unless the user typed it before.
    const came = new WeakMap();
    // Where each password field was last on show, and the ordinary fields beside it.
    const places = new Map(), usual = new WeakSet();
    // What hides a password field that is not on show yet, such as a login box,
    // and the words of that field.
    const boxes = new Map();
    // The names of password fields. A plain field that takes one over is no other.
    const names = new Set();
    // The last text the user typed into each ordinary field.
    const typed = new Map();
    // A page keeps these for as long as it lives, also while Back can return to it.
    let password = false, field = false, heard = false;
    let foreign = false, filled = false, shownOnce = false, login = false;
    const kinds = ["password", "text", "email", "tel", "url", "search", "number"];
    const named = /^pass$|passw|passcode|pwd|kennwort|passord|salasana|lösenord|adgangskode|wachtwoord|contrase|mot de passe|senha|hasło|пароль|密码|密碼|パスワード|비밀번호/i;
    const about = /passwordless|reset|forgot|recover|policy|rule|hint|strength|length|expir|manager|search|filter|mail$|name (this|your|the) /i;
    const other = /user|mail|login|search|phone|mobile|name|address|code|otp/i;
    const short = /(^|[^a-z])pass$/i;
    const wrote = text => [...typed.values()].includes(text);
    const keep = el => {
        if (known.has(el)) return;
        known.add(el);
        held.add(new WeakRef(el));
        field = true;
        if (!wrote(el.value)) came.set(el, el.value);
    };
    const note = el => {
        if (el.localName === "input" && el.type === "password") keep(el);
    };
    const passwords = () => [...held].flatMap(ref => {
        const el = ref.deref();
        if (!el) held.delete(ref);
        return el ? [el] : [];
    });
    const shown = el => el.getClientRects().length > 0;
    // Whether the user can see it too. Older systems lack checkVisibility.
    const drawn = (el, box) => box.width >= 10 && box.height >= 10 &&
        (el.checkVisibility?.({opacityProperty: true, visibilityProperty: true}) ?? true);
    const visible = el => {
        const box = el.getBoundingClientRect();
        // A page that goes from right to left scrolls to less than zero.
        return box.right + Math.max(scrollX, 0) > 0 && box.bottom + scrollY > 0 && drawn(el, box);
    };
    // What is around it, also around the shadow root that it is in.
    const above = el => el.assignedSlot ?? el.parentElement ?? el.getRootNode().host;
    const within = (box, el) => {
        for (; el; el = el.getRootNode().host) if (box.contains(el)) return true;
        return false;
    };
    // An open dialog or popover is above the whole page. No box around it cuts it.
    const onTop = el => [":modal", ":popover-open"].some(state => {
        try { return el.matches(state); } catch { return false; }
    });
    // Whether a fixed field moves with this box too.
    const carries = style => ["transform", "translate", "rotate", "scale", "perspective", "filter"]
        .some(name => !["none", undefined].includes(style[name])) ||
        /transform|translate|rotate|scale|perspective|filter/.test(style.willChange) || /paint|layout|strict|content/.test(style.contain);
    // The box that it moves with. One that is fixed or absolute leaves the plain
    // boxes around it.
    const carrier = el => {
        const {position} = getComputedStyle(el);
        let up = onTop(el) ? null : above(el);
        if (position === "fixed" || position === "absolute") for (; up; up = above(up)) {
            const style = getComputedStyle(up);
            if (carries(style) || position === "absolute" && style.position !== "static") break;
        }
        // What is fixed stays where it is while the page scrolls.
        return up ?? (position === "absolute" ? document.documentElement : null);
    };
    // What the boxes around an element leave of it to see, now or once the user
    // has scrolled there. Nobody scrolls to what a box hides for good. Most
    // fields of a page share their boxes, so each is measured once in a turn. The
    // last numbers say how far down and to the side they are scrolled.
    const free = [-Infinity, Infinity], none = [Infinity, -Infinity];
    let rooms = new Map();
    const limit = (old, from, to, kind, later) => {
        if (kind === "visible") return old;
        const left = [Math.max(old[0], from), Math.min(old[1], to)];
        if (!later || kind === "hidden" || kind === "clip") return left;
        return left[0] < left[1] ? free : none;
    };
    const room = el => {
        const ways = [];
        let up = carrier(el);
        for (; up && up !== document.body && up !== document.documentElement && !rooms.has(up); up = carrier(up)) ways.push(up);
        const page = document.scrollingElement === document.body ? 0 : document.body?.scrollTop ?? 0;
        let now = rooms.get(up) ?? [free, free, free, free, ...up ? [scrollY + page, scrollX] : [0, 0]];
        for (const way of ways.reverse()) {
            const box = way.getBoundingClientRect(), {display, overflowX, overflowY} = getComputedStyle(way);
            // These two have no box of their own to hide anything.
            if (!["contents", "inline"].includes(display)) now = [limit(now[0], box.left, box.right, overflowX), limit(now[1], box.top, box.bottom, overflowY),
                limit(now[2], box.left, box.right, overflowX, true), limit(now[3], box.top, box.bottom, overflowY, true),
                // A box that turns by its whole width puts one field in place of another.
                now[4] + way.scrollTop, now[5] + (way.scrollLeft % way.clientWidth ? way.scrollLeft : 0)];
            rooms.set(way, now);
        }
        return now;
    };
    // Nor does anybody scroll to the right of a page that does not allow it.
    const narrow = () => {
        if (!rooms.has(document)) rooms.set(document, [document.documentElement, document.body]
            .some(el => el && ["hidden", "clip"].includes(getComputedStyle(el).overflowX)));
        return rooms.get(document);
    };
    const cut = (el, side, down = side) => {
        const at = el.getBoundingClientRect(), all = room(el), x = all[side ? 2 : 0], y = all[down ? 3 : 1];
        return at.right <= x[0] || at.left >= x[1] || at.bottom <= y[0] || at.top >= y[1] ||
            at.left >= innerWidth && narrow();
    };
    const masked = el => !["", "none", undefined].includes(getComputedStyle(el).webkitTextSecurity);
    const called = el => [el.name, /\d/.test(el.id) ? "" : el.id].filter(Boolean);
    // What the user reads beside a field.
    const words = el => [el.placeholder, el.getAttribute("aria-label"),
        ...[...el.labels ?? []].map(label => label.textContent),
        ...(el.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean)
            .map(label => el.getRootNode().getElementById?.(label)?.textContent)];
    const hints = el => [el.name, el.id, ...words(el),
        // Many ordinary fields say "new-password" to keep the browser from filling them.
        el.autocomplete === "new-password" ? "" : el.autocomplete,
        // "Forgot it?" is a link inside the label, not the name of the field.
    ].map(hint => (hint ?? "").replace(/forgot[^?]*\?/i, "").trim()).filter(hint => hint && hint.length <= 80);
    const onShow = el => el.type === "password" && shown(el);
    const inView = el => el.type === "password" && visible(el) && !cut(el);
    // Also not beside the page.
    const beside = el => {
        const at = el.getBoundingClientRect();
        return !el.disabled && inView(el) && at.right > 0 && at.left < innerWidth;
    };
    // The user may have scrolled away from it, and can scroll back.
    const near = el => {
        const at = el.getBoundingClientRect();
        if (el.disabled || el.type !== "password" || !drawn(el, at) || cut(el, true)) return false;
        let right = at.right + Math.max(scrollX, 0), bottom = at.bottom + scrollY;
        for (let up = above(el); up && (right <= 0 || bottom <= 0); up = above(up)) {
            if (up === document.scrollingElement) continue;
            right += Math.max(up.scrollLeft, 0);
            bottom += up.scrollTop;
        }
        return right > 0 && bottom > 0;
    };
    // A field that says it is for something else, such as "Workspace", is.
    const spoken = el => new Set(words(el).join(" ").toLowerCase().match(/[\p{L}\p{M}]{3,}|\p{Lo}{2}/gu)
        ?.filter(word => !["the", "your", "enter"].includes(word)));
    const differs = (el, old) => {
        const now = spoken(el);
        return now.size > 0 && ![...old].some(word => now.has(word));
    };
    // Where a field is. The user scrolls down a long form, and then another field
    // is where the password field was on the screen.
    const spot = el => {
        const box = el.getBoundingClientRect(), [y, x] = room(el).slice(4);
        return {left: box.left + x, right: box.right + x, top: box.top + y, bottom: box.bottom + y};
    };
    // Show password can also put a plain field where the first one was. However
    // the page does that, the new one shows up in the same place.
    const instead = el => {
        if (usual.has(el) || !places.size && !boxes.size || !shown(el)) return false;
        // A box that opens without the password field it had is no different. If
        // that one had no words, nobody can tell whether this is for something else.
        if ([...boxes].some(([box, words]) => within(box, el) && !(words.size && differs(el, words)) &&
            !passwords().some(old => near(old) && within(box, old)))) return true;
        const box = spot(el), x = (box.left + box.right) / 2, y = (box.top + box.bottom) / 2;
        return [...places].some(([old, was]) => {
            if (old === el || differs(el, was.words)) return false;
            // The page may also lay one over the other. Only the upper one counts.
            // A row that opens above the first one takes the place it had before.
            // A box may have scrolled it up or down, but one that turns to the side
            // can put another field in its place.
            const there = inView(old) || near(old) && !cut(old, false, true), at = there ? spot(old) : was, more = there ? 0 : box.bottom - box.top;
            return x > at.left && x < at.right && y > at.top - more && y < at.bottom + more ||
                // The page may have moved since, but not what held the field.
                !there && was.holder?.deref()?.contains(el);
        });
    };
    // Whether a part of the page is there for this field only.
    const alone = el => el.parentElement && el.parentElement !== document.body &&
        [...el.parentElement.querySelectorAll("input")].every(at => at === el || !visible(at));
    // Before anything is pressed: which fields are there, and where?
    const glance = () => {
        if (!field) return;
        rooms = new Map();
        shownOnce ||= passwords().some(onShow);
        const now = passwords().filter(inView);
        for (const el of passwords()) {
            if (!el.isConnected || el.type !== "password" || shown(el)) continue;
            // A field that hides itself is a trap for robots. The box that opens is
            // the one next to the field: a whole page can be hidden while it loads.
            let box = getComputedStyle(el).display === "none" ? null : above(el);
            while (box && getComputedStyle(box).display !== "none") box = above(box);
            if (!box || boxes.size >= 20) continue;
            boxes.set(box, new Set([...boxes.get(box) ?? [], ...spoken(el)]));
            for (const name of called(el)) names.add(name);
        }
        if (!now.length) return;
        const others = [...new Set([document, ...now.map(el => el.getRootNode())])].flatMap(root => [...root.querySelectorAll("input")])
            .filter(el => !usual.has(el) && visible(el) && !cut(el));
        // Only what came with the password field is ordinary. What turns up later
        // may be the one that Show password puts there, before the first has left
        // or after that one made room for it.
        const first = now.some(el => !places.has(el));
        for (const el of now) {
            for (const name of called(el)) names.add(name);
            const at = spot(el), old = !first && others.length ? places.get(el) : at;
            places.delete(el);
            places.set(el, {left: Math.min(at.left, old.left), right: Math.max(at.right, old.right),
                top: Math.min(at.top, old.top), bottom: Math.max(at.bottom, old.bottom), words: spoken(el),
                holder: alone(el) ? new WeakRef(el.parentElement) : old.holder});
            if (places.size > 20) places.delete(places.keys().next().value);
        }
        if (first) for (const el of others) if (!instead(el)) usual.add(el);
    };
    // A page can be hidden while it loads. What has opened before anybody did
    // anything is no login box, whatever it holds.
    let used = false;
    const begins = event => {
        const at = event.composedPath()[0];
        // The page itself clicks what is not on show, and a press on an empty page
        // opens nothing.
        if (used || at.nodeType !== 1 || !shown(at) || [document.documentElement, document.body].includes(at)) return;
        used = true;
        for (const box of boxes.keys()) if (shown(box)) boxes.delete(box);
    };
    const secret = el => {
        if (el.localName !== "input" || !kinds.includes(el.type)) return false;
        note(el);
        // Beside a password field of the same name, it is a field of its own. If
        // that one was scrolled away, perhaps by the page, only words tell.
        if (known.has(el) || masked(el) || shown(el) && called(el).some(name => names.has(name) &&
            !passwords().some(old => called(old).includes(name) &&
                (beside(old) || near(old) && differs(el, spoken(old)))))) return true;
        return el.type === "text" &&
            (hints(el).some(hint => named.test(hint) && !about.test(hint)) && shown(el) ||
                instead(el) && (hints(el).some(hint => short.test(hint)) || !hints(el).some(hint => other.test(hint))));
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
            if (change.oldValue === "password") keep(change.target);
            else if (change.type === "attributes") note(change.target);
            for (const el of change.addedNodes) if (el.nodeType === 1) fields(el);
        }
        // The field may be gone without another one taking the keyboard.
        if (login || field) turned();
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
    // A part of the page with a shadow root of its own does not say when it came,
    // and neither does a field whose text the page hides itself until this press.
    const parts = root => {
        for (const el of root.querySelectorAll("*")) {
            if (el.localName === "input" && masked(el)) keep(el);
            if (!el.shadowRoot) continue;
            follow(el.shadowRoot);
            parts(el.shadowRoot);
        }
    };
    // Whether a name or a password can be chosen for the field with the keyboard.
    const wants = el => el?.localName === "input" && !el.readOnly && !el.disabled &&
        (el.type === "password" || known.has(el) || ["text", "email", "tel"].includes(el.type) &&
            (/\busername\b/.test(el.autocomplete) || field && hints(el).some(hint => /user|login|mail/i.test(hint))));
    const look = () => {
        let el = document.activeElement;
        while (el?.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
        if (wants(el) === login) return;
        login = !login;
        say((login ? "login " : "other ") + id);
    };
    // It stays the page's choice while the keyboard is elsewhere in initd.
    const turned = () => setTimeout(look, 0);
    const input = event => {
        const el = event.composedPath()[0];
        if (event.isTrusted) heard = true;
        if (el.localName === "input") {
            // Without the user's hand it is the page that fills in its own field.
            if (!event.isTrusted || !el.value) return;
            rooms = new Map();
            if (secret(el)) return found();
            if (!kinds.includes(el.type)) return;
            typed.delete(el);
            typed.set(el, el.value);
            if (typed.size > 50) typed.delete(typed.keys().next().value);
        } else if (event.isTrusted && el.nodeType === 1 && (masked(el) || !el.isContentEditable &&
            // The event of a closed shadow root names only its host. So does that
            // of a player, whose controls are fields as well.
            !["textarea", "select", "audio", "video"].includes(el.localName) && el.ownerDocument.designMode !== "on")) found();
    };
    // A page can take the keys itself, or show keys of its own. Then its code
    // fills the field, but the text is the user's: after a key pressed in the
    // field, or when each press adds one character.
    const hand = event => {
        begins(event);
        if (!event.isTrusted || !field || password) return;
        const at = event.type === "click" ? null : event.composedPath()[0];
        const before = passwords().map(el => [el, el.value]);
        const compare = () => {
            if (before.some(([el, old]) => el.value && el.value !== old &&
                (el === at || el.value.length === old.length + 1))) found();
        };
        for (const time of [0, 150, 600]) setTimeout(compare, time);
    };
    let looked = false;
    const reach = event => {
        if (event.isTrusted) heard = true;
        // Once is enough while a page clicks through a long list of its own.
        if (!password && !looked) {
            looked = true;
            queueMicrotask(() => looked = false);
            parts(document);
        }
        glance();
        if (event.type === "pointerdown") begins(event);
        const at = event.composedPath()[0];
        // The page may hide the text itself, and show it before anything is typed.
        if (at.localName === "input" && masked(at)) keep(at);
    };
    // A page can send events of its own. They must not hide a frame.
    const show = event => {
        if (!event.isTrusted) return;
        heard = true;
        if (!event.persisted) return;
        say((password ? "password " : "clean ") + id);
        login = false;
        look();
    };
    const hide = event => { if (event.isTrusted) say("gone " + id); };
    // document.open() takes the listeners away. Adding one twice changes nothing.
    const arm = () => {
        for (const kind of ["input", "change"]) window.addEventListener(kind, input, true);
        for (const kind of ["focusin", "pointerdown", "click", "readystatechange"]) window.addEventListener(kind, reach, true);
        for (const kind of ["keydown", "beforeinput", "paste", "click"]) window.addEventListener(kind, hand, true);
        for (const kind of ["focusin", "focusout"]) window.addEventListener(kind, turned, true);
        window.addEventListener("pageshow", show, true);
        window.addEventListener("pagehide", hide, true);
    };
    const search = root => {
        for (const el of root.querySelectorAll("*")) {
            if (el.localName === "input") {
                if (!el.value || !secret(el)) continue;
                // Nobody typed this: it came with the page, or its code put it there.
                // A page that may run no script sends no events, so there we cannot know.
                if (came.get(el) === el.value ||
                    !wrote(el.value) && (heard || el.value === el.defaultValue)) filled = true;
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
    // 8 the page itself filled one in, 16 a field for one is or was on show.
    Object.defineProperty(window, "initdWatch", {value: () => {
        arm();
        foreign = filled = false;
        glance();
        search(document);
        glance();
        return String((password ? 1 : 0) + (field ? 2 : 0) + (foreign ? 4 : 0) + (filled ? 8 : 0) + (shownOnce ? 16 : 0));
    }});
    arm();
    follow(document);
    say("clean " + id);
}
