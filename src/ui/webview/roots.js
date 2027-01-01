// Runs in the page's own world before its code, only where WebKit has no other
// way to look into a closed shadow root (before macOS 15.4). The page gets an
// open one instead, so that watch.js finds a password field there. A root from
// HTML, or from a window that is still loading, stays closed.
(() => {
    const {apply, defineProperty} = Reflect, proto = Element.prototype, old = proto.attachShadow;
    if (!old) return;
    defineProperty(proto, "attachShadow", {configurable: true, enumerable: true, writable: true,
        value: new Proxy(old, {__proto__: null, apply: (f, self, args) =>
            apply(f, self, args[0]?.mode === "closed" ? [{...args[0], mode: "open"}] : args)})});
})()
