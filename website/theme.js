// Set the initial colour scheme before the stylesheet and page are painted.
function preferredTheme() {
  try {
    const saved = localStorage.getItem("initd-theme");
    if (saved === "dark" || saved === "light") return saved;
  } catch {
    // Storage may be disabled. The system preference is still available.
  }
  return matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

const root = document.documentElement;
root.dataset.theme = preferredTheme();

document.addEventListener("DOMContentLoaded", () => {
  const modes = document.querySelectorAll("[data-mode]");
  const previews = document.querySelectorAll("[data-group], [data-editor]");
  const dialog = document.querySelector("dialog");

  function setTheme(theme) {
    root.dataset.theme = theme;
    for (const button of modes) {
      button.setAttribute("aria-pressed", String(button.dataset.mode === theme));
    }
    for (const image of previews) {
      image.src = image.src.replace(/-(dark|light)\.png$/, "-" + theme + ".png");
      if (image.hasAttribute("data-editor")) {
        image.alt = "initd in " + theme + " mode showing a Rust shipping test and an example review with Claude Code and Codex";
      }
    }
  }

  setTheme(root.dataset.theme);
  for (const button of modes) {
    button.addEventListener("click", () => {
      setTheme(button.dataset.mode);
      try {
        localStorage.setItem("initd-theme", button.dataset.mode);
      } catch {
        // The current page can still change its appearance.
      }
    });
  }
  for (const button of document.querySelectorAll(".shot")) {
    button.addEventListener("click", () => {
      const image = button.querySelector("img");
      const zoom = dialog.querySelector("img");
      zoom.src = image.src;
      zoom.alt = image.alt;
      dialog.showModal();
    });
  }
  dialog.addEventListener("click", event => {
    if (event.target === dialog) dialog.close();
  });
});
