<p align="center"><picture><source media="(prefers-reduced-motion: reduce)" srcset="website/assets/flick-wave.png"><img src="website/assets/flick-wave.gif" width="144" alt="Flick, the initd fox, waving"></picture></p>

# initd — A lightweight text editor for Claude Code and Codex

**Run Claude Code and Codex in the same session.**

Ask Claude Code to fix a shipping rule in the API while Codex checks the checkout page in the web repo. Track both tasks in [Agents](#background-agents), review each diff and run the tests from the same window.

initd is a native Rust text editor for **Windows and macOS**. Open a file and start typing, or bring a whole [multi-repo project](#multi-repo-projects) into one session. Use either provider alone, run both in parallel or have one [review the other’s work](#local-workflows). Each keeps its own conversation. They share files, so give parallel edits separate targets.

[Get started](#start) · [Multi-repo projects](#multi-repo-projects) · [Code review](#local-workflows) · [Shortcuts](#shortcuts) · [Build an installer](#installers) · [FAQ](#common-questions)

| [Dark mode](website/assets/initd-dark.png) | [Light mode](website/assets/initd-light.png) |
| --- | --- |
| [![Dark editor with API and web folders, a Rust file and a shipping rule review](website/assets/initd-dark.png)](website/assets/initd-dark.png) | [![Light editor showing the same code and example conversation](website/assets/initd-light.png)](website/assets/initd-light.png) |

*The same sample project in both themes. Select a screenshot to see it full size.*

## Multi-repo projects

<picture><source media="(prefers-reduced-motion: reduce)" srcset="website/assets/flick-code.png"><img align="right" src="website/assets/flick-code.gif" width="144" alt=""></picture>

**One feature can span several repositories.** Open `api` and `web` together in one session. Trace a shipping rule from the backend calculation to the amount shown at checkout. Switch repositories in **Git changes** to check each branch, history and diff separately.

1. Choose **+** to start a session. In **Files**, add the project folders before your first prompt. Put your primary working folder first. The terminal starts there.
2. Reference the relevant files and name the repositories in your request. For example, “Check how `api` calculates shipping and how `web` displays it. Report findings by repository. Leave the files unchanged.”
3. For a managed review with several folders, prefix each shared path with its folder number. If you added `api` first and `web` second, use `1/src/main.rs` and `2/src/checkout.ts`.

With several folders, open **Preview prompt → Session folders** to see the numbered labels and Git guidance sent separately from your message. Folder numbers follow the order in Files. Two folders with the same name still have different numbers.

A folder can also contain nested Git repositories. Check the target repository before running a command, especially when two folders contain the same filename.

## A fast text editor, even on its own

A quick edit should feel instant. Open a script, fix a typo or preview a Markdown file without signing into an AI provider. The editor runs natively in Rust. The side browser uses WebKit on macOS and WebView2 on Windows, so the app ships without a separate browser engine.

- **From a failing test to a draft.** In a supported shell, select **Add to chat** to bring the command, exit code and recent output into a draft. Check it before sending.
- **From a page to a precise request.** Mark the affected control in the [built-in browser](#side-panel), add a comment and send the annotated screenshot.
- **From a fix to a second opinion.** Let Claude Code fix the free shipping cutoff and ask Codex to check what happens after a discount. You can [reverse their roles](#local-workflows) or use either agent on its own.

Open [website/index.html](website/index.html) in a browser for the product tour and guides. The site works offline.

## Start

1. **Install initd.** On Windows, run the setup EXE for ARM64 or x64 and open **initd** from Start. On macOS 12 or later, unzip the setup ZIP and open **initd Setup.app**. Default local builds are unsigned on Windows and ad hoc signed on macOS. If you have the source code, you can [build the installer](#installers).
2. **Connect a coding agent when you need one.** Choose **Claude Code** or **Codex** on the welcome screen or in **Settings → Providers**. Select **Install & sign in**, or **Sign in** if the CLI is already installed. Install the CLI on the same OS as initd. Follow the browser prompts, then select **Use Claude** or **Use Codex**. [Set up both providers](#setting-up-a-provider) for local workflows.
3. **Open a project.** Select **+** in the top tab bar. In **Files**, choose one or more project folders or clone a repository. The first folder is the working directory.
4. **Try a first prompt.** Choose a provider in the model menu. You can switch providers between turns. Press Enter to send or Shift+Enter for a new line.

   > Where does this project define its tests, and how do I run one? Leave the files unchanged.

Select **Preview prompt** to see your outgoing message and any enabled model macro. FreeHand instructions appear separately. Your CLI may load its own instructions, project settings and tools. Use trusted folders. A normal turn works directly on disk according to its selected permissions. Save any editor changes you want the provider to see first.

## Common questions

<picture><source media="(prefers-reduced-motion: reduce)" srcset="website/assets/flick-sleep.png"><img align="right" src="website/assets/flick-sleep.gif" width="144" alt=""></picture>

### Is initd a VS Code alternative?

If you use VS Code to edit files, run commands and review Git changes, you can do those tasks in initd alongside your coding agent. Open a local site in the [side panel](#side-panel), mark a problem on the page and add the screenshot to chat. After a command fails in a supported shell, **Add to chat** brings the command, exit code and recent output into a draft you can review before sending.

Two limits matter when switching editors. There’s no integrated debugger, and the [editor](#files-and-repositories) handles UTF-8 files up to 2 MiB.

### Looking for a Notepad++ alternative with AI?

initd is a standalone desktop app. You can open a folder of scripts or notes, edit a file, preview Markdown and ask about a saved file in chat. You don’t need a Git repository. If you want AI inside your existing Notepad++ window, you’ll need a Notepad++ plugin.

### Can I use Claude Code and Codex together?

Yes. Each provider keeps its own conversation in a session. **Ask Claude** and **Ask Codex** copy a reply into an editable draft so you decide what to share. For a second opinion on code, choose **Request review** in [Local workflows](#local-workflows). Both providers can also [work in the background](#background-agents). Coordinate edits when they share files.

## Update, repair or uninstall

Save your work and quit initd first. Open setup again to **Update** an older installation or **Repair** the same version. Repair replaces the program files and restores the Windows shortcut. Setup refuses to install an older version over a newer one. Your sessions, settings, browser profile, projects and CLI sign-ins stay on disk, including after uninstall.

- **Windows** installs for your account in `%LOCALAPPDATA%\Programs\initd`. To uninstall, choose **Settings → Apps → Installed apps → initd → Uninstall**.
- **macOS 12 or later** installs in `~/Applications/initd Rust.app`. If your only installed copy is in `/Applications`, setup maintains it there and needs write access to that folder. Keep **initd Setup.app** and open it again to choose **Uninstall**.

Portable builds still work from their extracted folders. Setup leaves independent copies elsewhere alone. Use the installed app after switching from a portable build.

## The workspace

Flick, the fox on the app icon, waves when you open a new chat. Flick types beside the current step while an agent works and curls up below short replies when all agents are idle. Turn on **Reduce motion** in **Settings → Appearance** to keep Flick still. The fox on the left opens Agents, the terminal icon opens a shell, and the blinking cursor indicates work in progress.

Each top tab is a session with its own project folders, draft, files and side panel. Manage folders in the **Files** sidebar. Use **+** to add folders or **×** beside a folder to detach it from the session. Detaching leaves files on disk. A session with previous turns, queued work or schedules keeps its original folders. Selecting new folders then starts another session.

Switching tabs keeps the original terminal running in its own project and revokes agent access to the browser. Closing a tab hides the session. Reopen it using the **Sessions** history icon on the left. The speech bubble on the right focuses the active chat or toggles it alongside the editor. The tab list, project folders and drafts survive an app restart. Live terminals, editor buffers, browser tabs and temporary notes belong to the running app.

Files and Git open on the left. Use **Add file** in the Files header to create a file at the selected project’s root, or hover over a folder and click its document-plus button to create one there. Selecting a file puts the editor in the centre and the conversation on the right.

The [thumbnail stack and agent list](docs/chat-thumbnail-stack.md) sit inside chat. Thumbnails appear on the right when there’s space and form a compact row on narrow screens. Select one to preview the image or return to its message. The running turn’s status, with a spinner, sits directly above the composer, and the send button becomes **Stop** until the turn ends. The agent list shows each agent’s running time and a Stop control, and finished agents fold into one row. It sits in the right margin above the thumbnails, or above the composer when the chat is too narrow for a margin. Notices float just above the composer until you dismiss them, so nothing moves when one appears. Select an agent to see its status and recent steps. **Settings → Appearance** shows or hides each one. Click the magnifying glass on the left or use **Ctrl+K** (**⌘K** on macOS) for search.

To reuse a project, open **Sessions** on the left and right-click a session to choose **New session with same folders**. A new session resets elevated permissions.

### Settings

Open the gear at the bottom right or type `/settings`.

- **Appearance** lets you follow the system, select Light or Dark, pick a theme, adjust the frame glow and reduce motion. The default is **initd blue** in Dark mode. **Mint** uses the former Swift frame colors. Create a theme using your own light glow, dark glow and accent. Copy and import theme JSON to share it.
- **Interface scale** enlarges or shrinks everything from 80% to 150%, on top of the display's own scaling. Use **Ctrl +** and **Ctrl −** (**⌘** on macOS), or **Ctrl 0** for 100%. The smallest window grows with the scale so layouts keep their room.
- **Scroll speed** sets how far the mouse wheel and trackpad move everything in initd, from 25% to 300% of the system speed. Ctrl or ⌘ with the wheel still zooms at its usual speed.
- **Typography and layout** starts with 15 px chat, 13 px [JetBrains Mono](assets/fonts/OFL.txt) for code and an 840 px maximum chat width. Existing settings keep their saved sizes. Both stacks can be hidden. Restore defaults keeps your custom themes.
- **Providers → New chats** starts with your last provider or a fixed choice of Claude or Codex. Expand a provider to select a default model, supported reasoning, Fast mode and permissions. Existing chats keep their settings. Unrestricted access always requires confirmation in the session.

### Shortcuts

Hold **Ctrl** on Windows or **⌘** on macOS to see shortcut badges next to the controls. Release the key to hide them. Click the hint at the bottom left to keep the badges visible, then press **Esc** to dismiss them. The badges reflect what has focus. For example, the terminal keeps its shell commands.

If **Ctrl** only shows badges after a click in Parallels Desktop, the VM may be delaying the key press. On the Mac, open **Actions → Configure → Hardware → Mouse & Keyboard** and set **Keyboard** to [Optimize for games](https://kb.parallels.com/en/116994). Leave **Mouse** unchanged. This sends modifier keys to Windows immediately and can affect other shortcuts throughout the VM.

Use the same modifier with the keys below.

| Key | Action |
| --- | --- |
| K | Search files, sessions and actions |
| Enter | Queue the current prompt in the composer |
| L | Focus the active browser address bar or the main prompt |
| O | Show Files and choose session folders |
| 1 | Show Files |
| 2 | Show Git changes |
| 3 | Show Sessions |
| 4 | Start a side chat |
| 5 | Open a terminal |
| 6 | Open a browser |
| 7 | Open notes |
| B | Toggle the sidebar |
| + / − / 0 | Make the interface larger, smaller or 100% |
| S | Save the current file |
| N | New session |
| U | Open Usage |
| T | Open a side tab |
| W | Close the current side tab |
| Shift+B | Toggle the side panel |
| Backtick | Open a terminal. On macOS, Control + backtick also works |

## Side panel

Press **Ctrl+T** or **⌘T** or click the split rectangle on the right rail. Enter a URL such as `localhost:5173`, find a workspace file, or choose **Browser**, **Terminal**, **Side chat** or **Notes**. Drag the left edge to resize. **Split below** opens a second launcher with its own tabs. Drag the horizontal divider to resize both panes. **Merge panes** keeps the tabs. Use **+** for another tab, **×** to close the selected tab, and **Ctrl+Shift+B** or **⇧⌘B** to hide or restore the panel.

- **Browser** uses Microsoft Edge WebView2 on Windows and Apple WebKit on macOS. Each tab has back, forward, reload and an address bar (**Ctrl+L** or **⌘L**). HTTP and HTTPS links in replies open in a new tab when selected. Tabs share a persistent browser profile on the device. A site's pop-up links open in the current tab.
- **Annotate** with the pen. Click an element or drag a rectangle on the captured viewport, add a comment, then select **Add to chat**. The main draft gets the marked screenshot, page address without the query or fragment, bounds, and a CSS selector when available. Review the full screenshot for private content before sending. Cancel leaves the draft unchanged.
- **Agent off** is the default. To share one visible browser tab, turn on **Agent** before sending a prompt in the main chat. Ask Claude or Codex to use the `initd_browser` tools to navigate, inspect, capture, click, fill a text field or scroll. Check the site and action, then choose **Allow once** or **Deny**. Requests expire after 50 seconds. Handle sign-in and secrets yourself. Sharing stops when you hide or close that tab, hide the panel, switch sessions or turn the toggle off. FreeHand and local workflows have no access to the side-panel browser. Finish any running background work before changing tools. The next provider process receives the new connection.
- **Terminal** opens Windows PowerShell or your macOS shell in the first working folder, or your home directory when no folder is open. The shell runs locally. Hiding or changing tabs keeps it alive. Closing its tab stops the shell and its child processes. After a failed command in zsh or a supported PowerShell session, **Add to chat** appends the command, exit code and recent output to your current draft. Starting another command clears the offer. Select a passage in any shell to add just that text instead. Check for credentials before sending.
- **Side chat** starts a separate session in the same folders. Open it in the main chat to review approvals, attachments and settings. **Notes** is a temporary scratchpad. Copy a note into the main draft with **Add to chat** before closing its tab if you need to keep it.

## Sending and reviewing

The paperclip lets you reference files or folders in the project, attach documents, or add an image from disk or the clipboard. Open the model menu to switch providers or toggle FreeHand for the selected model. Search by model name or ID, star favorites, and choose a reasoning level. Use the permission button next to the model to review each mode. The most permissive modes require confirmation.

Choose **Attach documents…** or insert a file reference. **MarkItDown** appears beside **Preview prompt** for PDF, DOCX, PPTX, XLS, XLSX, CSV and HTML files. It starts off for each draft. Turn it on to extract Markdown locally with [Microsoft MarkItDown](https://github.com/microsoft/markitdown). If needed, **Install MarkItDown** creates a private environment using uv (selects Python 3.13) or Python 3.11–3.14. Only the install action downloads the readers.

Use **Preview prompt** to check the extracted text. Turning the button off leaves the visible file references in the message. Removing a reference removes its text. Queued prompts keep the conversion you reviewed, even if the source changes. Like other drafts, extracted text is saved locally. Each file can be up to 32 MiB and the converted attachments together can be up to 128 KiB. If conversion fails, retry or turn it off before sending.

Type `@` at a word boundary to search indexed workspace files. Start a prompt with `/` for commands. With Codex, type `$` to look up [enabled skills](https://developers.openai.com/codex/app-server/) for the working directory. With Claude, use [slash skills](https://code.claude.com/docs/en/skills) such as `/review`. The app sends the visible skill name and arguments.

Use the arrow keys to select a suggestion, Tab to insert it or Escape to dismiss it. Enter completes a partial match. Enter on a complete command runs it. Use `/model`, `/effort`, `/permissions` and `/skills` without arguments for the corresponding controls. Commands marked **Terminal** show instructions for using the CLI.

- **Enter** sends. **Shift+Enter** adds a line. **Ctrl+Enter** (**⌘Enter** on macOS) adds a waiting prompt. While a turn runs or the queue is on hold, Enter leaves the draft in place and shows the queue shortcut. If chat is idle, choose **Start queue** or send a new prompt with Enter to run it first. Waiting prompts run separately in order. **×** removes a row.
- **Edit a waiting prompt** by selecting its row, or press **Alt+↑** (**Option+↑** on macOS) at the start of the composer to edit the latest editable prompt. The main draft stays separate. **Save** or **Ctrl+Enter** (**⌘Enter** on macOS) saves the text in place with the original attachments, model and settings. **Esc** cancels. Clear and compact commands can only be removed. If the preceding turn finishes during an edit, the queue waits for **Resume queue**. Stop, a failure and reopening initd can also hold the queue.
- **Activity** shows the current action, elapsed time and any failed steps just above the composer. Hover for provider timing. Two minutes of silence with nothing running highlights the last activity. Select the line to expand the steps, then select an individual step to see its input and output. On a finished reply, expand the step count beside the provider name and select a step to reopen its details, even after restarting initd. Use **Previous** and **Next** for long results. **Copy output** copies all pages, preserving whitespace. initd keeps the text supplied by the provider. It cannot restore text the provider omitted or clipped.
- **Reasoning summary** appears above the answer when the provider supplies a readable summary. Select it to expand or collapse it. The summary and step results stay out of **Copy reply**, **Reply** and **Ask**. Older messages keep the information originally saved.
- **Settings → Appearance → In chat → Save tool output and reasoning summaries** is on by default. Turn it off to keep only step names, timing and failures with future replies. Tool output can contain private code, paths or credentials. Local history is unencrypted. Changing this setting leaves earlier history intact.
- **Questions from Claude or Codex** use the full chat column and up to half its height. Scroll through longer lists of choices with **Skip** and **Send answers** below the list.
- **Files in replies** open in initd when you click a path such as `src/cart.rs`. A reference such as `cart.rs:42` jumps to that line. Right-click a file link to copy its path or, on Windows, choose **Open with…** for a file inside the session folders. Put paths with spaces in quotes or inline code.
- **Reading replies** supports headings, lists, tables, quotes and highlighted code. Web links open in the browser. Each code block has independent wrap and copy controls. Very large or complex replies fall back to selectable source text. Long prompts fold after seven lines. **Show full message** expands one. Scroll up to read while work continues and use **Jump to latest** or **New reply** to return.
- **Chapters** appear in the left margin after your second prompt. Hover over a mark to preview the prompt and reply, or click it to jump to that turn. The darker or brighter mark tracks your place. If the marks fill the margin, scroll over them to reach older turns.
- **Reply actions** appear on hover or keyboard focus. Copy keeps the original Markdown. **Reply** appends a quote to the current draft. **Ask Claude** and **Ask Codex** put the full reply in an empty draft for the other provider. None of these actions sends a message.
- **Context** shows usage and limits when the connector reports them. Queue a manual compact or set an automatic threshold in tokens. The provider controls compaction and may impose its own limit.
- **Models** come from [Codex app-server](https://developers.openai.com/codex/app-server/) and [Claude Code](https://code.claude.com/docs/en/cli-reference) on this computer. Pick an explicit model to see the efforts it advertises, including Persistent where available. Fast only appears on a supporting model. Subscription limits and charges still apply.
- **Macro** is optional for each provider and model. Choose an explicit model, write your text, preview it and enable it for this session. A new session or a change of model starts with it off. A macro is added once per prompt. Commands skip it. The queue and schedules keep the version you chose at the time.
- **Permissions** are per provider. Claude offers manual review, plan, accept edits, deny prompts, supported Auto mode and confirmed bypass. Codex offers untrusted or on-request workspace approvals, read only, workspace with approvals denied and confirmed full access. A request to broaden access can be declined.
- **Questions and approvals** appear above the composer. Answer or skip a question without disturbing your next draft. Approvals show the requesting agent and the command, file paths or permission scope when available. A withdrawn request disappears. Some Codex replies offer follow-up choices. Choosing one prepares a draft for you to review and send.
- **Commands** include `/new`, `/same`, `/sessions`, `/settings`, `/help`, `/compact` and `/clear`. Use `/clear`, `/clean` or `/reset` to start fresh with the selected provider. A `~~` divider marks the break. Earlier messages from that conversation stay visible with a slight fade. Queue it with Ctrl+Enter to run after the current turn. `/model name`, `/effort level` and `/fast` choose what the composer menus choose, `/context` opens the context readout and `/exit` closes the tab. Interactive menus such as `/plugins` stay local. initd keeps your draft and shows how to use the provider terminal, including a copyable plugin listing command. It never simulates keystrokes or opens a terminal for you. Unrecognised Claude commands may be skills and go through unchanged. Unknown Codex commands stay in the composer.
- The **thumbnail stack** follows the images in the conversation (PNG, JPEG and WebP). Code and other files a turn changed stay in the transcript and Git changes. Attach a file reference with **paperclip → Insert file path** or paste an image. Its thumbnail has a remove button in the corner and opens a viewer over the dimmed window. Choose **Annotate** there to mark it with Marker or Highlight in five colours, with Undo. Apply saves a new attachment. Discard preserves the previous one. Images you sent show as thumbnails above your message in the conversation and open in the same preview. Attachments are resized to at most 2,048 pixels on the longest side and limited to 5 MiB per PNG.
- **Automations** saves the current text prompt, destination and options for a local time, daily or on weekdays. initd must be open. It skips busy sessions and missed times. Unrestricted access is unavailable.

## Local workflows

Use the installed Claude Code and Codex accounts on this computer. Both clients must be available under **Providers**. **Ask Claude** and **Ask Codex** prepare editable drafts. To delegate work between providers, start a local workflow.

1. Save your changes. In chat, type a request and leave it unsent. For example, “Ask Codex to check the zero case. Then fix the bounds check and run the project tests.”
2. Open **Paperclip → Local workflow → Delegate**. For this example, choose **Claude** as **Lead** and **Codex** as **Managed worker**. Check each provider's model, mode, effort and Fast setting. To change one, use the normal chat controls before authorizing. The lead gets its own fresh conversation, the current request and the selected macro once.
3. List the text files that workers may see, one relative path per line. With multiple folders use `1/src/lib.rs`, `2/tests/bounds.rs` and so on. For **Worker brief**, try “Trace the zero input and identify the first failing line.” Set constraints and acceptance criteria. The original workspace is available to the lead under its CLI permissions. File assignments guide the lead and do not confine its tools.
4. Set limits and select **Preview saved evidence**. Inspect the content for secrets, including deleted lines. Consent covers later saved revisions of these files. **Authorize and start** allows both providers to take additional turns within the grant. Starting a workflow leaves the original draft and queued prompts in place.
5. Select the workflow status above the composer or in **Agents** to inspect tasks, answer permissions, review isolated edits or stop work. The lead's final answer goes to the originating chat. An active workflow holds this chat's queue. Other chats remain usable.

| Policy | What happens |
| --- | --- |
| Delegate | A worker investigates a focused assignment. Enable isolated copies for an implementation assignment. The lead remains responsible. |
| Request review | A fresh reviewer assesses the saved revision after the lead's writers settle. The lead verifies the report. |
| Council | A fresh reviewer checks each revision. Concerns go back to the lead for verification and fixes. Insufficient evidence pauses the workflow. Agreement requires a current verdict and the lead's final verification. |
| Collaborate | The lead's provider designs a change and the other provider looks for test cases in parallel. The lead synthesizes their reports. |
| Swarm | Start with the two complementary assignments. The lead can add scoped tasks through the local tools, including same-provider workers. Depth above one allows narrower read-only subassignments. |

**Try the review in both directions.** Choose **Council**, **Claude** as lead and **Codex** as worker. Ask for the zero-case fix above, name the affected source and test files and set a brief such as “Check negative, zero and upper bounds. Cite the line and a reproducible case.” Allow five or more launches and two reviews for one fix-and-recheck round. Repeat in a separate test folder with **Codex** leading and **Claude** reviewing. The offline equivalent is `cargo test --locked adapter_round_trips_with_detached_writers_and_servers`. It uses local fixtures and never sends an account prompt.

**Hand off lead** holds new launches. Wait for in-flight work, copy decisions and approvals, inspect the preview and explicitly transfer to the other provider. Recent chat is optional and stops at the last clear. The destination starts a fresh workflow thread. Ordinary conversations stay separate.

**Limits and recovery.** Worker and turn limits count managed launches. The lead has its own slot. The dollar limit uses your per-turn reservation and available provider reports. It cannot cap actual charges, internal model calls or native agents. Stop revokes new launches. Saved changes remain. After interruption, examine the local journal details and files before choosing **Resume and authorize retries** or **Discard workflow**. A retry can repeat an accepted turn. A lost temporary copy cannot be recovered. The latest workflow per session is saved under `workflows/` in initd's local data folder, including briefs, selected history, reports and receipts. See [provider requirements and boundaries](docs/provider-compatibility.md#local-workflow-protocols).

## Background agents

Ask Claude or Codex to run a task in the background. When the CLI reports ongoing work, initd keeps that process open after the reply. Switch sessions or keep chatting. Late answers, file changes and permission requests stay with the original session. **Needs you** marks a request waiting for an answer.

Open **Agents** or click the **Background** indicator to see active work across sessions and recent subsessions for the current session.

| Control | What it stops |
| --- | --- |
| **Stop** beside an agent or terminal | That run only. The button appears when the CLI supplies a usable ID. |
| **Stop Claude** or **Stop Codex** | That provider’s background work in the session shown above the button. |
| **Stop** in the composer during a foreground turn | The active provider and its agents in this session. |
| **Stop background work** when closing | Background jobs across sessions. Affected queues with waiting prompts pause. |

Stopping an agent leaves changes it has already written on disk.

Codex can leave commands running after an interrupt. The agent shows **stopping** while initd checks and closes its remaining terminals. If a command survives, use **Stop** on that terminal in **Agents**. If the CLI cannot verify the result, initd reports that in the conversation.

A follow-up can reuse a live provider while its agents work. Answer any pending request from that provider first. A change to model, effort, Fast, FreeHand, permissions or the automatic compaction threshold waits for the provider to finish. A macro can change between turns. Both providers can work in the same session at once and share its files, so take care with overlapping edits.

Keep initd open. After an unexpected exit, initd marks interrupted work and pauses the queue for review. It never silently restarts an agent. See [CLI lifetimes and event handling](docs/provider-compatibility.md#background-work) and the [signed-in test results](docs/provider-compatibility.md#signed-in-checks-on-macos).

## FreeHand

Click **FreeHand** in the model menu or under **Settings → Providers**. The button reads **FreeHand on** when active. Hover over it for a brief explanation. The choice is saved on this computer for that provider and model across chats. **CLI default** has its own setting. New sends use the current setting. Running turns, queued prompts and saved schedules keep their original settings. Managed local workflows use their own tools and instructions.

This is an adaptation of [Microsoft FreeHand](https://github.com/microsoft/FreeHand) for the installed CLIs. It replaces the usual base instructions with a short description of the workspace and available tools. Claude uses Bash. Codex keeps native tools with search, external integrations and several optional features disabled. Existing permission choices still apply. A shell can modify files within those permissions. Review the instructions in **Preview prompt** and use trusted projects.

Each provider has two conversations in a session. Switching FreeHand on starts or resumes its own conversation. Switching it off returns to the ordinary conversation. They share the project on disk. To carry a decision across, include it in your next prompt or use **Reply** to quote an earlier message. The context display, `/compact` and `/clear` follow the selected conversation. When available, FreeHand includes numeric context and prior-turn usage for that provider and mode as of draft time. Scheduled prompts omit that snapshot.

## SkillOpt and Sleep

Choose an explicit model and open **Macro**. Your handwritten text stays in its own editor. Sleep, idle runs and sending project rules are all off by default.

1. Open **Sleep**. The selected model runs the analysis through its installed CLI. Choose Claude, Codex or both as the source. It starts with the same provider. Select at least four distinct completed turns. Choose **View** to inspect the full prompt and reply.
2. Check the destination and usage warning, confirm sharing and select **Run Sleep now**. Choosing the other provider or both can send Claude conversations to Codex or Codex conversations to Claude. The same transfer applies to idle runs. **Stop Sleep** cancels remaining work. Calls already made can still incur charges.
3. Open **Review changes**. Inspect the diff and **Evidence** before accepting or discarding each proposal. A learned rule belongs to this provider and model in this project. The shared skill has one approved copy for the whole project. **Review rollback** lets you step back through up to ten previous versions, including an empty starting version.
4. On **Macro**, enable the macro for this session and check **Include approved model rules and the shared project skill**, then **Save**. Do this for each model that should receive them. **Preview prompt** shows your text, model rules and shared skill before the request. They apply in ordinary and FreeHand chats and once for a local workflow lead. Commands skip them. Queued and scheduled prompts keep their original snapshot. Approving a change never turns a macro on.

**Scope and privacy.** A project means exactly the same working folders in the same order. Sleep offers up to 12 recent pairs across matching initd sessions, in the selected model’s ordinary or FreeHand mode. Each provider’s latest `/clear` in that chat and mode excludes earlier turns from future analysis. It leaves reviewed rules intact. Sleep skips failed, incomplete and oversized pairs (over 16 KiB per message). It uses message text only, excluding attachments, step details, injected macro prefixes and external CLI logs. It also supplies the approved target rules and shared skill. Message text may itself contain sensitive material. Redaction is best effort. Review it before sharing.

**When idle** is separate, recurring consent for the newest eligible turns, including future ones. One configuration is saved on this computer. While initd is open, it requires 30 minutes without activity in initd, no jobs or queue, new replies and at least 24 hours since the last Sleep launch. A manual, cancelled or failed run also starts that cooldown. Disable it in **Macro → Sleep**. No change is adopted automatically.

This adaptation of [Microsoft SkillOpt](https://github.com/microsoft/SkillOpt) and [SkillOpt-Sleep](https://github.com/microsoft/SkillOpt/blob/main/docs/sleep/README.md) runs in Rust. It asks for one recurring correction supported by multiple requests, compares text replies with and without the change on held-out turns, and asks the same model to score both orders. These scores are estimates. The [Sleep engine](docs/sleep-engine.md) makes at most five CLI calls per run. Provider usage and retention policies apply. Sleep uses separate temporary conversations and does not add these calls to the chat usage ledger.

Project rules, proposals, version history and idle preferences stay in initd’s local `sessions.json`. **Export SKILL.md…** saves the approved shared skill with front matter to a new file you choose, for example `initd-project/SKILL.md`. It never overwrites an existing file or installs a skill automatically. An exported copy is independent. Avoid loading it through the CLI as well as enabling the same macro.

## Files and repositories

Install Git for **Git** status. **Files** and **Git** have separate trees for repositories, including nested repositories. The status bar shows changes and upstream counts for the selected repository. Saved, modified text files show changes against HEAD beside the line numbers. The editor wraps narrow panes automatically until you choose **Wrap** yourself.

Select a repository in the vertical list under **Git changes**. The **Commit tree** below the working files shows branches, merges and the current checkout. Drag its upper divider to resize it, click its heading to collapse it, or switch between all locally known branches and the current branch. Select a commit to inspect its message and individual file diffs, or copy its SHA. Merge diffs use the first parent. History reads local objects only. Use **Refresh** to pick up new commits.

Markdown files open in **Formatted** view. Switch to **Edit** for source text. Switching views preserves edits and renders the unsaved buffer. Use **Save** to write changes. Web links open in the built-in browser when clicked. Relative file links open within the workspace.

The editor handles UTF-8 files up to 2 MiB. It pages large documents, checks for external changes before saving and pauses waiting queues on a save conflict. Generic `file:line[:column]` and `file#L12` links open files inside the workspace. Quote paths containing spaces. There is no debugger.

**Clone from GitHub** uses the [GitHub CLI](https://cli.github.com/) after `gh auth login`. Nothing is listed until **Allow scan**. **Recent commits** is the default and uses [GitHub’s recent contribution history](https://docs.github.com/en/graphql/reference/users). **All accessible** includes personal, organisation and collaborator repositories. Results depend on the account’s access. Pages contain up to 50 names and visibility flags. Select a repository and parent folder to request a filtered clone into a new directory.

## Usage

Open the chart icon, `/usage` or `/stats` for a dashboard inspired by [T3 Code’s usage view](https://github.com/pingdotgg/t3code/blob/main/docs/user/usage.md). Press T, C or L for tokens, cost or limits. Ctrl or Command plus Shift and 1–4 select 24 hours, 7 days, 30 days or 90 days. Filter by provider, speed or current session from the header. Under **Breakdown**, choose Model, Day or Session to see where usage came from.

- **Tokens** shows input, output, cache reads and writes, cache hit rate and model breakdowns. Reasoning tokens count towards output. Metered background follow-ups appear in the turn totals with a separate background count. Time spent waiting for an agent is excluded from their mean response time.
- **Cost** estimates the API value in USD. Actual subscription charges can differ. The app prefers a CLI-reported amount when available and splits it by token type when the model’s rate is known. Cache savings compare cache reads with the same tokens billed as new input. Choose a model to override prices locally. The built-in rates use standard short-context [Claude pricing](https://platform.claude.com/docs/en/about-claude/pricing) and [OpenAI pricing](https://developers.openai.com/api/docs/pricing/) checked on 16 December 2026. Missing rates or unknown Fast premiums can leave entries unpriced. Long contexts, regional pricing and tool fees can change the total.
- **Limits** or `/usage-limits` shows each CLI’s last reported account windows and reset times. Where the window length is known, a mark on the bar shows where even spending would be and an arrow shows whether you are ahead of or under that pace. Signed-in Codex can refresh on demand with the refresh button. Claude updates on rate limit events. [Claude Code’s terminal commands](https://code.claude.com/docs/en/commands) also include `/usage`. Snapshots can go stale after an account switch.
- **Local history** is optional. Grant a single scan per provider to include other CLI sessions on this computer. The scan reads Claude project logs or Codex sessions and archives, including compressed `.jsonl.zst` rollouts. These files can contain prompts and replies. The scan keeps usage metadata in memory, skips known initd threads and uploads nothing. The limits are 90 days, 20,000 files, 512 MiB of data including decompression and 250,000 records. Use **Forget imported counts** or quit to clear them.

## Setting up a provider

On macOS and Windows, setup checks for an existing CLI and login before each attempt. The [Claude Code](https://code.claude.com/docs/en/setup) and [Codex](https://developers.openai.com/codex/cli/) installers may update your user PATH. You can start chatting in initd without restarting it. The CLI handles sign-in and stores its credentials.

If the browser doesn’t open, choose **Open sign-in page** when the CLI supplies a link. If Claude displays a one-time code, paste it into the masked field and choose **Submit code**. Setup continues automatically after sign-in. **Hide** keeps setup running. Return through **Settings → Providers → View setup**. **Cancel setup** leaves completed installations in place. **Retry setup** picks up from the installed CLI or existing login.

Automatic setup checks the installer script against a SHA-256 digest included with this release. If the vendor changes the script, setup stops before running it. Use a newer verified initd release or install manually.

For a manual installation, expand **Set up manually**. Follow the vendor instructions, run `claude auth login` or `codex login` in a terminal, then use **Providers → Check again**.

## Keeping up with providers

**Providers** watches the installed executables for changes once a minute. On Windows, initd also checks `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe` when the standalone Codex CLI is missing from PATH. A successful discovery refreshes the menus and records newly available models, efforts and modes.

Open **Providers** to compare each installed CLI with its public `latest` version on npm. The panel reuses successful checks for one hour. **Check again** refreshes both the local installation and the published version. **Up to date** means the versions match. **Ahead of latest** can appear for a preview build. A failed check leaves the update status unknown.

**Update to…** appears only when a newer release is confirmed for a standalone CLI. It asks for confirmation before running the provider’s updater, which follows its own configured release channel. Afterward initd checks both versions again. Update bundled CLIs through their supplying app.

If a CLI changes after inspection, initd pauses the affected queue. Use **Providers → Check again** and review the prompt before retrying. An open Codex conversation may need to be closed in the other client. initd never takes over another writer or automatically resends a failed prompt. The [CLI compatibility review](docs/provider-compatibility.md) covers retries, permissions, usage accounting and which background events are visible.

**Provider updates → Check now** reads [Claude releases](https://claude.com/changelog), [Codex releases](https://developers.openai.com/codex/changelog/) and public [npm release tags](https://docs.npmjs.com/cli/v11/commands/npm-dist-tag/) for the two CLIs. Filter **Desktop mentions**, pin ideas, add notes and copy your shortlist. You can opt into a daily check while open. Feed coverage depends on the publishers. Release notes never install code or turn on settings. A desktop announcement can appear before the local CLI supports it.

The UI communicates directly with CLI processes over standard input and output. It sends the current turn and resumes using the provider’s thread ID. Images use local paths for Codex and inline PNG data for Claude. Feed requests use curl with compression and conditional requests where available. The providers control network transport and billing. Local message sizes do not measure internet traffic.

## Local data

The Rust app allows one instance per data directory. Its default locations are `%LOCALAPPDATA%\initd\initd-rust\data` on Windows and `~/Library/Application Support/dev.initd.initd-rust` on macOS.

`sessions.json` stores drafts, folders, macros, model preferences, queues, schedules, price overrides, release notes and the indexes for the session logs. Completed transcript entries and usage records go into separate JSONL files under `history`. Keep the accompanying `*.tool.txt` files in backups. These contain larger step results that initd loads on demand. Images are stored under `media`. Close initd before backing up the whole directory. These files are unencrypted. Login stays with the CLIs, which can retain their own history. There is no automatic migration from the Swift app.

## Acknowledgements

initd adapts ideas from Microsoft [FreeHand](https://github.com/microsoft/FreeHand) and [SkillOpt](https://github.com/microsoft/SkillOpt). Optional document conversion uses [MarkItDown](https://github.com/microsoft/markitdown). The editor uses [JetBrains Mono](assets/fonts/OFL.txt). [T3 Code](https://github.com/pingdotgg/t3code) informed the provider compatibility work and usage view.

See [third-party credits and notices](THIRD_PARTY_NOTICES.md) for sources, licenses and provider marks.

## Build and verify

Windows and macOS build the same Rust and egui app from `src/`. The editor, chat, shortcuts, split panel, annotations and browser tools share one implementation. Small native adapters host the system browser and shell. The default build uses the artwork in `assets/` and needs no Swift sources. The original [Swift editor](docs/macos-editor.md) remains available as a legacy project with separate data.

On Windows, initd uses OpenGL when the primary display adapter is Parallels so the VM can send drawing work to Metal. Other Windows systems use Direct3D 12. To override detection, set `INITD_RENDERER` to `dx12` or `glow` before launching initd.

[Background agents](#background-agents) · [FreeHand](#freehand) · [SkillOpt and Sleep](#skillopt-and-sleep) · [Local workflows](#local-workflows) · [CLI compatibility](docs/provider-compatibility.md) · [Verification checklist](CHECKLIST.md)

### Installers

Use the pinned Rust toolchain and the platform build tools below. Both installers take their numeric `major.minor.patch` version from `Cargo.toml`. Bump it and refresh `Cargo.lock` before building an update. Keep the application IDs stable across releases.

Open **Settings → About** for the version, the GitHub repository and license notices.

Both installers include the [MIT license](LICENSE), [third-party notices](licenses/THIRD-PARTY.txt) and the standard library copyright file from the active Rust toolchain. Find them in the Windows installation directory or under **Show Package Contents → Contents → Resources** in either macOS app. The Windows portable ZIP also includes all three files. See the [release and recovery guide](docs/release.md) for signing, notarization and rollback.

When changing the manifest, lockfile, toolchain or license inputs, run `python3 scripts/release-notices.py` from the repository root and review the [notice changes](THIRD_PARTY_NOTICES.md#maintaining-release-notices) before packaging. The checked-in notices let the MSVC packaging script run without Python.

On Windows, install Inno Setup 6.7 and put `ISCC.exe` on PATH or pass its path with `-Compiler`. The packaging script builds the MSVC target for the host by default. To target another CPU, install its Rust standard library and Visual C++ toolset and pass `-Architecture arm64` or `-Architecture x64`.

```powershell
.\scripts\package-windows.ps1
.\scripts\installer\test-windows.ps1
```

The installer is `build/rust/initd-<version>-windows-<arch>-setup.exe`. The test uses a temporary folder, a unique Start shortcut and a separate uninstall entry.

On macOS, `sh scripts/build.sh release` builds the portable app and `build/rust/initd-<version>-macos-<arch>-setup.zip`. Only `sh scripts/build.sh install` opens setup. For a single installer that runs natively on both Apple Silicon and Intel, use the universal build.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
sh scripts/package-rust.sh mac-universal
```

To test the packaged app in a temporary directory, quit initd and run these commands from the repository root after building.

```sh
INITD_VERSION=$(plutil -extract CFBundleShortVersionString raw -o - "build/rust/initd Setup.app/Contents/Info.plist") \
  rustc --edition 2024 --test scripts/installer/macos.rs -o build/rust/test-setup
build/rust/test-setup
```

### Platform tools and portable builds

Use rustup with the pinned toolchain in `rust-toolchain.toml`. On a Windows ARM64 machine, install Visual Studio C++ Build Tools with the ARM64 toolset and Windows SDK.

```sh
rustup target add aarch64-pc-windows-msvc
cargo build --locked --release --target aarch64-pc-windows-msvc
```

The Windows MSVC build links the WebView2 loader into `initd.exe`. Install the current [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if missing. The native browser and terminal checks use a temporary profile, a loopback page and a local PowerShell child. They do not call a model.

```sh
cargo test --locked --release --target aarch64-pc-windows-msvc --lib -- --ignored native_webview_loopback powershell_round_trip
```

On macOS, install the Xcode command line tools. To cross-build Windows ARM64, put the [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw/releases) `bin` directory and Python 3 on PATH. Keep the cross-built `WebView2Loader.dll` beside `initd.exe` after extraction. The packaging scripts write to `build/rust/` and leave installed copies alone.

```sh
cargo run --locked -- /path/to/project /path/to/another
sh scripts/build.sh release
rustup target add aarch64-pc-windows-gnullvm
sh scripts/package-rust.sh windows-arm64
```

The regular tests use local files and, on Unix, Python 3 stand-ins for the providers and GitHub. Run the manual workflow with any combination of the optional flags. Preview rendering writes PNGs to `build/` without opening a window. The benchmark measures CPU layout and tessellation, excluding the GPU and provider network. The optional provider probes use empty config folders and submit no model prompts. The feeds step downloads only public samples. See the [verification checklist](CHECKLIST.md) for what still needs the target VM or signed-in accounts.

```sh
rustup component add clippy rustfmt
sh scripts/check-rust.sh
sh scripts/check-rust.sh --windows --previews --benchmark --providers --feeds
```

Run `cargo test --locked --lib -- skillopt sleep` for the offline consent, scope, prompt and engine fixtures. To render the Macro, review and Sleep panels at desktop and small-window sizes, use `INITD_SKILLOPT_PREVIEW=1 cargo test --locked --lib -- --ignored --exact ui::tests::previews`.

Run `cargo test --locked --lib -- onboarding provider::setup setup_does_not_wait` for the setup tests alone. They run the [welcome screen and settings](src/ui/tests/onboarding.rs) offscreen and compile a [local stand-in](scripts/fixtures/provider-setup.rs) into temporary storage. No provider download, browser session, user account or model usage is needed.

With a local T3 Code checkout, run `INITD_T3_SOURCE=/path/to/t3code sh scripts/check-rust.sh --t3` to replay the [selected public recordings](docs/provider-compatibility.md#replay-the-recordings). This test reads JSON and runs the Rust adapters offline.

### Signed-in chat tests

The [live chat tests](src/ui/tests/live_chat.rs) use temporary projects and **consume real model usage**. Each test sends a generated image, queues a question about the previous message, changes tabs and verifies the saved conversation.

Run one test at a time in PowerShell. Choose `claude` or `codex` for `$probe`. Normal test runs skip these checks.

```powershell
$probe = 'claude'
$env:INITD_LIVE_CHAT = $probe
try {
    cargo test --locked --lib "signed_in_${probe}_chat" -- --ignored --nocapture
} finally {
    Remove-Item Env:INITD_LIVE_CHAT
}
```

### Signed-in background agent tests

These [optional Unix tests](src/ui/tests/background/live.rs) use your signed-in CLI and **consume real model usage**. Run each separately. Claude uses Haiku and Codex uses GPT-6 Luna at low effort. The regular checks and `--providers` skip both tests.

```sh
INITD_LIVE_AGENTS=claude cargo test --locked --lib signed_in_claude_agents -- --ignored --nocapture
INITD_LIVE_AGENTS=codex cargo test --locked --lib signed_in_codex_agents -- --ignored --nocapture
```

Each test starts two agents in a temporary project and asks the parent to recall a random code before and after stopping one agent. Both shell scripts wait on the same release file. Only the surviving agent should write its completion file and return a result. Tests may fail if the model ignores the launch instructions or a requested model is unavailable.

### Preview the editor

For a visual comparison with the Swift editor on macOS, supply a fresh workspace from the repository’s fixture script. This also verifies the real Git diff for `demo/src/cart.ts` and produces a double-resolution `build/demo.png`. Run this from the repository root.

```sh
mkdir -p build
fixture=$(mktemp -d "$PWD/build/sample-XXXXXX")
scripts/fixture.sh "$fixture/workspace"
INITD_PREVIEW_FIXTURE="$fixture/workspace" sh scripts/check-rust.sh --previews
```

## Privacy and removal

Before sending, review the project folders, prompt preview, attachments and permissions. Prompts go to the selected CLI. Local sessions, attachment copies, workflow receipts and saved output are unencrypted. Turning off detail retention affects future output. Closing a tab, clearing context and uninstalling keep earlier records.

To remove the local Rust profile without changing your projects:

1. Finish or stop jobs, save edited files and close all embedded browser tabs. On macOS, use **Settings → About → Clear browser data** and wait for confirmation before removing the profile. WebKit stores cookies outside it. Windows WebView2 uses the WebView2 folder inside the profile.
2. Quit initd. Locate the exact [local data directory](#local-data). Check for any project you intentionally stored inside it and move that project to safety first. Back up the entire closed folder if you intend to recover it.
3. Move only that directory to Trash or Recycle Bin. This includes both session indexes, history and tool output, media, workflows and pending baselines, learned settings, private readers and local browser profile files. Relaunch to check for a blank profile. Permanently delete the moved folder only after checking the result. Review separate backups and exported files as well.
4. Sign out of provider CLIs separately. Their logs, accounts, remote retention, Git clones, shared files, exported skills and legacy Swift data are independent. Local deletion cannot retract material already sent.

If startup fails, the previous checkpoint can be exported as readable, unencrypted JSON when its logs are intact. The export lists each title, folders, draft, messages and queue. It is for manual recovery and never starts tasks. Preserve the originals and see [recovery and release verification](docs/release.md).

## License

First-party code is distributed under the [MIT license](LICENSE). See [third-party terms and marks](THIRD_PARTY_NOTICES.md) for exclusions.
