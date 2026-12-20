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
  <a href="#feature-overview">Feature overview</a> ·
  <a href="#claude-and-codex-in-the-same-chat">See a chat</a> ·
  <a href="docs/manual/getting-started.md">Get started</a> ·
  <a href="docs/manual/building.md#installers">Build from source</a> ·
  <a href="docs/manual/README.md">Explore the manual</a>
</p>

## Why I built initd

Tired of editors and IDEs that feel sluggish even on cutting-edge hardware? Ever watched an AI desktop app work on your code and wondered which files it was changing, or why?

I wanted to see the whole project, from the frontend and API to the changes in each repository. I wanted to ask two models to compare plans before either one started writing code. And I wanted to do all that without having to be a command-line wizard.

Sometimes I just want to fix a typo and get on with my day. That’s why I built initd.

## Claude and Codex in the same chat

You want to offer free shipping on orders of €50 or more. Claude suggests calculating the fee once in the API. Codex spots a question that changes the design. Does a €55 order still qualify after a €10 coupon?

You decide the discount comes first. Claude updates the cart and checkout, then tests both sides of the cutoff.

![Example initd chat showing Claude’s API proposal, Codex’s coupon question and the user’s decision to apply discounts first.](website/assets/collaboration.png)

Each reply carries the provider’s icon. **Ask Codex** or **Ask Claude** copies a reply into a draft for the other model. You choose what to share and when to send it.

## Feature overview

### Editing and Git

| Feature | What you can do |
| --- | --- |
| [Native editor](docs/manual/workspace.md#a-fast-text-editor-even-on-its-own) | Edit local files and preview Markdown offline. No AI account required. |
| [Multi-repo sessions](docs/manual/workspace.md#multi-repo-projects) | Open the frontend, API and docs in one tab. Save the folders, tab name and color as a template. |
| [Git project finder](docs/manual/workspace.md#find-git-projects) | From **+ → Find Git projects**, browse GitHub, GitLab, Forgejo, Gitea, Bitbucket Cloud or Azure DevOps. Clone a repo, paste an HTTPS URL or find a local checkout. |
| [Git worktrees](docs/manual/workspace.md#git-worktrees) | Tabs sharing a folder edit the same files. Turn on **Use worktree** per repository for a separate branch and checkout. Review commits before integrating them. |
| [History and diffs](docs/manual/workspace.md#files-and-repositories) | Inspect commits and changed lines alongside the conversation. |
| [Terminal and browser](docs/manual/workspace.md#side-panel) | Bring a failed command into a draft or annotate a screenshot of a local site. Open the side panel with **⌘Shift+B** or **Ctrl+Shift+B**. |

### AI collaboration and automation

| Feature | Where to start |
| --- | --- |
| [Delegation and review](docs/manual/workflows.md#local-workflows) | Open **Paperclip → Local workflow**. Ask Claude and Codex to compare plans, split tasks or review each other’s changes. |
| [Per-model macros](docs/manual/chat.md#sending-and-reviewing) | Choose a specific model, then **Macro**. Save reusable instructions and enable them for the current session. |
| [Prompt preview](docs/manual/workflows.md#skillopt-and-sleep) | Open **Preview prompt** and select **Your macro**, **Learned rules** or **Shared skill** to see what each adds to your message. |
| [Automations](docs/manual/chat.md#automations) | Write a draft, then open the **clock → New**. Choose a local time, days, folders and optional worktrees. Pause or resume runs under **Saved**. |
| [Queues and background agents](docs/manual/chat.md#background-agents) | Queue a follow-up with **⌘Enter** or **Ctrl+Enter**. Open **Agents** to check progress and answer approval requests. |
| [FreeHand](docs/manual/workflows.md#freehand) | Use the model menu to switch to a separate conversation with shorter instructions and a different tool set. A badge identifies FreeHand replies. |
| [SkillOpt](docs/manual/workflows.md#skillopt-and-sleep) | Under **Settings → Learning**, review instructions for one model or a shared skill for the project. |
| [Sleep](docs/manual/workflows.md#skillopt-and-sleep) | With SkillOpt enabled, choose **Configure Sleep** to request rule suggestions from selected chats. Review the evidence before accepting changes. Both features default to off. |
| [Microsoft MarkItDown](docs/manual/chat.md#sending-and-reviewing) | Choose **Paperclip → Attach documents…**, then **MarkItDown** to convert Word, Excel, PowerPoint, PDF, CSV or HTML files to Markdown locally. |
| [Usage](docs/manual/chat.md#usage) | Open the **chart on the left** to review token usage and estimated costs. |

Try a weekday automation at 09:00 with the prompt “Review yesterday’s commits in the web and API repositories. Flag any changes that disagree.” The schedule keeps the prompt, model, macro and permissions you chose. Leave initd open. Busy or paused sessions and missed times are skipped.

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
