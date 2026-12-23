<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/initd-dark.png">
    <img src="docs/images/initd-light.png" width="100%" alt="initd — A (text)editor with a little more intelligence. The editor shows the code beside the agents’ conversation.">
  </picture>
</p>

<p align="center">
  <strong>Work with Claude Code and Codex in the same chat.</strong><br>
  Keep your code and the conversation side by side.<br>
  Ask @Claude to make a change, then ping @Codex to check it.
</p>

<p align="center">
  <strong>Free and <a href="LICENSE">MIT licensed</a>. Zero initd telemetry. initd has no accounts or subscriptions.</strong><br>
  AI is optional. Third-party AI subscriptions and usage fees are separate.
</p>

<!-- downloads -->
<p align="center">
  <strong>Download initd 0.3.0</strong><br>
  <a href="https://github.com/YlitaloJuha/initd/releases/download/v0.3.0/initd-0.3.0-macos-universal-setup.zip">Mac (Apple silicon and Intel)</a> ·
  <a href="https://github.com/YlitaloJuha/initd/releases/download/v0.3.0/initd-0.3.0-windows-x64-setup.exe">Windows (x64)</a> ·
  <a href="https://github.com/YlitaloJuha/initd/releases/download/v0.3.0/initd-0.3.0-windows-arm64-setup.exe">Windows (ARM64)</a> ·
  <a href="https://github.com/YlitaloJuha/initd/releases/tag/v0.3.0">Release notes and checksums</a><br>
  Windows installers are unsigned.
</p>
<!-- /downloads -->

<p align="center">AI can make mistakes. Review commands and file changes, and keep backups of your work.</p>


<p align="center">
  <a href="#feature-overview">Feature overview</a> ·
  <a href="#claude-and-codex-in-the-same-chat">See a chat</a> ·
  <a href="docs/manual/getting-started.md">Get started</a> ·
  <a href="docs/manual/building.md#installers">Build from source</a> ·
  <a href="docs/manual/README.md">Explore the manual</a> ·
  <a href="SECURITY.md">Security</a>
</p>

## Why was initd built?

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
| [Native editor](docs/manual/workspace.md#a-fast-text-editor-even-on-its-own) | Edit local files, write formatted Markdown and preview it offline. No AI account required. |
| [Multi-repo sessions](docs/manual/workspace.md#multi-repo-projects) | Open the frontend, API and docs in one tab. Save the folders, tab name and color as a template. |
| [Code intelligence](docs/manual/workspace.md#code-intelligence) | Trace callers, references and possible change impact across session folders. Keep the index local or let Claude and Codex query it. |
| [Git project finder](docs/manual/workspace.md#find-git-projects) | From **+ → Find Git projects**, browse GitHub, GitLab, Forgejo, Gitea, Bitbucket Cloud or Azure DevOps. Clone a repo, paste an HTTPS URL or find a local checkout. |
| [Git worktrees](docs/manual/workspace.md#git-worktrees) | Tabs sharing a folder edit the same files. Turn on **Use worktree** per repository for a separate branch and checkout. Review commits before integrating them. |
| [History and diffs](docs/manual/workspace.md#files-and-repositories) | Inspect commits and changed lines alongside the conversation. |
| [Notes](docs/manual/workspace.md#side-panel) | Jot down an idea in a temporary scratchpad and add it to your draft when ready. |

### Show the agent what you mean

| Feature | What you can do |
| --- | --- |
| [Paste and mark up images](docs/manual/chat.md#sending-and-reviewing) | Paste a screenshot into chat, open its thumbnail and choose **Annotate**. Circle a bug with **Marker** or highlight a detail. **Apply** saves a marked copy and leaves the original untouched. |
| [Point to a page element](docs/manual/workspace.md#side-panel) | In the built-in browser, select an element or draw a box, add a comment and choose **Add to chat**. The draft includes the screenshot and a CSS selector when available. |
| [Share a failed command](docs/manual/workspace.md#side-panel) | In a supported terminal, choose **Add to chat** to bring the command, exit code and recent output into your draft. |
| [File references](docs/manual/chat.md#sending-and-reviewing) | Type `@` to find a project file. Click a reference like `cart.rs:42` in a reply to jump to that line. |
| [Chat chapters](docs/manual/chat.md#sending-and-reviewing) | Hover over a mark in the chat margin to preview an earlier exchange. Click to jump back to it. |
| [Agent activity](docs/manual/chat.md#sending-and-reviewing) | Expand a reply’s steps to inspect tool inputs, outputs and failures. Copy the full output of a step for a follow-up. |

### AI collaboration and automation

| Feature | Where to start |
| --- | --- |
| [Group chat](docs/manual/workflows.md#group-chat) | Start with **@Claude** or **@Codex** to get a direct reply in the same chat. Mention the other provider in your question to invite both. Check **Preview prompt** before sending. |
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

Optional initd update checks contact GitHub. Automatic checks are off by default. Local Git operations work offline. Remote Git operations, repository listings from hosting services, browsing and provider update checks use the network. initd also checks installed AI tools for sign-in status and available models. Those tools can contact their providers.

When you use AI, your installed tools may send prompts, code and attachments to their providers. Mentioned participants receive recent messages and can search earlier chat text in the session. Review permissions and attachments before sending.

[Data storage and removal](docs/manual/data.md)

## Bring your own AI

Use your existing supported Claude Code or Codex account, connect both, or use the native Rust editor on its own. Provider pricing and usage limits apply. initd adds no markup.

## Roadmap

- **More providers.** Bring Google Gemini and other models into the same workspace.
- **Unified AI billing.** Offer optional paid access to all supported models through initd, with one bill and no separate provider subscriptions or API keys to manage. The editor would remain free and open source.
- **Debugging tools.** Set breakpoints, inspect variables and step through code.
- **Development guided by feedback.** Prioritize the problems you encounter in real projects.

These are ideas for future development. [Tell me what you need](https://github.com/YlitaloJuha/initd/issues) or star the repository if you find initd useful.

[Credits](docs/manual/credits.md)
