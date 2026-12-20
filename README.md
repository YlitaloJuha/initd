<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/initd-dark.png">
    <img src="docs/images/initd-light.png" width="100%" alt="initd — Work in multiple repositories at once. Two repositories, a code editor and Claude Code and Codex in one session.">
  </picture>
</p>

<p align="center">
  <strong>A lightweight (text)editor for developers who want to see what’s going on.</strong><br>
  Work across repositories with Claude Code and Codex.<br>
  Let the agents split tasks, delegate work and review each other’s changes.
</p>

<p align="center">
  <strong>Free and <a href="LICENSE">MIT licensed</a>. Zero initd telemetry. No initd account or subscription required.</strong><br>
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

## Why I built initd

Tired of editors and IDEs that feel sluggish even on cutting-edge hardware? Ever watched an AI desktop app work on your code and wondered which files it was changing, or why?

I wanted to see the whole project, from the frontend and API to the changes in each repository. I wanted to ask two models to compare plans before either one started writing code. And I wanted to do all that without having to be a command-line wizard.

Sometimes I just want to fix a typo and get on with my day. That’s why I built initd.

## Two AI models. One workspace.

Bring Claude Code and Codex into the same session. Ask one to propose a plan and the other to challenge its assumptions. Give them separate tasks, let them delegate work and have one review the other’s changes.

Claude proposes a shipping rule. Codex spots a coupon edge case. You decide how it should work, then ask Claude to implement and test it.

![Example initd chat with a user, Claude and Codex deciding when free shipping applies. Provider icons identify each reply.](website/assets/collaboration.png)

Use **Ask Codex** or **Ask Claude** on a reply to put it in a draft for the other provider. You can edit it before sending. For a managed handoff, open **Paperclip → Local workflow** and [choose a lead and reviewer](docs/manual/workflows.md#local-workflows).

## Keep related work together

- **[Find Git projects.](docs/manual/workspace.md#find-git-projects)** From **+**, browse GitHub, GitLab, Forgejo, Gitea, Bitbucket Cloud or Azure DevOps. Clone a repository into a folder you choose and add it to the session. You can also paste an HTTPS clone URL or find repositories on disk.
- **[Group repositories by task.](docs/manual/workspace.md#multi-repo-projects)** Open several repositories in one tab. Save the folder list, name and color as a reusable template.
- **[Isolate parallel edits.](docs/manual/workspace.md#git-worktrees)** Tabs sharing a folder edit the same files. Turn on **Use worktree** for each repository that needs its own branch and checkout. Review commits before updating the source.
- **[See what changed.](docs/manual/workspace.md#files-and-repositories)** Browse files, inspect Git history and review diffs alongside the conversation. Open a terminal when you need one.

## What else can I do?

| Feature | Where to find it |
| --- | --- |
| [Per-model macros](docs/manual/chat.md#sending-and-reviewing) | Open the **model menu**, choose a specific model and select **Macro**. Write instructions once and enable them for this session. **Preview prompt** shows what will be sent. |
| [Scheduled prompts](docs/manual/chat.md#automations) | Write a draft, click the **clock on the left** and choose **New**. Click the time button to choose days, folders and **Use worktree** for each repository that needs isolation. Choose **Start paused** to save it for later. Manage runs under **Saved**. |
| [FreeHand](docs/manual/workflows.md#freehand) | Toggle **FreeHand** in the model menu for a separate conversation with shorter instructions and a different tool set. The badge marks replies sent in this mode. |
| [SkillOpt and Sleep](docs/manual/workflows.md#skillopt-and-sleep) | Both start off in **Settings → Learning**. Enable SkillOpt to manage project rules. Enable Sleep to propose changes from selected chats, then review the evidence before accepting them. |
| [Microsoft MarkItDown](docs/manual/chat.md#sending-and-reviewing) | Choose **Paperclip → Attach documents…**, then **MarkItDown** beside **Preview prompt** to convert Word, Excel, PowerPoint, PDF, CSV or HTML files to Markdown locally. |
| [Queues and background agents](docs/manual/chat.md#background-agents) | Queue a follow-up with **Ctrl+Enter** or **⌘Enter**. Open **Agents** to see running tasks and requests for approval. |
| [Usage](docs/manual/chat.md#usage) | Open the **chart on the left** to review token usage and estimated costs. |
| [Terminal and browser](docs/manual/workspace.md#side-panel) | Open the side panel with **Ctrl+Shift+B** or **⌘Shift+B** to run commands or check a local site alongside your code. |

For a weekday automation, try “At the start of my day, summarize yesterday’s commits in web and api and flag any changes that disagree.” The schedule keeps the text, model, macro and permissions you chose. Leave initd open. Busy or paused sessions and missed times are skipped.

FreeHand and SkillOpt adapt ideas from Microsoft. [See the credits and upstream projects](docs/manual/credits.md).

## Privacy first. Zero initd telemetry.

initd collects no usage analytics. You can edit files offline without an account or an AI provider. Drafts, chat history and attachments are stored locally without encryption.

Local Git operations work offline. Remote Git operations, repository listings from hosting services, browsing and provider update checks use the network. initd also checks installed AI tools for sign-in status and available models. Those tools can contact their providers.

When you use AI, your installed tools may send prompts, code and attachments to their providers. Joint workflows can share content with both providers. Review permissions and attachments before sending.

[Data storage and removal](docs/manual/data.md)

## Bring your own AI

Use your existing supported Claude Code or Codex account, connect both, or use the native Rust editor on its own. Provider pricing and usage limits apply. initd adds no markup.

## Roadmap

If initd gains traction, here’s what I’d like to explore.

- **More providers.** Bring Google Gemini and other models into the same workspace.
- **Unified AI billing.** Offer optional paid access to all supported models through initd, with one bill and no separate provider subscriptions or API keys to manage. The editor would remain free and open source.
- **Debugging tools.** Set breakpoints, inspect variables and step through code.
- **Development guided by feedback.** Prioritize the problems you encounter in real projects.

These are ideas for future development. [Tell me what you need](https://github.com/YlitaloJuha/initd/issues) or star the repository if you find initd useful.

[Credits](docs/manual/credits.md)
