<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/initd-dark.png">
    <img src="docs/images/initd-light.png" width="100%" alt="initd — A (text)editor with a little more intelligence. The editor shows the code beside the agents’ conversation.">
  </picture>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/early-alpha-dark.svg">
    <img src="docs/images/early-alpha-light.svg" alt="Early alpha">
  </picture><br>
  initd is in early alpha. Keep your work under version control and review agent changes before applying them.
</p>

<p align="center"><strong>initd · A native text editor for Mac and Windows</strong><br>
Edit files, preview Markdown and review Git changes across repositories.</p>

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

## Group chat with Claude and Codex

Ask `@Claude` to make a change and `@Codex` to review it in the same conversation.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="website/assets/group-dark.png">
    <img src="website/assets/group-light.png" width="100%" alt="initd showing checkout.ts beside a chat where Claude fixes the shipping rule and Codex checks three order totals.">
  </picture>
</p>

[Try coordinated mentions in the development build](docs/manual/building.md#installers) · [How group chat works](docs/manual/workflows.md#group-chat)

## Feature overview

[Editing and Git](docs/manual/workspace.md) · [Chat and automations](docs/manual/chat.md) · [Get started](docs/manual/getting-started.md) · [Manual](docs/manual/README.md)

<details>
<summary>Explore all features</summary>

### Editing and Git

| Feature | What you can do |
| --- | --- |
| [Native editor](docs/manual/workspace.md#a-fast-text-editor-even-on-its-own) | Edit local files or write directly in formatted Markdown. Keep the outline beside the document as you scroll. |
| [Multi-repo sessions](docs/manual/workspace.md#multi-repo-projects) | Open the frontend, API and docs in one tab. Save the folders, tab name and color as a template. |
| [Code intelligence](docs/manual/workspace.md#code-intelligence) | Filter the index by project folder and trace callers, references and possible change impact. Keep the index local or let Claude and Codex query it. |
| [Git project finder](docs/manual/workspace.md#find-git-projects) | From **+ → Find Git projects**, browse GitHub, GitLab, Forgejo, Gitea, Bitbucket Cloud or Azure DevOps. Clone a repo, paste an HTTPS URL or find a local checkout. |
| [Git worktrees](docs/manual/workspace.md#git-worktrees) | Tabs sharing a folder edit the same files. Choose **Switch to worktree…** from the session tab menu to move work onto a separate branch and checkout. Review commits before integrating them. |
| [Project commands](docs/manual/workspace.md#side-panel) | Save `npm run dev` for a folder and start it from a new side tab or from search. One command can set up new worktrees. |
| [History and diffs](docs/manual/workspace.md#files-and-repositories) | Inspect commits, uncommitted changes and changed lines alongside the conversation. Tick files and commit them. |
| [HTML previews](docs/manual/workspace.md#side-panel) | Preview HTML in chat or open it in the built-in browser. Choose **Show as web page** from an HTML file. |
| [Browser settings](docs/manual/workspace.md#side-panel) | Choose a search engine, use session-only cookies for new tabs and control agent access to the page. |
| [Logins from the Passwords app](docs/manual/workspace.md#fill-in-a-login-on-macos) | On macOS, the key button beside the address opens the way to your saved logins. Agents cannot use it. |
| [Fewer ads and trackers](docs/manual/workspace.md#ads-and-trackers) | The built-in browser blocks them from the start, with a switch for each site. Local addresses are never blocked. |
| [Notes](docs/manual/workspace.md#side-panel) | Jot down an idea in a temporary scratchpad and add it to your draft when ready. |

### Show the agent what you mean

| Feature | What you can do |
| --- | --- |
| [Paste and mark up images](docs/manual/chat.md#sending-and-reviewing) | Paste a screenshot into chat, open its thumbnail and choose **Annotate**. Circle a bug with **Marker** or highlight a detail. **Apply** saves a marked copy and leaves the original untouched. |
| [Point to a page element](docs/manual/workspace.md#side-panel) | In the built-in browser, select an element or draw a box, add a comment and choose **Add to chat**. The draft includes the screenshot and a CSS selector when available. |
| [Share a failed command](docs/manual/workspace.md#side-panel) | In a supported terminal, choose **Add to chat** to bring the command, exit code and recent output into your draft. |
| [File references](docs/manual/chat.md#sending-and-reviewing) | Type `@` to find a file or mention a provider. Click a reference like `cart.rs:42` in a reply to jump to that line. |
| [Quote a selection](docs/manual/chat.md#sending-and-reviewing) | Highlight a passage and choose **Quote** to put just that text in your draft. |
| [Chat chapters](docs/manual/chat.md#sending-and-reviewing) | Hover over a mark in the chat margin to preview an earlier exchange. Click to jump back to it. |
| [Agent activity](docs/manual/chat.md#sending-and-reviewing) | Expand a reply’s steps to inspect tool inputs, outputs and failures. Copy the full output of a step for a follow-up. |

### AI collaboration and automation

| Feature | Where to start |
| --- | --- |
| [Group chat](docs/manual/workflows.md#group-chat) | Start with **@Claude** or **@Codex** to get a direct reply in the same chat. Mention the other provider in your question to invite both. Check **Preview prompt** before sending. |
| [CLI conversations](docs/manual/chat.md#sending-and-reviewing) | Open **View output** to inspect a captured exchange. Use **Ask Claude directly** or **Ask Codex directly** to follow up. |
| [Steering](docs/manual/chat.md#sending-and-reviewing) | Use **Steer now** to correct an active single-provider turn. Queue a new message to change recipients. |
| [Provider updates](docs/manual/chat.md#keeping-up-with-providers) | Check CLI versions, inspect update details and see which models changed. |
| [Plugins](docs/manual/chat.md#plugins) | Find, install and turn off Claude and Codex plugins, update those of Claude, and sign in to MCP servers, without a terminal. |
| [Appearance](docs/manual/workspace.md#settings) | Pick light, dark or system mode, try JetBrains Grey and adjust text size, zoom and motion. |
| [Per-model macros](docs/manual/chat.md#sending-and-reviewing) | Choose a specific model, then **Macro**. Save reusable instructions and enable them for the current session. |
| [Prompt preview](docs/manual/workflows.md#project-rules-and-suggestions) | Open **Preview prompt** and select **Your macro**, **Learned rules** or **Shared skill** to see what each adds to your message. |
| [Automations](docs/manual/chat.md#automations) | Write a draft, then open **Automations → New**. Choose a local time, days, folders and optional worktrees. Pause or resume runs under **Saved**. |
| [Queues and background agents](docs/manual/chat.md#background-agents) | Queue a follow-up with **⌘Enter** or **Ctrl+Enter**. Open **Agents** to check progress and answer approval requests. |
| [FreeHand](docs/manual/workflows.md#freehand) | Use the model menu to switch to a separate conversation with shorter instructions and a different tool set. A badge identifies FreeHand replies. |
| [Project rules](docs/manual/workflows.md#project-rules-and-suggestions) | Under **Settings → Learning**, review instructions for one model or a shared skill for the project. |
| [Suggest rules](docs/manual/workflows.md#project-rules-and-suggestions) | With **Project rules** on, a model can suggest rules from chats you select. Review the evidence before accepting changes. Both features default to off. |
| [Microsoft MarkItDown](docs/manual/chat.md#sending-and-reviewing) | Choose **Paperclip → Attach documents…**, then **MarkItDown** to convert Word, Excel, PowerPoint, PDF, CSV or HTML files to Markdown locally. |
| [Usage](docs/manual/chat.md#usage) | Open the **chart on the left** to review token usage and estimated costs. |

</details>

<details>
<summary>Why I built initd</summary>

I wanted to see the whole project, compare two models’ advice and review changes without leaving the editor. Sometimes I just want to fix a typo and get on with my day.

</details>

<details>
<summary>Future ideas · on hold</summary>

- **More providers.** Bring Google Gemini and other models into the same workspace.
- **Unified AI billing.** Offer optional paid access to all supported models through initd, with one bill and no separate provider subscriptions or API keys to manage. The editor would remain free and open source.
- **Debugging tools.** Set breakpoints, inspect variables and step through code.
- **Development guided by feedback.** Prioritize the problems you encounter in real projects.

</details>

## Privacy and pricing

Free and [MIT licensed](LICENSE). No initd account or telemetry. The editor works offline. Chat history and attachments are stored locally without encryption.

AI is optional. Your providers may receive prompts, code, attachments and earlier chat messages. Their usage fees apply. [Privacy and storage](docs/manual/data.md) · [Security](SECURITY.md) · [Credits](docs/manual/credits.md)

## Early access

**Maintenance mode.** New features are on hold. Updates focus on security, compatibility and bugs that affect existing workflows. [Share feedback or report a bug](https://github.com/YlitaloJuha/initd/issues/new).
