<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/initd-dark.png">
    <img src="docs/images/initd-light.png" width="100%" alt="initd — Work in multiple repositories at once. Two repositories, a code editor and Claude Code and Codex in one session.">
  </picture>
</p>

<p align="center">
  <strong>A lightweight, native code and text editor for working in multiple repositories at once.</strong><br>
  Bring your own models through Claude Code and Codex.<br>
  Let the agents split tasks, delegate work and review each other’s changes.
</p>

<p align="center">
  <strong>Free and <a href="LICENSE">MIT licensed</a>. No initd account or subscription required.</strong><br>
  AI is optional. Third-party AI subscriptions and usage fees are separate.
</p>

<!-- downloads -->
<p align="center">
  <strong>Download initd · Coming soon</strong><br>
  Mac (Apple silicon and Intel) · Windows (x64) · Windows (ARM64)
</p>
<!-- /downloads -->

<p align="center">
  <a href="docs/manual/getting-started.md">Get started</a> ·
  <a href="docs/manual/building.md#installers">Build from source</a> ·
  <a href="docs/manual/README.md">Explore the manual</a>
</p>

## Keep related work together

- **[Group repositories by task.](docs/manual/workspace.md#multi-repo-projects)** Open several repos in a tab and save the group as a template. Each tab has its own chat and terminal. Tabs that reuse a folder edit the same files.
- **[Isolate parallel edits.](docs/manual/workspace.md#git-worktrees)** Choose Git worktrees for a new chat. Give each repository a separate branch and checkout or keep sharing its folder. Review commits before updating the source.
- **[Choose who leads.](docs/manual/workflows.md#local-workflows)** Either agent can delegate work to the other. In Council, a fresh reviewer checks each revision and sends concerns back to the lead.

## Where initd fits

[Zed](https://zed.dev/docs/ai/parallel-agents) supports multiple folders and parallel agent threads. [T3 Code](https://t3.codes/) and [Conductor](https://conductor.build/) coordinate coding agents. initd focuses on bringing Claude Code and Codex together on the same task across repositories.

## Privacy

initd saves drafts, chat history and attachments on your device without encrypting them. When you use AI, your installed tools may send prompts, code and attachments to their providers. Workflows using both agents can share content with both providers. Browsing, GitHub access and update checks also use the network.

[Data storage and removal](docs/manual/data.md) · [Credits](docs/manual/credits.md)
