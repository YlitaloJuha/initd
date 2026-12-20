<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="website/assets/flick-wave.png">
    <img src="website/assets/flick-wave.gif" width="104" alt="Flick, the initd fox, waving">
  </picture>
</p>
<h1 align="center">initd</h1>
<p align="center"><strong>Claude Code and Codex in one native editor for macOS and Windows.</strong></p>
<p align="center">Give one agent the bug and the other the review. Keep code, chat and diffs in one window.</p>
<p align="center">
  <a href="docs/manual/getting-started.md"><strong>Get started</strong></a> ·
  <a href="docs/manual/building.md">Build from source</a> ·
  <a href="docs/manual/README.md">Explore the manual</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="website/assets/initd-dark.png">
  <img src="website/assets/initd-light.png" width="100%" alt="initd with the API and web folders open, a Rust file in the editor and a shipping rule under review in chat">
</picture>

## One bug, two repositories

A customer applies a discount and free shipping disappears. Open the API and storefront together in initd.

- **Trace the bug.** Mark the shipping total in the [built-in browser](docs/manual/workspace.md#side-panel). Ask Claude Code to trace it back to the API and fix the calculation.
- **Get a second opinion.** Ask Codex to [review the patch](docs/manual/workflows.md#local-workflows). What happens when the cart lands exactly on the free shipping threshold?
- **Verify the change.** Inspect the diffs and run the checkout tests in the terminal.

You can edit without an account. For chat, [connect Claude Code, Codex or both](docs/manual/getting-started.md#setting-up-a-provider).

[Dark screenshot](website/assets/initd-dark.png) · [Light screenshot](website/assets/initd-light.png) · [Data and privacy](docs/manual/data.md) · [MIT license](LICENSE) · [Credits](docs/manual/credits.md)
