<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="website/assets/flick-wave.png">
    <img src="website/assets/flick-wave.gif" width="104" alt="Flick, the initd fox, waving">
  </picture>
</p>
<h1 align="center">initd</h1>
<p align="center"><strong>Claude Code and Codex in one native editor for macOS and Windows.</strong></p>
<p align="center">
  <a href="docs/manual/getting-started.md">Get started</a> ·
  <a href="docs/manual/README.md">Manual</a> ·
  <a href="docs/manual/workspace.md#shortcuts">Shortcuts</a> ·
  <a href="docs/manual/building.md#installers">Build an installer</a>
</p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="website/assets/initd-dark.png">
  <img src="website/assets/initd-light.png" width="100%" alt="initd with the API and web folders open, a Rust file in the editor and a shipping rule under review in chat">
</picture>

## One feature, two repositories

A customer applies a discount and free shipping disappears. Open the API and storefront together. Ask Claude Code to trace the calculation in the API while Codex checks what the storefront displays. Review each diff and rerun the failing test in the same window.

- **[Follow the code across folders](docs/manual/workspace.md#multi-repo-projects).** Search across the project and switch between Git histories without changing sessions.
- **[Show the problem](docs/manual/workspace.md#side-panel).** Mark a control in the built-in browser or add a failed terminal command and its output to your draft.
- **[Get a second opinion](docs/manual/workflows.md#local-workflows).** Use either agent alone or ask one to review the other’s patch. Conversations stay separate. Both agents share files, so give parallel edits separate targets.

## Try it

1. [Build initd from source](docs/manual/building.md) or [install a setup package](docs/manual/getting-started.md#start) if you have one.
2. Select **+** and add a trusted folder in **Files**. You can start editing without an AI account.
3. For chat, connect [Claude Code or Codex](docs/manual/getting-started.md#setting-up-a-provider) in **Settings → Providers**. Choose a model and try this prompt.

   > Where is the shipping threshold defined? Find the test that covers it and show me how to run it. Leave the files unchanged.

## Local data

initd saves unencrypted history and drafts on your computer. Each provider CLI handles its own login and may retain history. [Back up, recover or remove your data](docs/manual/data.md).

[Common questions](docs/manual/getting-started.md#common-questions) · [Dark screenshot](website/assets/initd-dark.png) · [Light screenshot](website/assets/initd-light.png) · [MIT license](LICENSE) · [Credits and notices](docs/manual/credits.md)
