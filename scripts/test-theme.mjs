// Exercise the script that runs before the first paint, then its actual click handlers.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const script = readFileSync(new URL("../website/theme.js", import.meta.url), "utf8");

function openPage(saved, system) {
  const root = { dataset: { theme: "dark" } };
  const buttons = ["dark", "light"].map(mode => ({
    dataset: { mode },
    setAttribute(key, value) { this[key] = value; },
    addEventListener(event, handler) { this[event] = handler; },
  }));
  const images = ["initd", "group"].map(name => ({
    src: "/images/" + name + "-dark.png",
    hasAttribute(key) { return name === "initd" && key === "data-editor"; },
  }));
  const document = {
    documentElement: root,
    addEventListener(event, handler) { this[event] = handler; },
    querySelectorAll(selector) {
      if (selector === "[data-mode]") return buttons;
      if (selector === "[data-group], [data-editor]") return images;
      return [];
    },
    querySelector() { return { addEventListener() {} }; },
  };
  const storage = {
    getItem(key) { return key === "initd-theme" ? saved : null; },
    setItem(key, value) { this[key] = value; },
  };
  runInNewContext(script, {
    document,
    get localStorage() {
      if (saved === "blocked") throw new Error("storage disabled");
      return storage;
    },
    matchMedia: query => ({ matches: query === "(prefers-color-scheme: " + system + ")" }),
  });
  const initial = root.dataset.theme;
  document.DOMContentLoaded();
  function check(theme) {
    assert.equal(root.dataset.theme, theme);
    for (const button of buttons) {
      assert.equal(button["aria-pressed"], String(theme === button.dataset.mode));
    }
    assert.equal(images[0].src, "/images/initd-" + theme + ".png");
    assert.equal(images[1].src, "/images/group-" + theme + ".png");
  }
  return { initial, buttons, check, storage };
}

for (const [saved, system, expected] of [
  [null, "light", "light"],
  ["dark", "light", "dark"],
  ["light", "dark", "light"],
  ["invalid", "dark", "dark"],
  ["blocked", "light", "light"],
]) {
  test(`saved ${saved}, system ${system}, starts in ${expected}`, () => {
    const page = openPage(saved, system);
    assert.equal(page.initial, expected);
    page.check(expected);
    for (const button of page.buttons) {
      button.click();
      page.check(button.dataset.mode);
      if (saved !== "blocked") assert.equal(page.storage["initd-theme"], button.dataset.mode);
    }
  });
}
