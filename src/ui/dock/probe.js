// Called through WebView::execute with JSON arguments, beside the page's own
// code on macOS. It decides whether session access is enough for one action.
link => {
    const card = /one-time|credit|cc-|cvv|cvc|security.?code|passcode|(^|[^a-z])otp|otp([^a-z]|$)|card.?number/i;
    const guarded = root => {
        for (const el of root.querySelectorAll("input,textarea")) {
            const names = [el.name, el.id, el.autocomplete, el.placeholder, el.getAttribute("aria-label"),
                ...[...el.labels || []].map(l => l.textContent.slice(0, 200))];
            if (el.value && !["hidden", "submit", "button", "checkbox", "radio"].includes(el.type) &&
                card.test(names.join(" "))) return true;
        }
        for (const frame of root.querySelectorAll("iframe,frame,object")) {
            // Null for a frame of another site, which stays unseen.
            if (frame.contentDocument && guarded(frame.contentDocument)) return true;
        }
        return false;
    };
    return {
        link: link !== null && [...document.links].some(a => a.href === link),
        guarded: guarded(document),
    };
}
