const root = document.documentElement;
const dialog = document.querySelector("dialog");
function setTheme(theme) {
  root.dataset.theme = theme;
  document.querySelectorAll("[data-mode]").forEach(b => {
    b.setAttribute("aria-pressed", String(b.dataset.mode === theme));
  });
  document.querySelectorAll("[data-group]").forEach(img => {
    img.src = img.src.replace(/group-(dark|light)\.png$/, "group-" + theme + ".png");
  });
  document.querySelectorAll("[data-editor]").forEach(img => {
    img.src = img.src.replace(/initd-(dark|light)\.png$/, "initd-" + theme + ".png");
    img.alt = "initd in " + theme + " mode showing a Rust shipping test and an example review with Claude Code and Codex";
  });
}
setTheme(root.dataset.theme);
document.querySelectorAll("[data-mode]").forEach(b => b.addEventListener("click", () => {
  setTheme(b.dataset.mode);
  try { localStorage.setItem("initd-theme", b.dataset.mode); } catch {}
}));
document.querySelectorAll(".shot").forEach(button => button.addEventListener("click", () => {
  const img = button.querySelector("img");
  const zoom = dialog.querySelector("img");
  zoom.src = img.src;
  zoom.alt = img.alt;
  dialog.showModal();
}));
dialog.addEventListener("click", e => {
  if (e.target === dialog) dialog.close();
});
